use std::sync::Arc;

use async_trait::async_trait;
use mortenx_core::config::{SubagentsConfig, ToolsConfig};
use mortenx_core::{Message, MortenxError, Result, RunStatus, ToolCall, ToolDefinition, Usage};
use mortenx_llm::ModelProvider;
use serde_json::json;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::agent::{run_context, visible_messages, Agent, AgentSettings};
use crate::events::NoopSink;
use crate::middleware::MiddlewareChain;
use crate::sandbox::Workspace;
use crate::tools::{string_arg, Tool, ToolContext, ToolRegistry};

pub const SUBAGENT_SYSTEM_PROMPT: &str = r#"You are a focused sub-agent working on a delegated task.
Complete the task using the available tools, then return a concise final report.
Do not ask follow-up questions; make reasonable assumptions and report them."#;

/// Outcome of a sub-agent execution.
#[derive(Debug, Clone)]
pub struct SubagentOutcome {
    pub status: RunStatus,
    pub text: String,
    pub messages: Vec<Message>,
    pub usage: Usage,
    pub error: Option<String>,
}

/// Runs sub-agents with a shared concurrency limit.
pub struct SubagentRunner {
    provider: Arc<dyn ModelProvider>,
    registry: Arc<ToolRegistry>,
    workspace: Arc<Workspace>,
    model_name: String,
    max_turns: u32,
    max_output_tokens: u32,
    middlewares: MiddlewareChain,
    semaphore: Arc<Semaphore>,
}

impl SubagentRunner {
    pub fn new(
        provider: Arc<dyn ModelProvider>,
        registry: Arc<ToolRegistry>,
        workspace: Arc<Workspace>,
        model_name: impl Into<String>,
        subagents_cfg: &SubagentsConfig,
        _tools_cfg: &ToolsConfig,
        middlewares: MiddlewareChain,
    ) -> Self {
        Self {
            provider,
            registry,
            workspace,
            model_name: model_name.into(),
            max_turns: subagents_cfg.max_turns.max(1),
            max_output_tokens: 4096,
            middlewares,
            semaphore: Arc::new(Semaphore::new(subagents_cfg.max_concurrent.max(1))),
        }
    }

    pub async fn run(&self, prompt: &str, cancel: CancellationToken) -> SubagentOutcome {
        let permit = tokio::select! {
            _ = cancel.cancelled() => {
                return SubagentOutcome {
                    status: RunStatus::Cancelled,
                    text: String::new(),
                    messages: Vec::new(),
                    usage: Usage::default(),
                    error: Some("sub-agent cancelled".into()),
                };
            }
            p = self.semaphore.clone().acquire_owned() => match p {
                Ok(p) => p,
                Err(e) => {
                    return SubagentOutcome {
                        status: RunStatus::Error,
                        text: String::new(),
                        messages: Vec::new(),
                        usage: Usage::default(),
                        error: Some(e.to_string()),
                    };
                }
            }
        };

        let tool_ctx = ToolContext::new(self.workspace.clone(), "subagent", "subagent");
        let settings = AgentSettings {
            model_config_name: self.model_name.clone(),
            model_name: self.model_name.clone(),
            max_turns: self.max_turns,
            max_tool_calls_per_turn: 8,
            max_output_tokens: self.max_output_tokens,
            thinking: false,
            plan_mode: false,
            system_prompt: SUBAGENT_SYSTEM_PROMPT.to_string(),
            dynamic_sections: Vec::new(),
            agent_config: mortenx_core::config::AgentConfig {
                max_turns: self.max_turns,
                ..Default::default()
            },
        };
        let agent = Agent::new(
            self.provider.clone(),
            self.registry.clone(),
            tool_ctx,
            settings,
        )
        .with_middlewares(self.middlewares.clone());

        let ctx = run_context("subagent", "subagent", Arc::new(NoopSink), cancel);
        let outcome = agent.run(vec![Message::user(prompt)], ctx).await;
        let text = outcome
            .messages
            .iter()
            .rev()
            .find(|m| m.role == mortenx_core::Role::Assistant)
            .map(|m| m.text())
            .unwrap_or_default();
        drop(permit);
        SubagentOutcome {
            status: outcome.status,
            text,
            messages: visible_messages(&outcome.messages),
            usage: outcome.usage,
            error: outcome.error,
        }
    }
}

/// Tool that delegates a focused task to a sub-agent.
pub struct SubagentTool {
    runner: Arc<SubagentRunner>,
}

