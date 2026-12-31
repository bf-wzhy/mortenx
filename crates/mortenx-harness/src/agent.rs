use std::path::Path;
use std::sync::Arc;

use futures::future::{BoxFuture, FutureExt};
use futures::stream::{FuturesUnordered, StreamExt};
use mortenx_core::config::{AgentConfig, ToolsConfig};
use mortenx_core::{AppConfig, Message, MortenxError, Result, Role, RunStatus, ToolResult, Usage};
use mortenx_llm::{ChatRequest, ModelProvider, ModelResponse};
use serde_json::{json, Value};

use crate::events::{AgentEvent, EventSink};
use crate::middleware::{MiddlewareChain, RunContext, ToolDecision};
use crate::prompt::build_system_prompt;
use crate::sandbox::Workspace;
use crate::tools::{ToolContext, ToolRegistry};

/// Settings for a single agent instance.
#[derive(Debug, Clone)]
pub struct AgentSettings {
    /// Local model configuration name (`models[].name`) used for selection/display.
    pub model_config_name: String,
    /// Upstream model identifier (`models[].model`) sent to the cloud provider.
    pub model_name: String,
    pub max_turns: u32,
    pub max_tool_calls_per_turn: u32,
    pub max_output_tokens: u32,
    pub thinking: bool,
    pub plan_mode: bool,
    pub system_prompt: String,
    pub dynamic_sections: Vec<String>,
    pub agent_config: AgentConfig,
}

impl AgentSettings {
    pub fn from_config(
        config: &AppConfig,
        model_name: Option<&str>,
        plan_mode_override: Option<bool>,
    ) -> Self {
        // `models[].name` is the local configuration/display name, while
        // `models[].model` is the identifier sent to the upstream API.
        let selected = config.model(model_name);
        let model_config_name = selected
            .map(|m| m.name.clone())
            .unwrap_or_else(|| model_name.unwrap_or("mock").to_string());
        let wire_model = selected
            .map(|m| m.model.clone())
            .unwrap_or_else(|| model_name.unwrap_or("mock").to_string());
        let mut agent_cfg = config.agent.clone();
        if let Some(pm) = plan_mode_override {
            agent_cfg.plan_mode = pm;
        }
        let system_prompt = build_system_prompt(&agent_cfg, &[]);
        Self {
            model_config_name,
            model_name: wire_model,
            max_turns: agent_cfg.max_turns,
            max_tool_calls_per_turn: agent_cfg.max_tool_calls_per_turn.max(1),
            max_output_tokens: agent_cfg.max_output_tokens,
            thinking: false,
            plan_mode: agent_cfg.plan_mode,
            system_prompt,
            dynamic_sections: Vec::new(),
            agent_config: agent_cfg,
        }
    }
}

/// Result of an agent run.
#[derive(Debug, Clone)]
pub struct AgentOutcome {
    pub status: RunStatus,
    /// Full conversation including system prompt.
    pub messages: Vec<Message>,
    /// Messages generated during this run (assistant/tool).
    pub new_messages: Vec<Message>,
    pub usage: Usage,
    pub error: Option<String>,
    pub stop_reason: Option<String>,
    pub title: Option<String>,
    pub turns: u32,
    pub metadata: serde_json::Map<String, Value>,
}

/// The lead agent: runs the model/tool loop with a middleware chain.
pub struct Agent {
    pub provider: Arc<dyn ModelProvider>,
    pub registry: Arc<ToolRegistry>,
    pub middlewares: MiddlewareChain,
    pub base_tool_context: ToolContext,
    pub settings: AgentSettings,
    pub tools_enabled: bool,
    pub memory: Option<Arc<crate::memory::MemoryStore>>,
    pub skills: Option<Arc<crate::skills::SkillStore>>,
    /// Optional whitelist of selected global skill names for this agent.
    pub selected_skills: Option<Vec<String>>,
}

impl Agent {
    pub fn new(
        provider: Arc<dyn ModelProvider>,
        registry: Arc<ToolRegistry>,
        base_tool_context: ToolContext,
        settings: AgentSettings,
    ) -> Self {
        Self {
            provider,
            registry,
            middlewares: MiddlewareChain::new(),
            base_tool_context,
            settings,
            tools_enabled: true,
            memory: None,
            skills: None,
            selected_skills: None,
        }
    }

