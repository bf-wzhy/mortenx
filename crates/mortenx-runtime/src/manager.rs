use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dashmap::DashMap;
use mortenx_core::config::{McpAppConfig, McpServerConfig, ModelConfig};
use mortenx_core::event::EventCategory;
use mortenx_core::{
    AppConfig, Message, MortenxError, Result, Role, RunEvent, RunStatus, StreamFrame,
};
use mortenx_core::{ToolResult, Usage};
use mortenx_harness::events::{AgentEvent, EventSink};
use mortenx_harness::{run_context, Agent, RunContext, Workspace};
use mortenx_llm::{create_provider, ModelProvider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::paths::RuntimePaths;
use crate::store::{NewThread, Project, RunRecord, SqliteStore, ThreadRecord};

/// Factory used to create model providers (injectable for tests).
pub type ProviderFactory =
    Arc<dyn Fn(&ModelConfig) -> Result<Arc<dyn ModelProvider>> + Send + Sync>;

fn default_provider_factory() -> ProviderFactory {
    Arc::new(|cfg: &ModelConfig| create_provider(cfg))
}

/// Run config sub-object (`config.configurable`, `config.recursion_limit`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunRequestConfig {
    #[serde(default)]
    pub recursion_limit: Option<u32>,
    #[serde(default)]
    pub configurable: HashMap<String, Value>,
    #[serde(default)]
    pub context: Value,
}

/// Request body for creating a run (mirrors LangGraph-compatible payload).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RunCreateRequest {
    #[serde(default)]
    pub assistant_id: Option<String>,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub config: Option<RunRequestConfig>,
    #[serde(default)]
    pub context: Value,
    #[serde(default)]
    pub stream_mode: Option<Vec<String>>,
    #[serde(default)]
    pub on_disconnect: Option<String>,
    #[serde(default)]
    pub multitask_strategy: Option<String>,
    #[serde(default)]
    pub metadata: Value,
}

/// Envelope broadcast to live SSE subscribers.
#[derive(Debug, Clone)]
pub struct StreamFrameEnvelope {
    pub thread_id: String,
    pub run_id: String,
    pub seq: i64,
    pub frame: StreamFrame,
}

/// Extract input messages from a run `input` value.
///
/// Accepts a plain string (one user message) or `{messages: [...]}`.
pub fn extract_messages(input: &Value) -> Result<Vec<Message>> {
    match input {
        Value::String(s) => {
            if s.trim().is_empty() {
                return Err(MortenxError::InvalidInput(
                    "input message must not be empty".into(),
                ));
            }
            Ok(vec![Message::user(s.clone())])
        }
        Value::Object(map) => {
            let Some(arr) = map.get("messages") else {
                return Err(MortenxError::InvalidInput(
                    "input.messages is required".into(),
                ));
            };
            let arr = arr.as_array().ok_or_else(|| {
                MortenxError::InvalidInput("input.messages must be an array".into())
            })?;
            if arr.is_empty() {
                return Err(MortenxError::InvalidInput(
                    "input.messages must not be empty".into(),
                ));
            }
            let mut out = Vec::new();
            for (idx, raw) in arr.iter().enumerate() {
                let mut msg: Message = serde_json::from_value(raw.clone()).map_err(|e| {
                    MortenxError::InvalidInput(format!("invalid message at index {idx}: {e}"))
                })?;
                if msg.created_at.as_deref().unwrap_or("").trim().is_empty() {
                    msg.created_at = Some(mortenx_core::now_rfc3339());
                }
                out.push(msg);
            }
            Ok(out)
        }
        Value::Null => Err(MortenxError::InvalidInput("input is required".into())),
        _ => Err(MortenxError::InvalidInput(
            "input must be a string or an object with messages".into(),
        )),
    }
}

/// Convert an agent event into persisted event parts.
pub fn agent_event_to_run_event(event: &AgentEvent) -> (String, EventCategory, Value) {
    match event {
        AgentEvent::Message { message, metadata } => (
            "message.assistant".into(),
            EventCategory::Message,
            json!({"message": message, "metadata": metadata}),
        ),
        AgentEvent::MessageDelta { delta, metadata } => (
            "message.delta".into(),
            EventCategory::Message,
            json!({"delta": delta, "metadata": metadata}),
        ),
        AgentEvent::Values { values } => (
            "state.values".into(),
            EventCategory::Outputs,
            json!({"values": values}),
        ),
        AgentEvent::Update { node, update } => (
            "graph.update".into(),
            EventCategory::Trace,
            json!({"node": node, "update": update}),
        ),
        AgentEvent::Custom { name, data } => {
            let short: String = name.chars().take(20).collect();
            (
                format!("custom.{short}"),
                EventCategory::Middleware,
                json!({"name": name, "data": data}),
            )
        }
        AgentEvent::ToolStart { call, metadata } => (
            "tool.start".into(),
            EventCategory::Trace,
            json!({
                "tool_call_id": call.id,
                "name": call.name,
                "arguments": call.arguments,
                "metadata": metadata,
            }),
        ),
        AgentEvent::ToolResult { result } => (
            "tool.result".into(),
            EventCategory::Trace,
            json!({
                "tool_call_id": result.tool_call_id,
                "name": result.name,
                "content": result.content,
                "is_error": result.is_error,
            }),
        ),
    }
}