impl SubagentTool {
    pub fn new(runner: Arc<SubagentRunner>) -> Self {
        Self { runner }
    }
}

#[async_trait]
impl Tool for SubagentTool {
    fn name(&self) -> &str {
        "task"
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "task",
            "Delegate a focused, self-contained subtask to a sub-agent. The sub-agent has the same workspace tools and returns a final report.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "description": "Clear instructions and context for the sub-agent"},
                    "description": {"type": "string", "description": "Short task label (alias fallback for prompt)"}
                },
                "required": ["prompt"]
            }),
        )
    }

    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let prompt = string_arg(&call.arguments, "prompt")
            .or_else(|_| string_arg(&call.arguments, "description"))?;
        if prompt.trim().is_empty() {
            return Err(MortenxError::Tool("task prompt must not be empty".into()));
        }
        let outcome = self.runner.run(&prompt, ctx.cancel.clone()).await;
        if outcome.status == RunStatus::Success {
            Ok(format!(
                "sub-agent ({}) finished:\n{}",
                outcome.status.as_str(),
                outcome.text
            ))
        } else {
            Err(MortenxError::Tool(format!(
                "sub-agent failed ({}): {}",
                outcome.status.as_str(),
                outcome.error.unwrap_or_else(|| "unknown error".into())
            )))
        }
    }
}

/// Build a tool registry with the sub-agent `task` tool registered.
pub fn registry_with_subagents(base: &ToolRegistry, runner: Arc<SubagentRunner>) -> ToolRegistry {
    let mut reg = base.clone();
    reg.register(Arc::new(SubagentTool::new(runner)));
    reg
}

#[cfg(test)]
mod tests {
    use super::*;
    use mortenx_core::config::{LoopDetectionConfig, SubagentsConfig, ToolsConfig};
    use mortenx_llm::MockProvider;
    use serde_json::json;

    fn runner(provider: Arc<dyn ModelProvider>, ws: Arc<Workspace>) -> Arc<SubagentRunner> {
        let base = Arc::new(ToolRegistry::with_builtins());
        let cfg = SubagentsConfig {
            max_concurrent: 2,
            max_turns: 5,
            ..Default::default()
        };
        let tools_cfg = ToolsConfig::default();
        let chain = MiddlewareChain::default_chain(&tools_cfg, &LoopDetectionConfig::default());
        Arc::new(SubagentRunner::new(
            provider, base, ws, "mock-1", &cfg, &tools_cfg, chain,
        ))
    }

    #[tokio::test]
    async fn subagent_runner_executes_tool_loop() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_tool_calls(vec![ToolCall::new(
            "c1",
            "write_file",
            json!({"path": "sub.txt", "content": "from subagent"}),
        )]);
        provider.push_text("subtask complete");
        let r = runner(provider, ws);
        let out = r.run("write sub.txt", CancellationToken::new()).await;
        assert_eq!(out.status, RunStatus::Success, "{:?}", out.error);
        assert_eq!(out.text, "subtask complete");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("sub.txt")).unwrap(),
            "from subagent"
        );
        assert!(out.usage.total() == 0); // mock responses have no usage
    }

    #[tokio::test]
    async fn task_tool_is_registered_and_returns_report() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let provider = Arc::new(MockProvider::new("mock-1"));
        // Parent request -> task tool call; subagent -> text; parent -> final text.
        provider.push_tool_calls(vec![ToolCall::new(
            "t1",
            "task",
            json!({"prompt":"do subtask"}),
        )]);
        provider.push_text("sub result");
        provider.push_text("parent done");

        let base = ToolRegistry::with_builtins();
        let run = runner(provider.clone(), ws.clone());
        let reg = registry_with_subagents(&base, run.clone());
        assert!(reg.get("task").is_some());

        // Direct tool execution
        let ctx = ToolContext::new(ws.clone(), "t", "r");
        let result = reg
            .execute(
                &ToolCall::new("1", "task", json!({"prompt": "do subtask"})),
                &ctx,
            )
            .await;
        assert!(!result.is_error, "{}", result.content);
        assert!(result.content.contains("sub result"));
    }

    #[tokio::test]
    async fn task_tool_rejected_when_disabled_in_registry() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let reg = ToolRegistry::with_builtins();
        let ctx = ToolContext::new(ws, "t", "r");
        let r = reg
            .execute(&ToolCall::new("1", "task", json!({"prompt":"x"})), &ctx)
            .await;
        assert!(r.is_error);
        assert!(r.content.contains("unknown tool"));
    }
}