    /// Enrich a run context with skill catalog/active skill and relevant memories.
    pub fn enrich_context(&self, ctx: &mut RunContext, query: &str) {
        if let Some(skills) = &self.skills {
            let selected = self.selected_skills.as_deref();
            let catalog = skills.catalog_section_for(selected);
            if !catalog.is_empty() {
                ctx.dynamic_sections.push(catalog);
            }
            if let Some(active) = skills.active_from_query(query) {
                let allowed = selected
                    .map(|names| names.iter().any(|n| n == &active.name))
                    .unwrap_or(true);
                if allowed {
                    ctx.dynamic_sections.push(format!(
                        "## Active Skill: {}\n{}",
                        active.name,
                        active.body.trim()
                    ));
                }
            }
        }
        if let Some(memory) = &self.memory {
            let hits = memory.search(query, 8);
            let section = memory.render_section(&hits);
            if !section.is_empty() {
                ctx.dynamic_sections.push(section);
            }
        }
    }

    pub fn with_middlewares(mut self, middlewares: MiddlewareChain) -> Self {
        self.middlewares = middlewares;
        self
    }

    /// Construct an agent wired with default middleware and builtin tools from config.
    #[allow(clippy::too_many_arguments)]
    pub fn from_config(
        config: &AppConfig,
        provider: Arc<dyn ModelProvider>,
        workspace: Arc<Workspace>,
        project_root: &Path,
        thread_id: impl Into<String>,
        run_id: impl Into<String>,
        model_name: Option<&str>,
        plan_mode_override: Option<bool>,
    ) -> Self {
        let base_registry = Arc::new(ToolRegistry::with_builtins());
        let mut tool_ctx =
            ToolContext::new(workspace.clone(), thread_id, run_id).with_tool_config(&config.tools);
        let settings = AgentSettings::from_config(config, model_name, plan_mode_override);
        tool_ctx.default_timeout_secs = config.tools.shell_timeout_secs.max(30);
        let middlewares = MiddlewareChain::for_config(config);
        let registry = if config.subagents.enabled {
            let runner = Arc::new(crate::subagents::SubagentRunner::new(
                provider.clone(),
                base_registry.clone(),
                workspace,
                settings.model_name.clone(),
                &config.subagents,
                &config.tools,
                crate::middleware::MiddlewareChain::default_chain(
                    &config.tools,
                    &config.loop_detection,
                ),
            ));
            Arc::new(crate::subagents::registry_with_subagents(
                &base_registry,
                runner,
            ))
        } else {
            base_registry
        };
        let mut agent =
            Self::new(provider, registry, tool_ctx, settings).with_middlewares(middlewares);
        if config.memory.enabled {
            let path = project_root.join(&config.memory.path);
            let store = Arc::new(crate::memory::MemoryStore::new(
                path,
                config.memory.max_entries,
                config.memory.max_entry_chars,
            ));
            agent.base_tool_context.memory = Some(store.clone());
            agent.memory = Some(store);
        }
        if config.skills.enabled {
            let store = crate::skills::SkillStore::from_config(&config.skills, project_root);
            agent.skills = Some(Arc::new(store));
        }
        agent
    }

    /// Connect configured MCP servers and merge their tools into this agent's registry.
    pub async fn register_mcp_servers(
        &mut self,
        config: &mortenx_core::config::McpAppConfig,
    ) -> Vec<String> {
        let mut reg = (*self.registry).clone();
        let names = crate::mcp::register_configured_servers(&mut reg, config).await;
        if !names.is_empty() {
            self.registry = Arc::new(reg);
        }
        names
    }

