use std::sync::Arc;

use async_trait::async_trait;
use mortenx_core::config::{SubagentsConfig, ToolsConfig};
use mortenx_core::{
    new_id, Message, MortenxError, Result, Role, RunStatus, ToolCall, ToolDefinition, Usage,
};
use mortenx_llm::ModelProvider;
use serde_json::json;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::agent::{run_context, visible_messages, Agent, AgentSettings};
use crate::events::EventSink;
use crate::events::{AgentEvent, NoopSink};
use crate::middleware::{MiddlewareChain, RunGate};
use crate::sandbox::Workspace;
use crate::tools::{string_arg, ApprovalCallback, Tool, ToolContext, ToolRegistry};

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
    inherit_context: bool,
    max_context_messages: usize,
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
            inherit_context: subagents_cfg.inherit_context,
            max_context_messages: subagents_cfg.max_context_messages.max(1),
        }
    }

    pub async fn run(&self, prompt: &str, cancel: CancellationToken) -> SubagentOutcome {
        self.run_delegated(prompt, cancel, None, None, None).await
    }

    /// Run a delegated sub-agent with an isolated copy of parent context.
    pub async fn run_delegated(
        &self,
        prompt: &str,
        cancel: CancellationToken,
        parent_context: Option<&[Message]>,
        approver: Option<Arc<dyn ApprovalCallback>>,
        gate: Option<Arc<dyn RunGate>>,
    ) -> SubagentOutcome {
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

        let mut initial_messages = Vec::new();
        if self.inherit_context {
            if let Some(parent) = parent_context {
                let mut inherited: Vec<Message> = parent
                    .iter()
                    .filter(|m| m.role != Role::System && !m.hidden)
                    .cloned()
                    .collect();
                let keep = self.max_context_messages;
                if inherited.len() > keep {
                    inherited.drain(0..inherited.len() - keep);
                }
                initial_messages.extend(inherited);
            }
        }
        initial_messages.push(Message::user(prompt));

        let mut ctx = run_context("subagent", "subagent", Arc::new(NoopSink), cancel);
        ctx.approver = approver;
        ctx.gate = gate;
        let outcome = agent.run(initial_messages, ctx).await;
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
        let subagent_id = new_id("sub");
        let description = string_arg(&call.arguments, "description")
            .unwrap_or_else(|_| prompt.chars().take(80).collect());
        emit_subagent_event(
            ctx.sink.as_ref(),
            "subagent_started",
            json!({
                "subagent_id": subagent_id.clone(),
                "parent_thread_id": ctx.thread_id,
                "parent_run_id": ctx.run_id,
                "tool_call_id": call.id.clone(),
                "description": description.clone(),
                "task": prompt.clone(),
                "status": "running",
                "started_at": mortenx_core::now_rfc3339(),
            }),
        );
        let outcome = self
            .runner
            .run_delegated(
                &prompt,
                ctx.cancel.clone(),
                ctx.parent_context.as_deref().map(|v| v.as_slice()),
                ctx.approver.clone(),
                ctx.run_gate.clone(),
            )
            .await;
        let completed_status = outcome.status.as_str().to_string();
        let error_text = outcome.error.clone();
        emit_subagent_event(
            ctx.sink.as_ref(),
            "subagent_completed",
            json!({
                "subagent_id": subagent_id.clone(),
                "parent_thread_id": ctx.thread_id,
                "parent_run_id": ctx.run_id,
                "tool_call_id": call.id.clone(),
                "description": description.clone(),
                "status": completed_status,
                "report": outcome.text.clone(),
                "error": error_text.clone(),
                "usage": outcome.usage,
                "reclaimed": true,
                "finished_at": mortenx_core::now_rfc3339(),
            }),
        );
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

fn emit_subagent_event(sink: Option<&Arc<dyn EventSink>>, name: &str, data: serde_json::Value) {
    if let Some(sink) = sink {
        sink.emit(AgentEvent::Custom {
            name: name.to_string(),
            data,
        });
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

    #[tokio::test]
    async fn delegated_subagent_inherits_isolated_parent_context() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("child report");
        let base = Arc::new(ToolRegistry::with_builtins());
        let cfg = SubagentsConfig {
            max_concurrent: 2,
            max_turns: 5,
            inherit_context: true,
            max_context_messages: 10,
            ..Default::default()
        };
        let tools_cfg = ToolsConfig::default();
        let chain = MiddlewareChain::default_chain(&tools_cfg, &LoopDetectionConfig::default());
        let r = SubagentRunner::new(
            provider.clone(),
            base,
            ws,
            "mock-1",
            &cfg,
            &tools_cfg,
            chain,
        );
        let parent = vec![
            Message::system("parent system"),
            Message::user("parent question"),
            Message::assistant("parent answer"),
        ];
        let out = r
            .run_delegated(
                "delegated task",
                CancellationToken::new(),
                Some(&parent),
                None,
                None,
            )
            .await;
        assert_eq!(out.status, RunStatus::Success);
        let reqs = provider.recorded_requests();
        assert_eq!(reqs.len(), 1);
        let texts: Vec<String> = reqs[0].messages.iter().map(|m| m.text()).collect();
        assert!(texts.iter().any(|t| t == "parent question"));
        assert!(texts.iter().any(|t| t == "parent answer"));
        assert!(texts.iter().any(|t| t == "delegated task"));
        assert!(!texts.iter().any(|t| t == "parent system"));
        // Isolated: parent vector was not mutated.
        assert_eq!(parent.len(), 3);
    }

    #[tokio::test]
    async fn task_tool_emits_subagent_lifecycle_events_with_shared_workspace() {
        use crate::events::{AgentEvent, CollectingSink};
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("child done");
        let base = ToolRegistry::with_builtins();
        let run = runner(provider.clone(), ws.clone());
        let reg = registry_with_subagents(&base, run);
        let sink = Arc::new(CollectingSink::new());
        let mut ctx = ToolContext::new(ws.clone(), "thread_parent", "run_parent");
        ctx.sink = Some(sink.clone());
        ctx.parent_context = Some(Arc::new(vec![Message::user("parent context")]));
        let result = reg
            .execute(
                &ToolCall::new("1", "task", json!({"prompt": "do child work"})),
                &ctx,
            )
            .await;
        assert!(!result.is_error, "{}", result.content);
        let events = sink.events();
        let started = events.iter().find_map(|e| match e {
            AgentEvent::Custom { name, data } if name == "subagent_started" => Some(data),
            _ => None,
        });
        let completed = events.iter().find_map(|e| match e {
            AgentEvent::Custom { name, data } if name == "subagent_completed" => Some(data),
            _ => None,
        });
        let started = started.expect("subagent_started event");
        let completed = completed.expect("subagent_completed event");
        let id = started["subagent_id"].as_str().unwrap();
        assert_eq!(completed["subagent_id"].as_str().unwrap(), id);
        assert_eq!(completed["status"], "success");
        assert_eq!(completed["reclaimed"], true);
        assert_eq!(started["parent_thread_id"], "thread_parent");
        let reqs = provider.recorded_requests();
        assert!(reqs[0]
            .messages
            .iter()
            .any(|m| m.text() == "parent context"));
    }
}