/// Map a persisted run event to an SSE frame (None for events without a frame).
pub fn run_event_to_frame(event: &RunEvent) -> Option<StreamFrame> {
    match event.event_type.as_str() {
        "run.start" => Some(StreamFrame::new(
            "metadata",
            json!({"run_id": event.run_id, "thread_id": event.thread_id}),
        )),
        "run.end" => Some(StreamFrame::new("end", event.content.clone())),
        "run.error" => Some(StreamFrame::new("error", event.content.clone())),
        "message.assistant" => {
            let message = event.content.get("message").cloned().unwrap_or(Value::Null);
            let metadata = event
                .content
                .get("metadata")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Some(StreamFrame::new(
                "messages-tuple",
                json!([message, metadata]),
            ))
        }
        "message.delta" => {
            let delta = event.content.get("delta").cloned().unwrap_or(Value::Null);
            let metadata = event
                .content
                .get("metadata")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Some(StreamFrame::new(
                "messages-tuple",
                json!([{"role": "assistant", "content": delta}, metadata]),
            ))
        }
        "state.values" => {
            let values = event
                .content
                .get("values")
                .cloned()
                .unwrap_or_else(|| event.content.clone());
            Some(StreamFrame::new("values", values))
        }
        "graph.update" => Some(StreamFrame::new("updates", event.content.clone())),
        "tool.start" => Some(StreamFrame::new(
            "custom",
            json!({"name": "tool_start", "data": event.content}),
        )),
        "tool.result" => Some(StreamFrame::new(
            "custom",
            json!({"name": "tool_result", "data": event.content}),
        )),
        other if other.starts_with("custom.") => {
            Some(StreamFrame::new("custom", event.content.clone()))
        }
        _ => None,
    }
}

struct RunEventSink {
    store: Arc<SqliteStore>,
    tx: broadcast::Sender<StreamFrameEnvelope>,
    thread_id: String,
    run_id: String,
}

impl EventSink for RunEventSink {
    fn emit(&self, event: AgentEvent) {
        let raw_payload = serde_json::to_string(&event).ok();
        let (event_type, category, content) = agent_event_to_run_event(&event);
        match self.store.append_event_with_raw(
            &self.thread_id,
            &self.run_id,
            &event_type,
            category,
            content,
            json!({}),
            raw_payload,
        ) {
            Ok(stored) => {
                if let Some(frame) = run_event_to_frame(&stored) {
                    let _ = self.tx.send(StreamFrameEnvelope {
                        thread_id: self.thread_id.clone(),
                        run_id: self.run_id.clone(),
                        seq: stored.seq,
                        frame,
                    });
                }
            }
            Err(e) => tracing::warn!(error = %e, "failed to persist run event"),
        }
    }
}

/// Central runtime: SQLite persistence, run execution, cancellation and SSE broadcast.
pub struct RunManager {
    store: Arc<SqliteStore>,
    config: Arc<AppConfig>,
    paths: RuntimePaths,
    provider_factory: ProviderFactory,
    active: DashMap<String, CancellationToken>,
    tx: broadcast::Sender<StreamFrameEnvelope>,
}

impl RunManager {
    pub fn new(config: AppConfig, project_root: impl AsRef<Path>) -> Result<Self> {
        let project_root = project_root.as_ref();
        let db_path = config.resolve_path(project_root, &config.storage.path);
        let store = Arc::new(SqliteStore::open(db_path)?);
        let workspace_root = config.resolve_path(project_root, &config.sandbox.root);
        let paths = RuntimePaths::new(project_root, workspace_root);
        std::fs::create_dir_all(paths.home())?;
        let (tx, _rx) = broadcast::channel(2048);
        Ok(Self {
            store,
            config: Arc::new(config),
            paths,
            provider_factory: default_provider_factory(),
            active: DashMap::new(),
            tx,
        })
    }

    pub fn with_provider_factory(mut self, factory: ProviderFactory) -> Self {
        self.provider_factory = factory;
        self
    }

    pub fn with_store(mut self, store: Arc<SqliteStore>) -> Self {
        self.store = store;
        self
    }