    /// Run the agent on `initial_messages` (full conversation, may or may not include system).
    pub async fn run(&self, initial_messages: Vec<Message>, mut ctx: RunContext) -> AgentOutcome {
        // Sync run context with settings/defaults.
        if ctx.model_name.is_empty() {
            ctx.model_name = self.settings.model_name.clone();
        }
        ctx.max_turns = if ctx.max_turns == 0 {
            self.settings.max_turns
        } else {
            ctx.max_turns
        };
        if ctx.system_prompt.is_empty() {
            if self.settings.system_prompt.is_empty() {
                let mut sections = self.settings.dynamic_sections.clone();
                sections.extend(ctx.dynamic_sections.clone());
                ctx.system_prompt = build_system_prompt(&self.settings.agent_config, &sections);
            } else {
                let mut prompt = self.settings.system_prompt.clone();
                let mut sections = self.settings.dynamic_sections.clone();
                sections.extend(ctx.dynamic_sections.clone());
                for section in sections {
                    let trimmed = section.trim();
                    if !trimmed.is_empty() {
                        prompt.push_str("\n\n");
                        prompt.push_str(trimmed);
                    }
                }
                ctx.system_prompt = prompt;
            }
        }
        ctx.thinking = ctx.thinking || self.settings.thinking;
        ctx.plan_mode = ctx.plan_mode || self.settings.plan_mode;
        ctx.tool_output_max_bytes = self.settings.agent_config.tool_output_max_bytes;

        let mut messages = initial_messages;
        // Ensure system message exists at the front.
        if messages.first().map(|m| m.role) != Some(Role::System) {
            messages.insert(0, Message::system(ctx.system_prompt.clone()));
        }

        let mut generated: Vec<Message> = Vec::new();
        let status: RunStatus;
        let mut error: Option<String> = None;
        let mut turns = 0u32;

        let definitions = if self.tools_enabled {
            self.registry.definitions()
        } else {
            Vec::new()
        };

        // Per-run tool context with matching cancellation token.
        let mut tool_ctx = self.base_tool_context.clone();
        tool_ctx.thread_id = ctx.thread_id.clone();
        tool_ctx.run_id = ctx.run_id.clone();
        tool_ctx.cancel = ctx.cancel.clone();
        tool_ctx.todo = Some(ctx.todo.clone());
        tool_ctx.sink = Some(ctx.sink.clone());
        tool_ctx.approver = ctx.approver.clone();
        tool_ctx.run_gate = ctx.gate.clone();

        loop {
            if ctx.turn >= ctx.max_turns {
                status = RunStatus::Error;
                error = Some(format!("reached maximum turns ({})", ctx.max_turns));
                ctx.stop_reason = Some("recursion_capped".into());
                break;
            }
            if ctx.is_cancelled() {
                status = RunStatus::Cancelled;
                error = Some("run cancelled".into());
                break;
            }
            if let Some(gate) = &ctx.gate {
                if let Err(e) = gate.checkpoint().await {
                    status = if ctx.is_cancelled() || matches!(e, MortenxError::Cancelled(_)) {
                        RunStatus::Cancelled
                    } else {
                        RunStatus::Error
                    };
                    error = Some(e.to_string());
                    break;
                }
            }
            ctx.turn += 1;
            turns = ctx.turn;

            ctx.last_user_query = messages
                .iter()
                .rev()
                .find(|m| m.role == Role::User)
                .map(|m| m.text());
            // before_model hooks
            if let Err(e) = self.middlewares.before_model(&mut ctx, &mut messages).await {
                status = RunStatus::Error;
                error = Some(e.to_string());
                break;
            }
            if let Some(reason) = ctx.stop_requested.clone() {
                status = RunStatus::Error;
                error = Some(format!("stopped: {reason}"));
                break;
            }
            if ctx.is_cancelled() {
                status = RunStatus::Cancelled;
                error = Some("run cancelled".into());
                break;
            }

            let mut request = ChatRequest::new(ctx.model_name.clone(), messages.clone());
            request.tools = definitions.clone();
            request.max_tokens = Some(self.settings.max_output_tokens);
            request.thinking = ctx.thinking;

            let cancel = ctx.cancel.clone();
            let provider = self.provider.clone();
            let sink = ctx.sink.clone();
            let delta_metadata = json!({
                "langgraph_node": "model",
                "model": ctx.model_name,
                "turn": ctx.turn,
                "delta": true,
            });
            let on_delta: mortenx_llm::DeltaSink = Arc::new(move |delta: &str| {
                if !delta.is_empty() {
                    sink.emit(AgentEvent::MessageDelta {
                        delta: delta.to_string(),
                        metadata: delta_metadata.clone(),
                    });
                }
            });
            let result: Result<ModelResponse> = tokio::select! {
                _ = cancel.cancelled() => Err(MortenxError::Cancelled("run cancelled".into())),
                r = provider.chat_stream(request, Some(on_delta)) => r,
            };

            let mut response = match result {
                Ok(r) => r,
                Err(e) => {
                    if matches!(e, MortenxError::Cancelled(_)) || ctx.is_cancelled() {
                        status = RunStatus::Cancelled;
                    } else {
                        status = RunStatus::Error;
                    }
                    error = Some(e.to_string());
                    break;
                }
            };

            ctx.total_usage.add(response.usage);

            if let Err(e) = self.middlewares.after_model(&mut ctx, &mut response).await {
                status = RunStatus::Error;
                error = Some(e.to_string());
                break;
            }

            let assistant = response.message.clone();
            let has_tool_calls = !assistant.tool_calls.is_empty();
            messages.push(assistant.clone());
            generated.push(assistant.clone());

            ctx.emit(AgentEvent::Message {
                message: assistant.clone(),
                metadata: json!({
                    "langgraph_node": "model",
                    "model": ctx.model_name,
                    "turn": ctx.turn,
                }),
            });
            ctx.emit(AgentEvent::Update {
                node: "model".into(),
                update: json!({"messages": [assistant]}),
            });
            ctx.emit(AgentEvent::Values {
                values: json!({"messages": visible_messages(&messages)}),
            });

            if !has_tool_calls {
                status = RunStatus::Success;
                break;
            }

            if let Some(gate) = &ctx.gate {
                if let Err(e) = gate.checkpoint().await {
                    status = if ctx.is_cancelled() || matches!(e, MortenxError::Cancelled(_)) {
                        RunStatus::Cancelled
                    } else {
                        RunStatus::Error
                    };
                    error = Some(e.to_string());
                    break;
                }
            }
            tool_ctx.parent_context = Some(Arc::new(visible_messages(&messages)));
            tool_ctx.approver = ctx.approver.clone();
            tool_ctx.run_gate = ctx.gate.clone();

            let mut calls = assistant.tool_calls.clone();
            let max_calls = self.settings.max_tool_calls_per_turn as usize;
            let total_calls = calls.len();
            let mut results_slots: Vec<Option<ToolResult>> = vec![None; total_calls];
            if calls.len() > max_calls {
                for (offset, call) in calls.drain(max_calls..).enumerate() {
                    results_slots[max_calls + offset] = Some(ToolResult::error(
                        call.id,
                        call.name,
                        format!("too many tool calls in one turn (max {max_calls})"),
                    ));
                }
            }

            // Sequential hook pass (loop detection / approvals), then run all
            // allowed calls concurrently and stream status/results as they finish.
            let mut pending: FuturesUnordered<BoxFuture<'static, (usize, ToolResult)>> =
                FuturesUnordered::new();
            let mut policy_stop: Option<String> = None;
            for (index, call) in calls.iter().enumerate() {
                let decision = if self.tools_enabled {
                    match self.middlewares.before_tool(&mut ctx, call).await {
                        Ok(d) => d,
                        Err(e) => ToolDecision::Deny(e.to_string()),
                    }
                } else {
                    ToolDecision::Deny("tools are disabled".into())
                };
                match decision {
                    ToolDecision::Allow => {
                        ctx.emit(AgentEvent::ToolStart {
                            call: call.clone(),
                            metadata: json!({
                                "langgraph_node": "tools",
                                "turn": ctx.turn,
                                "index": index,
                                "total": total_calls,
                                "status": "running",
                            }),
                        });
                        let registry = self.registry.clone();
                        let call_owned = call.clone();
                        let tool_ctx_clone = tool_ctx.clone();
                        pending.push(
                            async move {
                                let result = registry.execute(&call_owned, &tool_ctx_clone).await;
                                (index, result)
                            }
                            .boxed(),
                        );
                    }
                    ToolDecision::Deny(reason) => {
                        results_slots[index] =
                            Some(ToolResult::error(&call.id, &call.name, reason));
                    }
                    ToolDecision::Stop(reason) => {
                        ctx.emit(AgentEvent::Custom {
                            name: "tool_policy_denied".into(),
                            data: json!({
                                "tool": call.name,
                                "tool_call_id": call.id,
                                "reason": reason,
                            }),
                        });
                        policy_stop = Some(reason);
                        break;
                    }
                }
            }
            if let Some(reason) = policy_stop {
                status = RunStatus::Error;
                error = Some(reason);
                ctx.stop_reason = Some("tool_call_policy_denied".into());
                ctx.stop_requested = Some("tool_call_policy_denied".into());
                break;
            }

            // Emit immediately-completed (denied / overflow) results first.
            for index in 0..results_slots.len() {
                let Some(mut result) = results_slots[index].clone() else {
                    continue;
                };
                self.middlewares.after_tool(&mut ctx, &mut result).await;
                results_slots[index] = Some(result.clone());
                ctx.emit(AgentEvent::ToolResult {
                    result: result.clone(),
                });
                let mut snapshot = messages.clone();
                snapshot.extend(completed_tool_messages(&results_slots));
                ctx.emit(AgentEvent::Values {
                    values: json!({"messages": visible_messages(&snapshot)}),
                });
            }

            // Poll concurrent tool executions and emit progress as each completes.
            while let Some((index, mut result)) = pending.next().await {
                self.middlewares.after_tool(&mut ctx, &mut result).await;
                results_slots[index] = Some(result.clone());
                ctx.emit(AgentEvent::ToolResult {
                    result: result.clone(),
                });
                let mut snapshot = messages.clone();
                snapshot.extend(completed_tool_messages(&results_slots));
                ctx.emit(AgentEvent::Values {
                    values: json!({"messages": visible_messages(&snapshot)}),
                });
            }

            let mut tool_messages = Vec::new();
            for result in results_slots.into_iter().flatten() {
                let msg = Message::tool_result(
                    &result.tool_call_id,
                    &result.name,
                    result.content.clone(),
                );
                messages.push(msg.clone());
                generated.push(msg.clone());
                tool_messages.push(msg);
            }
            ctx.emit(AgentEvent::Update {
                node: "tools".into(),
                update: json!({"messages": tool_messages}),
            });
            ctx.emit(AgentEvent::Values {
                values: json!({"messages": visible_messages(&messages)}),
            });

            if ctx.is_cancelled() {
                status = RunStatus::Cancelled;
                error = Some("run cancelled".into());
                break;
            }
            if let Some(reason) = ctx.stop_requested.clone() {
                status = RunStatus::Error;
                error = Some(format!("stopped: {reason}"));
                break;
            }
        }

        self.middlewares.after_run(&mut ctx).await;

        AgentOutcome {
            status,
            messages,
            new_messages: generated,
            usage: ctx.total_usage,
            error,
            stop_reason: ctx.stop_reason.clone(),
            title: ctx.title.clone(),
            turns,
            metadata: ctx.metadata.clone(),
        }
    }
}

/// Build tool result messages for completed slots, preserving call order.
fn completed_tool_messages(slots: &[Option<ToolResult>]) -> Vec<Message> {
    slots
        .iter()
        .filter_map(|slot| {
            slot.as_ref().map(|result| {
                Message::tool_result(&result.tool_call_id, &result.name, result.content.clone())
            })
        })
        .collect()
}

/// Return messages visible to UI projections (excludes hidden messages).
pub fn visible_messages(messages: &[Message]) -> Vec<Message> {
    messages.iter().filter(|m| !m.hidden).cloned().collect()
}

/// Helper to construct a RunContext with a sink and cancellation token.
pub fn run_context(
    thread_id: impl Into<String>,
    run_id: impl Into<String>,
    sink: Arc<dyn EventSink>,
    cancel: tokio_util::sync::CancellationToken,
) -> RunContext {
    let mut ctx = RunContext::new(thread_id, run_id);
    ctx.sink = sink;
    ctx.cancel = cancel;
    ctx
}

/// Resolve workspace root from config and project root.
pub fn build_workspace(config: &AppConfig, project_root: &Path) -> Result<Arc<Workspace>> {
    let root = config.resolve_path(project_root, &config.sandbox.root);
    let ws = Workspace::new(root)?.with_allow_symlinks(config.sandbox.allow_symlinks);
    Ok(Arc::new(ws))
}