    pub fn store(&self) -> &Arc<SqliteStore> {
        &self.store
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn paths(&self) -> &RuntimePaths {
        &self.paths
    }

    /// Effective workspace directory for a thread. Threads assigned to a
    /// project share the project workspace (so `shared/` is visible across
    /// conversations); other threads use their own workspace.
    pub fn thread_workspace_dir(&self, thread_id: &str) -> Result<std::path::PathBuf> {
        let thread = self.store.get_thread(thread_id)?;
        if let Some(pid) = thread.project_id.as_deref() {
            if self.store.get_project(pid).is_ok() {
                return self.paths.project_workspace(pid);
            }
        }
        self.paths.thread_workspace(thread_id)
    }

    pub fn create_thread(&self, input: NewThread) -> Result<ThreadRecord> {
        self.store.create_thread(input)
    }

    fn validate_request(&self, req: &RunCreateRequest) -> Result<()> {
        if let Some(modes) = &req.stream_mode {
            const SUPPORTED: &[&str] = &[
                "values",
                "messages-tuple",
                "custom",
                "updates",
                "debug",
                "tasks",
                "checkpoints",
            ];
            for m in modes {
                if !SUPPORTED.contains(&m.as_str()) {
                    return Err(MortenxError::InvalidInput(format!(
                        "unsupported stream_mode `{m}`; supported: {}",
                        SUPPORTED.join(", ")
                    )));
                }
            }
        }
        if let Some(od) = &req.on_disconnect {
            if !matches!(od.as_str(), "cancel" | "continue") {
                return Err(MortenxError::InvalidInput(
                    "on_disconnect must be `cancel` or `continue`".into(),
                ));
            }
        }
        if let Some(ms) = &req.multitask_strategy {
            if !matches!(ms.as_str(), "reject" | "rollback" | "interrupt") {
                return Err(MortenxError::InvalidInput(
                    "multitask_strategy must be `reject`, `rollback` or `interrupt`".into(),
                ));
            }
        }
        Ok(())
    }

    fn requested_model_name(&self, req: &RunCreateRequest) -> String {
        let from_configurable = req
            .config
            .as_ref()
            .and_then(|c| c.configurable.get("model_name"))
            .and_then(|v| v.as_str());
        let from_context = req
            .config
            .as_ref()
            .and_then(|c| c.context.get("model_name"))
            .and_then(|v| v.as_str())
            .or_else(|| req.context.get("model_name").and_then(|v| v.as_str()));
        let context_value = req
            .config
            .as_ref()
            .and_then(|c| c.context.get("model"))
            .and_then(|v| v.as_str())
            .or_else(|| req.context.get("model").and_then(|v| v.as_str()));
        from_configurable
            .or(from_context)
            .or(context_value)
            .map(String::from)
            .unwrap_or_else(|| {
                self.config
                    .default_model_name()
                    .unwrap_or("mock")
                    .to_string()
            })
    }

    /// Create a run, validate the request and spawn its background execution.
    pub fn create_run(
        self: &Arc<Self>,
        thread_id: &str,
        req: RunCreateRequest,
        idempotency_key: Option<&str>,
    ) -> Result<RunRecord> {
        self.store.get_thread(thread_id)?;
        self.validate_request(&req)?;
        let messages = extract_messages(&req.input)?;
        let model_name = self.requested_model_name(&req);
        let config = req.config.clone().unwrap_or_default();
        let plan_mode = config
            .configurable
            .get("is_plan_mode")
            .and_then(|v| v.as_bool())
            .unwrap_or(self.config.agent.plan_mode);
        let thinking = config
            .configurable
            .get("thinking_enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // Idempotency: reuse existing run (conflict when input differs).
        if let Some(key) = idempotency_key {
            if key.len() > 255 {
                return Err(MortenxError::InvalidInput(
                    "Idempotency-Key must be at most 255 characters".into(),
                ));
            }
            if let Some(existing) = self
                .store
                .list_runs(thread_id, 100)?
                .into_iter()
                .find(|r| r.idempotency_key.as_deref() == Some(key))
            {
                if existing.input != req.input {
                    return Err(MortenxError::Conflict(
                        "Idempotency-Key reused with different input".into(),
                    ));
                }
                return Ok(existing);
            }
        }

        // Multitask strategy for an active run on this thread.
        if let Some(active) = self.store.active_run_for_thread(thread_id)? {
            let strategy = req.multitask_strategy.as_deref().unwrap_or("reject");
            match strategy {
                "reject" => {
                    return Err(MortenxError::Conflict(format!(
                        "thread `{thread_id}` already has active run `{}`",
                        active.id
                    )));
                }
                "interrupt" | "rollback" => {
                    self.cancel_run(&active.id)?;
                }
                _ => {}
            }
        }

        let run = self.store.create_run(
            thread_id,
            &req.input,
            Some(&model_name),
            &req.metadata,
            idempotency_key,
        )?;

        let token = CancellationToken::new();
        self.active.insert(run.id.clone(), token.clone());
        let manager = Arc::clone(self);
        let run_id = run.id.clone();
        let thread_id_owned = thread_id.to_string();
        let recursion_limit = config.recursion_limit;
        tokio::spawn(async move {
            manager
                .execute_run(
                    run_id,
                    thread_id_owned,
                    messages,
                    model_name,
                    plan_mode,
                    thinking,
                    recursion_limit,
                    token,
                )
                .await;
        });
        Ok(run)
    }

    /// Create and start a run for a scheduled task (manual trigger or scheduler tick).
    pub fn trigger_scheduled_task(self: &Arc<Self>, task_id: &str) -> Result<(String, RunRecord)> {
        let task = self.store.get_scheduled_task(task_id)?;
        if task.prompt.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "scheduled task has no prompt to run".into(),
            ));
        }
        let thread_id = match task.thread_id.clone() {
            Some(tid) => {
                self.store.get_thread(&tid)?;
                tid
            }
            None => {
                self.store
                    .create_thread(NewThread {
                        title: Some(task.name.clone()),
                        ..Default::default()
                    })?
                    .id
            }
        };
        let mut configurable = HashMap::new();
        if let Some(m) = &task.model_name {
            configurable.insert("model_name".to_string(), json!(m));
        }
        let req = RunCreateRequest {
            input: json!({"messages": [{"role": "user", "content": task.prompt}]}),
            config: Some(RunRequestConfig {
                configurable,
                ..Default::default()
            }),
            ..Default::default()
        };
        let run = self.create_run(&thread_id, req, None)?;
        Ok((thread_id, run))
    }

    /// Persist an event and broadcast its SSE frame to live subscribers.
    pub fn publish_event(
        &self,
        thread_id: &str,
        run_id: &str,
        event_type: &str,
        category: EventCategory,
        content: Value,
        metadata: Value,
    ) -> Result<RunEvent> {
        let stored = self
            .store
            .append_event(thread_id, run_id, event_type, category, content, metadata)?;
        if let Some(frame) = run_event_to_frame(&stored) {
            let _ = self.tx.send(StreamFrameEnvelope {
                thread_id: thread_id.to_string(),
                run_id: run_id.to_string(),
                seq: stored.seq,
                frame,
            });
        }
        Ok(stored)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_run(
        self: Arc<Self>,
        run_id: String,
        thread_id: String,
        input_messages: Vec<Message>,
        model_name: String,
        plan_mode: bool,
        thinking: bool,
        recursion_limit: Option<u32>,
        token: CancellationToken,
    ) {
        let this = Arc::clone(&self);
        let result = this
            .execute_run_inner(
                &run_id,
                &thread_id,
                input_messages,
                &model_name,
                plan_mode,
                thinking,
                recursion_limit,
                token.clone(),
            )
            .await;
        self.active.remove(&run_id);
        let _ = &token;
        if let Err(e) = result {
            tracing::warn!(run_id = %run_id, error = %e, "run failed to execute");
            let _ = self.publish_event(
                &thread_id,
                &run_id,
                "run.error",
                EventCategory::Error,
                json!({"name": "RunError", "message": e.to_string()}),
                json!({}),
            );
            let _ =
                self.store
                    .finish_run(&run_id, RunStatus::Error, None, Some(&e.to_string()), None);
            let _ = self.publish_event(
                &thread_id,
                &run_id,
                "run.end",
                EventCategory::Trace,
                json!({"status": "error", "error": e.to_string()}),
                json!({}),
            );
        }
    }

    fn mcp_config_for_agent(&self, agent_id: &str) -> McpAppConfig {
        let servers = self
            .store
            .list_agent_mcp_servers(agent_id)
            .unwrap_or_default()
            .into_iter()
            .map(|record| McpServerConfig {
                name: record.name,
                command: record.command,
                args: record.args,
                env: record.env,
                enabled: record.enabled,
            })
            .collect();
        McpAppConfig { servers }
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_run_inner(
        self: Arc<Self>,
        run_id: &str,
        thread_id: &str,
        input_messages: Vec<Message>,
        model_name: &str,
        plan_mode: bool,
        thinking: bool,
        recursion_limit: Option<u32>,
        token: CancellationToken,
    ) -> Result<()> {
        self.store.mark_run_running(run_id)?;
        self.publish_event(
            thread_id,
            run_id,
            "run.start",
            EventCategory::Trace,
            json!({"model": model_name, "assistant_id": self.config.agent.name}),
            json!({}),
        )?;

        let (mut workspace_dir, _uploads, _outputs) = self.paths.ensure_thread_dirs(thread_id)?;
        let thread_record = self.store.get_thread(thread_id)?;
        let thread_agent_id = thread_record
            .metadata
            .get("agent_id")
            .and_then(|v| v.as_str())
            .unwrap_or(crate::store::BUILTIN_AGENT_ID);
        let mcp_config = self.mcp_config_for_agent(thread_agent_id);
        let mut project_section: Option<String> = None;
        if let Some(pid) = thread_record.project_id.as_deref() {
            if let Ok(project) = self.store.get_project(pid) {
                let (project_ws, shared) = self.paths.ensure_project_dirs(pid)?;
                project_section = Some(render_project_section(&project, &shared));
                workspace_dir = project_ws;
            }
        }
        let workspace = Arc::new(
            Workspace::new(&workspace_dir)?.with_allow_symlinks(self.config.sandbox.allow_symlinks),
        );

        let model_cfg = self.config.model(Some(model_name)).ok_or_else(|| {
            MortenxError::Config(format!("model `{model_name}` is not configured"))
        })?;
        let provider = (self.provider_factory)(model_cfg)?;

        let mut agent = Agent::from_config(
            &self.config,
            provider,
            workspace,
            self.paths.project_root(),
            thread_id,
            run_id,
            Some(model_name),
            Some(plan_mode),
        );
        let mcp_tools = agent.register_mcp_servers(&mcp_config).await;
        if !mcp_tools.is_empty() {
            self.publish_event(
                thread_id,
                run_id,
                "custom.mcp",
                EventCategory::Middleware,
                json!({"name": "mcp_tools", "data": {"tools": mcp_tools}}),
                json!({}),
            )?;
        }

        // Load conversation history from the latest checkpoint.
        let mut history: Vec<Message> = match self.store.latest_checkpoint(thread_id)? {
            Some(cp) => cp
                .state
                .get("messages")
                .cloned()
                .map(|v| serde_json::from_value::<Vec<Message>>(v).unwrap_or_default())
                .unwrap_or_default(),
            None => Vec::new(),
        };
        history.extend(input_messages);

        let mut ctx = run_context(
            thread_id,
            run_id,
            Arc::new(RunEventSink {
                store: self.store.clone(),
                tx: self.tx.clone(),
                thread_id: thread_id.to_string(),
                run_id: run_id.to_string(),
            }),
            token.clone(),
        );
        // `ctx.model_name` is the upstream wire model id resolved by AgentSettings;
        // the local `models[].name` stays in the run record as `model_name`.
        ctx.model_name = agent.settings.model_name.clone();
        ctx.thinking = thinking;
        ctx.plan_mode = plan_mode;
        if let Some(limit) = recursion_limit {
            ctx.max_turns = limit.clamp(1, 1000);
        }
        if let Some(section) = project_section {
            ctx.dynamic_sections.push(section);
        }
        let last_user = history
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(|m| m.text())
            .unwrap_or_default();
        agent.enrich_context(&mut ctx, &last_user);

        let outcome = agent.run(history, ctx).await;

        // Persist checkpoint with the resulting conversation and metadata.
        let state = json!({
            "messages": outcome.messages,
            "title": outcome.title,
            "usage": outcome.usage,
            "stop_reason": outcome.stop_reason,
            "turns": outcome.turns,
            "metadata": outcome.metadata,
        });
        let checkpoint = self.store.save_checkpoint(thread_id, state)?;
        if let Some(title) = &outcome.title {
            self.store.set_thread_title_if_empty(thread_id, title)?;
        }
        self.store.touch_thread(thread_id, None)?;

        // Emit terminal state values before finishing.
        let output = json!({
            "messages": outcome.messages,
            "checkpoint_id": checkpoint.checkpoint_id,
            "usage": outcome.usage,
            "title": outcome.title,
        });
        self.store.finish_run(
            run_id,
            outcome.status,
            Some(&output),
            outcome.error.as_deref(),
            outcome.stop_reason.as_deref(),
        )?;
        self.publish_event(
            thread_id,
            run_id,
            "run.end",
            EventCategory::Trace,
            json!({
                "status": outcome.status.as_str(),
                "error": outcome.error,
                "stop_reason": outcome.stop_reason,
                "title": outcome.title,
                "usage": outcome.usage,
            }),
            json!({}),
        )?;
        // Also update run metadata/usage in record? Keep output in output_json.
        Ok(())
    }

    /// Cancel an active run (or mark a non-terminal run cancelled).
    pub fn cancel_run(&self, run_id: &str) -> Result<RunRecord> {
        let run = self.store.get_run(run_id)?;
        if run.status.is_terminal() {
            return Ok(run);
        }
        if let Some(token) = self.active.get(run_id) {
            token.value().cancel();
        } else {
            self.store.finish_run(
                run_id,
                RunStatus::Cancelled,
                None,
                Some("run cancelled"),
                Some("cancelled"),
            )?;
        }
        self.store.get_run(run_id)
    }

    /// Wait for a run to reach a terminal status (optionally with timeout).
    pub async fn wait_run(&self, run_id: &str, timeout: Option<Duration>) -> Result<RunRecord> {
        let started = tokio::time::Instant::now();
        loop {
            let run = self.store.get_run(run_id)?;
            if run.status.is_terminal() {
                return Ok(run);
            }
            if let Some(t) = timeout {
                if started.elapsed() >= t {
                    return Ok(run);
                }
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    /// Stream run frames: replay persisted events after `after_seq`, then follow live.
    pub fn stream_run(
        self: &Arc<Self>,
        thread_id: String,
        run_id: String,
        after_seq: i64,
    ) -> impl futures::Stream<Item = Result<StreamFrame>> + Send + 'static {
        let manager = Arc::clone(self);
        async_stream::stream! {
            let mut rx = manager.tx.subscribe();
            if let Err(e) = manager.store.get_run_in_thread(&thread_id, &run_id) {
                yield Err(e);
                return;
            }
            let mut last_seq = after_seq;
            let mut saw_end = false;
            match manager.store.list_events(&thread_id, Some(&run_id), last_seq, 10_000) {
                Ok(events) => {
                    for ev in events {
                        last_seq = last_seq.max(ev.seq);
                        if let Some(frame) = run_event_to_frame(&ev) {
                            let is_end = frame.event == "end";
                            yield Ok(frame);
                            if is_end {
                                saw_end = true;
                                break;
                            }
                        }
                    }
                }
                Err(e) => {
                    yield Err(e);
                    return;
                }
            }
            if saw_end {
                return;
            }
            loop {
                // 1. Drain any already-queued live frames first (avoids dropping
                // buffered events when a run reaches terminal status quickly).
                loop {
                    match rx.try_recv() {
                        Ok(env) => {
                            if env.thread_id == thread_id && env.run_id == run_id && env.seq > last_seq {
                                last_seq = env.seq;
                                let is_end = env.frame.event == "end";
                                yield Ok(env.frame);
                                if is_end {
                                    return;
                                }
                            }
                        }
                        Err(broadcast::error::TryRecvError::Lagged(_)) => {
                            if let Ok(events) = manager.store.list_events(&thread_id, Some(&run_id), last_seq, 10_000) {
                                for ev in events {
                                    last_seq = last_seq.max(ev.seq);
                                    if let Some(frame) = run_event_to_frame(&ev) {
                                        let is_end = frame.event == "end";
                                        yield Ok(frame);
                                        if is_end {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                // 2. Check terminal status; replay any remaining persisted events first.
                let status = match manager.store.get_run(&run_id) {
                    Ok(r) => r.status,
                    Err(e) => {
                        yield Err(e);
                        return;
                    }
                };
                if status.is_terminal() {
                    if let Ok(events) = manager.store.list_events(&thread_id, Some(&run_id), last_seq, 10_000) {
                        for ev in events {
                            last_seq = last_seq.max(ev.seq);
                            if let Some(frame) = run_event_to_frame(&ev) {
                                let is_end = frame.event == "end";
                                yield Ok(frame);
                                if is_end {
                                    return;
                                }
                            }
                        }
                    }
                    yield Ok(StreamFrame::new("end", json!({"status": status.as_str()})));
                    return;
                }
                match tokio::time::timeout(Duration::from_secs(30), rx.recv()).await {
                    Ok(Ok(env)) => {
                        if env.thread_id == thread_id && env.run_id == run_id && env.seq > last_seq {
                            last_seq = env.seq;
                            let is_end = env.frame.event == "end";
                            yield Ok(env.frame);
                            if is_end {
                                return;
                            }
                        }
                    }
                    Ok(Err(broadcast::error::RecvError::Lagged(_))) => {
                        if let Ok(events) = manager.store.list_events(&thread_id, Some(&run_id), last_seq, 10_000) {
                            for ev in events {
                                last_seq = last_seq.max(ev.seq);
                                if let Some(frame) = run_event_to_frame(&ev) {
                                    let is_end = frame.event == "end";
                                    yield Ok(frame);
                                    if is_end {
                                        return;
                                    }
                                }
                            }
                        }
                    }
                    Ok(Err(broadcast::error::RecvError::Closed)) => return,
                    Err(_) => {
                        // Periodic re-check of run status; no keepalive frame.
                        continue;
                    }
                }
            }
        }
    }
}

/// Render the project context section injected into a project thread's system prompt.
fn render_project_section(project: &Project, shared_dir: &Path) -> String {
    let mut section = format!("## Project: {}\n", project.name);
    if !project.description.trim().is_empty() {
        section.push_str(project.description.trim());
        section.push('\n');
    }
    if !project.instructions.trim().is_empty() {
        section.push_str("\n### Project Instructions\n");
        section.push_str(project.instructions.trim());
        section.push('\n');
    }
    section.push_str("\n### Shared Data Area\n");
    section.push_str(
        "This conversation belongs to a project. The directory `shared/` in your workspace is a \
         shared data area visible to every conversation in this project. Files uploaded to the \
         project and files written to `shared/` by other conversations are available there.\n",
    );
    let mut files: Vec<String> = std::fs::read_dir(shared_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    if files.is_empty() {
        section.push_str("(no shared files yet)\n");
    } else {
        for name in files.into_iter().take(50) {
            section.push_str(&format!("- shared/{name}\n"));
        }
    }
    section
}

// Re-export helper for tests/gateway to build default run metadata types.
pub fn usage_zero() -> Usage {
    Usage::default()
}

pub fn tool_result_json(r: &ToolResult) -> Value {
    json!({
        "tool_call_id": r.tool_call_id,
        "name": r.name,
        "content": r.content,
        "is_error": r.is_error,
    })
}

/// Build a run context for direct harness use (re-exported convenience).
pub fn direct_run_context(thread_id: &str, run_id: &str, sink: Arc<dyn EventSink>) -> RunContext {
    let mut ctx = RunContext::new(thread_id, run_id);
    ctx.sink = sink;
    ctx
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use mortenx_core::config::{AppConfig, ModelConfig};
    use mortenx_core::ToolCall;
    use mortenx_llm::{MockProvider, ModelResponse};

    fn test_config() -> AppConfig {
        let yaml = r#"
models:
  - name: mock
    provider: mock
    model: mock-1
default_model: mock
summarization:
  enabled: true
  max_context_tokens: 64000
sandbox:
  root: ".mortenx/workspace"
storage:
  path: ".mortenx/mortenx.db"
"#;
        mortenx_core::config::parse_config_str(yaml).unwrap()
    }

    fn manager_with_provider(
        dir: &std::path::Path,
        provider: Arc<dyn ModelProvider>,
    ) -> Arc<RunManager> {
        let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(provider.clone()));
        Arc::new(
            RunManager::new(test_config(), dir)
                .unwrap()
                .with_provider_factory(factory),
        )
    }

    fn req(text: &str) -> RunCreateRequest {
        RunCreateRequest {
            input: json!({"messages": [{"role": "user", "content": text}]}),
            ..Default::default()
        }
    }

    #[test]
    fn extract_messages_accepts_string_and_objects() {
        let msgs = extract_messages(&json!("hello")).unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].text(), "hello");
        let msgs = extract_messages(
            &json!({"messages":[{"role":"user","content":"a"},{"role":"assistant","content":"b"}]}),
        )
        .unwrap();
        assert_eq!(msgs.len(), 2);
        assert!(extract_messages(&json!({"messages":[]})).is_err());
        assert!(extract_messages(&json!({})).is_err());
        assert!(extract_messages(&json!({"messages":[{"role":"bogus","content":"x"}]})).is_err());
        let stamped =
            extract_messages(&json!({"messages":[{"role":"user","content":"a"}]})).unwrap();
        assert!(stamped[0]
            .created_at
            .as_deref()
            .is_some_and(|t| !t.is_empty()));
    }

    #[test]
    fn per_agent_mcp_config_is_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let manager = RunManager::new(test_config(), dir.path()).unwrap();
        let store = manager.store();
        let a = store
            .create_agent("Mcp Alpha", "", "managed", json!({}))
            .unwrap();
        let b = store
            .create_agent("Mcp Beta", "", "managed", json!({}))
            .unwrap();
        let mut env = HashMap::new();
        env.insert("TOKEN".to_string(), "secret".to_string());
        store
            .save_agent_mcp_server(
                &a.id,
                "filesystem",
                "npx",
                &["server-fs".into()],
                &env,
                true,
            )
            .unwrap();
        let cfg_a = manager.mcp_config_for_agent(&a.id);
        assert_eq!(cfg_a.servers.len(), 1);
        assert_eq!(cfg_a.servers[0].name, "filesystem");
        assert_eq!(cfg_a.servers[0].command, "npx");
        assert_eq!(cfg_a.servers[0].args, vec!["server-fs".to_string()]);
        assert_eq!(
            cfg_a.servers[0].env.get("TOKEN").map(String::as_str),
            Some("secret")
        );
        assert!(manager.mcp_config_for_agent(&b.id).servers.is_empty());
    }

    #[tokio::test]
    async fn config_name_is_local_and_model_field_is_sent_upstream() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = mortenx_core::config::parse_config_str(
            r#"
models:
  - name: "local-alias"
    provider: "mock"
    model: "upstream-model-42"
default_model: "local-alias"
"#,
        )
        .unwrap();
        let provider = Arc::new(MockProvider::new("upstream-model-42"));
        provider.push_text("ok");
        let seen_cfg = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let seen_cfg2 = seen_cfg.clone();
        let p2 = provider.clone();
        let factory: ProviderFactory = Arc::new(move |model_cfg: &ModelConfig| {
            seen_cfg2
                .lock()
                .push(format!("{}|{}", model_cfg.name, model_cfg.model));
            Ok(p2.clone())
        });
        let manager = Arc::new(
            RunManager::new(cfg, dir.path())
                .unwrap()
                .with_provider_factory(factory),
        );
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let run = manager.create_run(&thread.id, req("hello"), None).unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success);
        // Run record keeps the local configured name for display/selection.
        assert_eq!(done.model_name.as_deref(), Some("local-alias"));
        // Provider factory received the full config entry.
        assert_eq!(
            seen_cfg.lock().as_slice(),
            ["local-alias|upstream-model-42"]
        );
        // The model request carries the upstream `model` field, never the local name.
        let reqs = provider.recorded_requests();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].model, "upstream-model-42");
    }

    #[tokio::test]
    async fn run_end_to_end_with_events_checkpoint_and_stream() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("Hello from mock");
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let run = manager
            .create_run(&thread.id, req("hi there"), None)
            .unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
        assert!(done.finished_at.is_some());
        assert!(done.error.is_none());

        let cp = manager
            .store()
            .latest_checkpoint(&thread.id)
            .unwrap()
            .unwrap();
        let msgs: Vec<Message> = serde_json::from_value(cp.state["messages"].clone()).unwrap();
        assert_eq!(msgs.last().unwrap().text(), "Hello from mock");
        assert_eq!(msgs[0].role, Role::System);

        // Thread title derived from first user message.
        let thread_now = manager.store().get_thread(&thread.id).unwrap();
        assert_eq!(thread_now.title.as_deref(), Some("hi there"));

        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 1000)
            .unwrap();
        let types: Vec<&str> = events.iter().map(|e| e.event_type.as_str()).collect();
        assert!(types.contains(&"run.start"));
        assert!(types.contains(&"message.delta"));
        assert!(types.contains(&"message.assistant"));
        assert!(types.contains(&"state.values"));
        assert!(types.contains(&"custom.title"));
        assert_eq!(types.last().copied(), Some("run.end"));
        // seq is strictly increasing
        for w in events.windows(2) {
            assert!(w[0].seq < w[1].seq);
        }

        // SSE stream replay ends with an end frame.
        let frames: Vec<StreamFrame> = manager
            .stream_run(thread.id.clone(), run.id.clone(), 0)
            .filter_map(|r| async move { r.ok() })
            .collect()
            .await;
        assert_eq!(frames.first().unwrap().event, "metadata");
        assert!(frames.iter().any(|f| f.event == "messages-tuple"));
        // Token-level deltas are streamed as `messages-tuple` chunks flagged in metadata.
        assert!(frames.iter().any(|f| {
            f.event == "messages-tuple"
                && f.data
                    .get(1)
                    .and_then(|m| m.get("delta"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
        }));
        assert!(frames.iter().any(|f| f.event == "values"));
        assert_eq!(frames.last().unwrap().event, "end");
        // After last seq, returns end frame from terminal status.
        let last_seq = events.last().unwrap().seq;
        let tail: Vec<StreamFrame> = manager
            .stream_run(thread.id.clone(), run.id.clone(), last_seq)
            .filter_map(|r| async move { r.ok() })
            .collect()
            .await;
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].event, "end");
    }

    #[tokio::test]
    async fn run_executes_tools_in_thread_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_tool_calls(vec![ToolCall::new(
            "c1",
            "write_file",
            json!({"path":"out.txt","content":"tool output"}),
        )]);
        provider.push_text("wrote it");
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let run = manager
            .create_run(&thread.id, req("write a file"), None)
            .unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
        let ws = manager.paths().thread_workspace(&thread.id).unwrap();
        assert_eq!(
            std::fs::read_to_string(ws.join("out.txt")).unwrap(),
            "tool output"
        );
        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 1000)
            .unwrap();
        assert!(events.iter().any(|e| e.event_type == "tool.start"));
        assert!(events.iter().any(|e| e.event_type == "tool.result"));
        let frames: Vec<StreamFrame> = manager
            .stream_run(thread.id.clone(), run.id.clone(), 0)
            .filter_map(|r| async move { r.ok() })
            .collect()
            .await;
        assert!(frames.iter().any(|f| {
            f.event == "custom" && f.data.get("name").and_then(|v| v.as_str()) == Some("tool_start")
        }));
        assert!(frames.iter().any(|f| {
            f.event == "custom"
                && f.data.get("name").and_then(|v| v.as_str()) == Some("tool_result")
        }));
    }

    #[tokio::test]
    async fn run_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1").with_delay_ms(2000));
        provider.push_text("too late");
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let run = manager.create_run(&thread.id, req("slow"), None).unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        manager.cancel_run(&run.id).unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Cancelled);
        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 1000)
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.event_type == "run.end" && e.content["status"] == "cancelled"));
    }

    #[tokio::test]
    async fn idempotency_key_reuses_run_and_rejects_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let r1 = manager
            .create_run(&thread.id, req("first"), Some("key-1"))
            .unwrap();
        let _ = manager
            .wait_run(&r1.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        let r2 = manager
            .create_run(&thread.id, req("first"), Some("key-1"))
            .unwrap();
        assert_eq!(r1.id, r2.id);
        let conflict = manager.create_run(&thread.id, req("other"), Some("key-1"));
        assert!(matches!(conflict, Err(MortenxError::Conflict(_))));
    }

    #[tokio::test]
    async fn multitask_strategy_rejects_or_interrupts() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1").with_delay_ms(500));
        provider.push_text("one");
        provider.push_text("two");
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let r1 = manager.create_run(&thread.id, req("first"), None).unwrap();
        let rejected = manager.create_run(&thread.id, req("second"), None);
        assert!(matches!(rejected, Err(MortenxError::Conflict(_))));
        let mut req2 = req("second");
        req2.multitask_strategy = Some("interrupt".into());
        let r2 = manager.create_run(&thread.id, req2, None).unwrap();
        let d1 = manager
            .wait_run(&r1.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(d1.status, RunStatus::Cancelled);
        let d2 = manager
            .wait_run(&r2.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(d2.status, RunStatus::Success, "{:?}", d2.error);
    }

    #[tokio::test]
    async fn invalid_request_options_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let mut r = req("hi");
        r.stream_mode = Some(vec!["tools".into()]);
        assert!(matches!(
            manager.create_run(&thread.id, r, None),
            Err(MortenxError::InvalidInput(_))
        ));
        let mut r = req("hi");
        r.on_disconnect = Some("bogus".into());
        assert!(matches!(
            manager.create_run(&thread.id, r, None),
            Err(MortenxError::InvalidInput(_))
        ));
        let mut r = req("hi");
        r.multitask_strategy = Some("enqueue".into());
        assert!(matches!(
            manager.create_run(&thread.id, r, None),
            Err(MortenxError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn project_threads_share_workspace_data_and_prompt_context() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("first done");
        provider.push_tool_calls(vec![ToolCall::new(
            "c1",
            "read_file",
            json!({"path": "shared/readme.md"}),
        )]);
        provider.push_text("second done");
        let manager = manager_with_provider(dir.path(), provider.clone());
        let project = manager
            .store()
            .create_project("Demo", "project desc", "follow rules")
            .unwrap();
        let (_ws, shared) = manager.paths().ensure_project_dirs(&project.id).unwrap();
        std::fs::write(shared.join("readme.md"), "public shared data").unwrap();

        let thread_a = manager
            .create_thread(NewThread {
                project_id: Some(project.id.clone()),
                ..Default::default()
            })
            .unwrap();
        let thread_b = manager
            .create_thread(NewThread {
                project_id: Some(project.id.clone()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            manager.thread_workspace_dir(&thread_a.id).unwrap(),
            manager.thread_workspace_dir(&thread_b.id).unwrap()
        );
        assert_eq!(
            manager.thread_workspace_dir(&thread_a.id).unwrap(),
            manager.paths().project_workspace(&project.id).unwrap()
        );

        // Thread A: the system prompt exposes project info and shared files.
        let run_a = manager
            .create_run(&thread_a.id, req("hello"), None)
            .unwrap();
        let done_a = manager
            .wait_run(&run_a.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done_a.status, RunStatus::Success, "{:?}", done_a.error);
        let requests = provider.recorded_requests();
        let system_prompt = requests[0]
            .messages
            .iter()
            .find(|m| m.role == Role::System)
            .map(|m| m.text())
            .unwrap_or_default();
        assert!(
            system_prompt.contains("## Project: Demo"),
            "{system_prompt}"
        );
        assert!(system_prompt.contains("follow rules"), "{system_prompt}");
        assert!(
            system_prompt.contains("Shared Data Area"),
            "{system_prompt}"
        );
        assert!(
            system_prompt.contains("shared/readme.md"),
            "{system_prompt}"
        );

        // Thread B: file tools can read the shared data area.
        let run_b = manager
            .create_run(&thread_b.id, req("read it"), None)
            .unwrap();
        let done_b = manager
            .wait_run(&run_b.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done_b.status, RunStatus::Success, "{:?}", done_b.error);
        let out = done_b.output.unwrap();
        let messages: Vec<Message> = serde_json::from_value(out["messages"].clone()).unwrap();
        assert!(messages
            .iter()
            .any(|m| m.role == Role::Tool && m.text().contains("public shared data")));
    }

    #[tokio::test]
    async fn model_error_marks_run_error_and_emits_error_event() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push(ModelResponse::text("unused"));
        // Provider factory fails.
        let factory: ProviderFactory =
            Arc::new(|_cfg: &ModelConfig| Err(MortenxError::Config("no provider".into())));
        let manager = Arc::new(
            RunManager::new(test_config(), dir.path())
                .unwrap()
                .with_provider_factory(factory),
        );
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let run = manager.create_run(&thread.id, req("hi"), None).unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Error);
        assert!(done.error.unwrap().contains("no provider"));
        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 100)
            .unwrap();
        let types: Vec<&str> = events.iter().map(|e| e.event_type.as_str()).collect();
        assert!(types.contains(&"run.error"));
        assert_eq!(types.last().copied(), Some("run.end"));
    }
}