/// Default tools config helper for tests.
pub fn test_tools_config() -> ToolsConfig {
    ToolsConfig::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::CollectingSink;
    use mortenx_core::config::LoopDetectionConfig;
    use mortenx_core::ToolCall;
    use mortenx_llm::{MockProvider, ModelResponse};
    use serde_json::json;
    use std::sync::Arc;

    fn setup(provider: Arc<dyn ModelProvider>) -> (tempfile::TempDir, Agent, Arc<CollectingSink>) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let tool_ctx = ToolContext::new(ws, "t1", "r1");
        let settings = AgentSettings {
            model_config_name: "mock".into(),
            model_name: "mock-1".into(),
            max_turns: 5,
            max_tool_calls_per_turn: 8,
            max_output_tokens: 1024,
            thinking: false,
            plan_mode: false,
            system_prompt: "test system".into(),
            dynamic_sections: vec![],
            agent_config: AgentConfig::default(),
        };
        let mut chain = MiddlewareChain::default_chain(
            &ToolsConfig::default(),
            &LoopDetectionConfig::default(),
        );
        chain.push(Arc::new(crate::middleware::TokenBudgetMiddleware {
            config: mortenx_core::config::TokenBudgetConfig::default(),
        }));
        let agent = Agent::new(
            provider,
            Arc::new(ToolRegistry::with_builtins()),
            tool_ctx,
            settings,
        )
        .with_middlewares(chain);
        let sink = Arc::new(CollectingSink::new());
        (dir, agent, sink)
    }

    async fn run_agent(agent: &Agent, sink: Arc<CollectingSink>, user: &str) -> AgentOutcome {
        let ctx = run_context("t1", "r1", sink, tokio_util::sync::CancellationToken::new());
        agent.run(vec![Message::user(user)], ctx).await
    }

    #[tokio::test]
    async fn from_config_uses_wire_model_not_local_name() {
        use mortenx_core::config::parse_config_str;
        let yaml = r#"
models:
  - name: "local-display-name"
    provider: "mock"
    model: "cloud-wire-model-v1"
default_model: "local-display-name"
"#;
        let cfg = parse_config_str(yaml).unwrap();
        let settings = AgentSettings::from_config(&cfg, Some("local-display-name"), None);
        assert_eq!(settings.model_config_name, "local-display-name");
        assert_eq!(settings.model_name, "cloud-wire-model-v1");

        let provider = Arc::new(MockProvider::new("cloud-wire-model-v1"));
        provider.push_text("ok");
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let tool_ctx = ToolContext::new(ws, "t", "r");
        let agent = Agent::new(
            provider.clone(),
            Arc::new(ToolRegistry::with_builtins()),
            tool_ctx,
            settings,
        );
        let sink = Arc::new(CollectingSink::new());
        let ctx = run_context("t", "r", sink, tokio_util::sync::CancellationToken::new());
        let outcome = agent.run(vec![Message::user("hi")], ctx).await;
        assert_eq!(outcome.status, RunStatus::Success);
        let reqs = provider.recorded_requests();
        assert_eq!(reqs[0].model, "cloud-wire-model-v1");
    }

    #[tokio::test]
    async fn simple_text_run() {
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("hello back");
        let (_d, agent, sink) = setup(provider.clone());
        let outcome = run_agent(&agent, sink.clone(), "hi").await;
        assert_eq!(outcome.status, RunStatus::Success);
        assert_eq!(outcome.new_messages.len(), 1);
        assert_eq!(outcome.new_messages[0].text(), "hello back");
        assert_eq!(outcome.messages[0].role, Role::System);
        assert_eq!(outcome.messages[0].text(), "test system");
        assert_eq!(outcome.turns, 1);
        let events = sink.events();
        assert!(events
            .iter()
            .any(|e| matches!(e, AgentEvent::Message { .. })));
        assert!(events
            .iter()
            .any(|e| matches!(e, AgentEvent::Update { node, .. } if node == "model")));
        assert!(events
            .iter()
            .any(|e| matches!(e, AgentEvent::Values { .. })));
        let recorded = provider.recorded_requests();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].model, "mock-1");
        assert!(!recorded[0].tools.is_empty());
    }

    #[tokio::test]
    async fn tool_call_loop_writes_file() {
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_tool_calls(vec![ToolCall::new(
            "call_1",
            "write_file",
            json!({"path": "hello.txt", "content": "from agent"}),
        )]);
        provider.push_text("done");
        let (dir, agent, sink) = setup(provider.clone());
        let outcome = run_agent(&agent, sink.clone(), "write a file").await;
        assert_eq!(outcome.status, RunStatus::Success, "{:?}", outcome.error);
        assert_eq!(outcome.turns, 2);
        assert_eq!(outcome.new_messages.len(), 3); // assistant tool call, tool result, final assistant
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hello.txt")).unwrap(),
            "from agent"
        );
        let events = sink.events();
        assert!(events
            .iter()
            .any(|e| matches!(e, AgentEvent::Update { node, .. } if node == "tools")));
        assert!(events
            .iter()
            .any(|e| matches!(e, AgentEvent::ToolResult { .. })));
        // Model saw 3 messages on second call: user, assistant tool call, tool result
        let reqs = provider.recorded_requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[1].messages.len(), 4); // system, user, assistant tool call, tool result
    }

    #[tokio::test]
    async fn parallel_tool_batch_runs_concurrently_and_streams_status() {
        use mortenx_core::ToolDefinition;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct BarrierTool {
            name: &'static str,
            started: Arc<AtomicUsize>,
        }
        #[async_trait::async_trait]
        impl crate::tools::Tool for BarrierTool {
            fn name(&self) -> &str {
                self.name
            }
            fn definition(&self) -> ToolDefinition {
                ToolDefinition::new(self.name, "barrier tool", json!({"type": "object"}))
            }
            async fn execute(&self, _call: &ToolCall, _ctx: &ToolContext) -> Result<String> {
                self.started.fetch_add(1, Ordering::SeqCst);
                let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(500);
                while self.started.load(Ordering::SeqCst) < 2 {
                    if tokio::time::Instant::now() >= deadline {
                        return Err(MortenxError::Tool("tools did not run in parallel".into()));
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
                Ok(format!("{} ok", self.name))
            }
        }

        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_tool_calls(vec![
            ToolCall::new("call_a", "barrier_a", json!({})),
            ToolCall::new("call_b", "barrier_b", json!({})),
        ]);
        provider.push_text("all done");
        let (_d, mut agent, sink) = setup(provider.clone());
        let started = Arc::new(AtomicUsize::new(0));
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(BarrierTool {
            name: "barrier_a",
            started: started.clone(),
        }));
        registry.register(Arc::new(BarrierTool {
            name: "barrier_b",
            started: started.clone(),
        }));
        agent.registry = Arc::new(registry);
        let outcome = run_agent(&agent, sink.clone(), "run both").await;
        assert_eq!(outcome.status, RunStatus::Success, "{:?}", outcome.error);

        let events = sink.events();
        let starts: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ToolStart { call, metadata } => {
                    Some((call.id.clone(), metadata.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0].0, "call_a");
        assert_eq!(starts[1].0, "call_b");
        assert_eq!(starts[0].1["status"], "running");
        let results: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ToolResult { result } => Some(result.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| !r.is_error), "{results:?}");

        // Tool result messages keep original call order.
        let tool_msgs: Vec<_> = outcome
            .messages
            .iter()
            .filter(|m| m.role == Role::Tool)
            .collect();
        assert_eq!(tool_msgs.len(), 2);
        assert_eq!(tool_msgs[0].tool_call_id.as_deref(), Some("call_a"));
        assert_eq!(tool_msgs[1].tool_call_id.as_deref(), Some("call_b"));

        // Progressive values snapshots update as tools complete.
        let counts: Vec<usize> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Values { values } => Some(
                    values["messages"]
                        .as_array()
                        .map(|a| a.iter().filter(|m| m["role"] == "tool").count())
                        .unwrap_or(0),
                ),
                _ => None,
            })
            .collect();
        assert!(counts.contains(&1), "{counts:?}");
        assert!(counts.contains(&2), "{counts:?}");

        let reqs = provider.recorded_requests();
        assert_eq!(
            reqs[1]
                .messages
                .iter()
                .filter(|m| m.role == Role::Tool)
                .count(),
            2
        );
    }

    #[tokio::test]
    async fn loop_detection_denies_repeated_tool_calls() {
        let provider = Arc::new(MockProvider::new("mock-1"));
        for i in 0..4 {
            provider.push_tool_calls(vec![ToolCall::new(
                format!("c{i}"),
                "read_file",
                json!({"path": "missing.txt"}),
            )]);
        }
        provider.push_text("give up");
        let (_d, mut agent, sink) = setup(provider);
        agent.middlewares = MiddlewareChain::default_chain(
            &ToolsConfig::default(),
            &LoopDetectionConfig {
                enabled: true,
                max_repeated_calls: 2,
                window: 10,
            },
        );
        let outcome = run_agent(&agent, sink.clone(), "loop").await;
        assert_eq!(outcome.status, RunStatus::Success);
        // At least one result should mention loop detected.
        let events = sink.events();
        let loop_errors: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::ToolResult { result } if result.content.contains("loop detected") => {
                    Some(result)
                }
                _ => None,
            })
            .collect();
        assert!(!loop_errors.is_empty());
    }

    #[tokio::test]
    async fn max_turns_exhausted_is_error() {
        let provider = Arc::new(MockProvider::new("mock-1"));
        for i in 0..10 {
            provider.push_tool_calls(vec![ToolCall::new(format!("c{i}"), "list_dir", json!({}))]);
        }
        let (_d, mut agent, sink) = setup(provider);
        agent.settings.max_turns = 2;
        let outcome = run_agent(&agent, sink, "forever").await;
        assert_eq!(outcome.status, RunStatus::Error);
        assert_eq!(outcome.stop_reason.as_deref(), Some("recursion_capped"));
        assert!(outcome.error.unwrap().contains("maximum turns"));
    }

    #[tokio::test]
    async fn cancellation_stops_run() {
        let provider = Arc::new(MockProvider::new("mock-1").with_delay_ms(1000));
        provider.push_text("late");
        let (_d, agent, sink) = setup(provider);
        let token = tokio_util::sync::CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            t2.cancel();
        });
        let ctx = run_context("t1", "r1", sink, token);
        let outcome = agent.run(vec![Message::user("hi")], ctx).await;
        assert_eq!(outcome.status, RunStatus::Cancelled);
    }

    #[tokio::test]
    async fn provider_error_sets_error_status() {
        struct ErrProvider;
        #[async_trait::async_trait]
        impl ModelProvider for ErrProvider {
            fn provider_name(&self) -> &str {
                "err"
            }
            fn model_name(&self) -> &str {
                "err"
            }
            async fn chat(&self, _r: ChatRequest) -> Result<ModelResponse> {
                Err(MortenxError::Model("boom".into()))
            }
        }
        let (_d, agent, sink) = setup(Arc::new(ErrProvider));
        let outcome = run_agent(&agent, sink, "hi").await;
        assert_eq!(outcome.status, RunStatus::Error);
        assert!(outcome.error.unwrap().contains("boom"));
    }

    #[tokio::test]
    async fn enrich_context_injects_skill_and_memory() {
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("ok");
        let (_d, mut agent, sink) = setup(provider.clone());
        agent.memory = Some(Arc::new(crate::memory::MemoryStore::in_memory(10)));
        agent
            .memory
            .as_ref()
            .unwrap()
            .add("Project uses axum", Some("project".into()))
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = crate::skills::SkillStore::new(vec![dir.path().join("skills")]);
        store
            .create(&crate::skills::Skill {
                name: "research".into(),
                description: "Research deeply".into(),
                body: "Use multiple sources.".into(),
                allowed_tools: vec![],
                license: None,
                compatibility: None,
                metadata: json!({}),
                path: None,
            })
            .unwrap();
        agent.skills = Some(Arc::new(store));
        let mut ctx = run_context("t1", "r1", sink, tokio_util::sync::CancellationToken::new());
        agent.enrich_context(&mut ctx, "/research how does axum work");
        let outcome = agent
            .run(vec![Message::user("/research how does axum work")], ctx)
            .await;
        assert_eq!(outcome.status, RunStatus::Success);
        let req = &provider.recorded_requests()[0];
        let sys = req.messages[0].text();
        assert!(sys.contains("Project uses axum"));
        assert!(sys.contains("Active Skill: research"));
        assert!(sys.contains("Use multiple sources."));
        assert!(sys.contains("`research`: Research deeply"));
    }
}
