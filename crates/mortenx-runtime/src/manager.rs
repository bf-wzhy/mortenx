use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dashmap::DashMap;
use mortenx_core::config::{McpAppConfig, McpServerConfig, ModelConfig};
use mortenx_core::event::EventCategory;
use mortenx_core::{
    AppConfig, Message, MortenxError, Result, Role, RunEvent, RunStatus, StreamFrame, ToolCall,
};
use mortenx_core::{ToolResult, Usage};
use mortenx_harness::events::{AgentEvent, EventSink};
use mortenx_harness::tools::ApprovalCallback;
use mortenx_harness::{run_context, Agent, RunContext, Workspace};
use mortenx_llm::{create_provider, ModelProvider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;

use crate::approval::{PendingApproval, RunControl};
use crate::paths::RuntimePaths;
use crate::store::{AgentRecord, NewThread, Project, RunRecord, SqliteStore, ThreadRecord};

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
    active: DashMap<String, Arc<RunControl>>,
    pending_approvals: DashMap<String, PendingApproval>,
    approval_waiters: DashMap<String, oneshot::Sender<bool>>,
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
            pending_approvals: DashMap::new(),
            approval_waiters: DashMap::new(),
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
        let agent_id = config
            .configurable
            .get("agent_id")
            .and_then(|v| v.as_str())
            .map(String::from);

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

        let control = Arc::new(RunControl::new(CancellationToken::new()));
        self.active.insert(run.id.clone(), control.clone());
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
                    agent_id,
                    control,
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
        agent_id: Option<String>,
        control: Arc<RunControl>,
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
                agent_id.as_deref(),
                &control,
            )
            .await;
        self.active.remove(&run_id);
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
        agent_id: Option<&str>,
        control: &Arc<RunControl>,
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
        let agent_record = agent_id.and_then(|id| self.store.get_agent(id).ok());
        if let Some(record) = &agent_record {
            if is_acp_proxy_agent(record) {
                return self
                    .execute_acp_run(
                        run_id,
                        thread_id,
                        &input_messages,
                        record,
                        &workspace_dir,
                        control,
                    )
                    .await;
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
        if let Some(record) = &agent_record {
            if let Some(names) = record.config.get("skills").and_then(|v| v.as_array()) {
                agent.selected_skills = Some(
                    names
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect(),
                );
            }
            if let Some(prompt) = record
                .config
                .get("system_prompt")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                agent.settings.system_prompt = prompt.to_string();
            }
            if let Some(turns) = record.config.get("max_turns").and_then(|v| v.as_u64()) {
                agent.settings.max_turns = turns.clamp(1, 200) as u32;
            }
        }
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
            control.token().clone(),
        );
        ctx.gate = Some(control.clone() as Arc<dyn mortenx_harness::RunGate>);
        ctx.approver = Some(Arc::new(RunApprovalCallback {
            manager: self.clone(),
            thread_id: thread_id.to_string(),
            run_id: run_id.to_string(),
            control: control.clone(),
        }));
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
        if let Some(record) = &agent_record {
            if let Some(ids) = record
                .config
                .get("knowledge_bases")
                .and_then(|v| v.as_array())
            {
                let selected: Vec<String> = ids
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect();
                let store = mortenx_harness::KnowledgeBaseStore::from_project_root(
                    self.paths.project_root(),
                );
                let section = store.context_section(&selected, 4000, 24_000);
                if !section.is_empty() {
                    ctx.dynamic_sections.push(section);
                }
            }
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

    #[allow(clippy::too_many_arguments)]
    async fn execute_acp_run(
        self: Arc<Self>,
        run_id: &str,
        thread_id: &str,
        input_messages: &[Message],
        record: &AgentRecord,
        workspace_dir: &Path,
        control: &Arc<RunControl>,
    ) -> Result<()> {
        let cfg = &record.config;
        let command = cfg
            .get("command")
            .and_then(|v| v.as_str())
            .or_else(|| cfg.get("acp_command").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        if command.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "ACP proxy agent requires config.command".into(),
            ));
        }
        let args: Vec<String> = cfg
            .get("args")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let env: HashMap<String, String> = cfg
            .get("env")
            .and_then(|v| v.as_object())
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let spec = mortenx_harness::acp::AcpAgentSpec {
            name: record.name.clone(),
            command: command.clone(),
            args,
            env,
        };
        let prompt = input_messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(|m| m.text())
            .unwrap_or_default();
        if prompt.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "ACP prompt must not be empty".into(),
            ));
        }
        let _ = self.publish_event(
            thread_id,
            run_id,
            "custom.acp_start",
            EventCategory::Trace,
            json!({
                "name": "acp_start",
                "data": {"agent_id": record.id, "agent": record.name, "command": command}
            }),
            json!({}),
        );
        let agent_name = record.name.clone();
        let agent_id = record.id.clone();
        let result = async {
            let client =
                mortenx_harness::acp::AcpClient::connect(&spec, Some(workspace_dir)).await?;
            let session_id = client.new_session(workspace_dir).await?;
            let manager = self.clone();
            let tid = thread_id.to_string();
            let rid = run_id.to_string();
            let agent_name_for_delta = agent_name.clone();
            let prompt_result = tokio::select! {
                _ = control.token().cancelled() => {
                    let _ = client.cancel(&session_id).await;
                    return Err(MortenxError::Cancelled("run cancelled".into()));
                }
                res = client.prompt_with_updates(&session_id, &prompt, move |update| {
                    if update.get("sessionUpdate").and_then(|v| v.as_str()) == Some("agent_message_chunk") {
                        if let Some(delta) = update
                            .get("content")
                            .and_then(|c| c.get("text"))
                            .and_then(|v| v.as_str())
                        {
                            let _ = manager.publish_event(
                                &tid,
                                &rid,
                                "message.delta",
                                EventCategory::Message,
                                json!({"delta": delta, "metadata": {"acp": true, "agent": agent_name_for_delta}}),
                                json!({}),
                            );
                        }
                    }
                }) => res,
            }?;
            Ok::<(String, mortenx_harness::AcpPromptResult), MortenxError>((session_id, prompt_result))
        }
        .await;

        match result {
            Ok((session_id, prompt_result)) => {
                let mut history: Vec<Message> = match self.store.latest_checkpoint(thread_id)? {
                    Some(cp) => cp
                        .state
                        .get("messages")
                        .cloned()
                        .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
                        .unwrap_or_default(),
                    None => Vec::new(),
                };
                history.extend(input_messages.iter().cloned());
                let assistant = Message::assistant(prompt_result.text.clone());
                history.push(assistant.clone());
                let usage: Usage = prompt_result
                    .usage
                    .clone()
                    .and_then(|u| serde_json::from_value(u).ok())
                    .unwrap_or_default();
                let _ = self.publish_event(
                    thread_id,
                    run_id,
                    "message.assistant",
                    EventCategory::Message,
                    json!({"message": assistant, "metadata": {"acp": true, "agent": agent_name, "agent_id": agent_id}}),
                    json!({}),
                );
                let visible: Vec<Message> = history.iter().filter(|m| !m.hidden).cloned().collect();
                let _ = self.publish_event(
                    thread_id,
                    run_id,
                    "state.values",
                    EventCategory::Outputs,
                    json!({"values": {"messages": visible}}),
                    json!({}),
                );
                let state = json!({
                    "messages": history,
                    "usage": usage,
                    "metadata": {
                        "acp": true,
                        "agent_id": agent_id,
                        "agent": agent_name,
                        "session_id": session_id,
                        "stop_reason": prompt_result.stop_reason,
                    }
                });
                let checkpoint = self.store.save_checkpoint(thread_id, state)?;
                self.store.touch_thread(thread_id, None)?;
                let output = json!({
                    "messages": history,
                    "checkpoint_id": checkpoint.checkpoint_id,
                    "usage": usage,
                    "agent_id": agent_id,
                });
                self.store.finish_run(
                    run_id,
                    RunStatus::Success,
                    Some(&output),
                    None,
                    prompt_result.stop_reason.as_deref(),
                )?;
                self.publish_event(
                    thread_id,
                    run_id,
                    "run.end",
                    EventCategory::Trace,
                    json!({
                        "status": "success",
                        "title": Value::Null,
                        "usage": usage,
                        "stop_reason": prompt_result.stop_reason,
                    }),
                    json!({}),
                )?;
                Ok(())
            }
            Err(err) => {
                let status = if matches!(err, MortenxError::Cancelled(_)) {
                    RunStatus::Cancelled
                } else {
                    RunStatus::Error
                };
                self.store.finish_run(
                    run_id,
                    status,
                    None,
                    Some(&err.to_string()),
                    Some(status.as_str()),
                )?;
                let _ = self.publish_event(
                    thread_id,
                    run_id,
                    "run.error",
                    EventCategory::Error,
                    json!({"name": "AcpError", "message": err.to_string()}),
                    json!({}),
                );
                let _ = self.publish_event(
                    thread_id,
                    run_id,
                    "run.end",
                    EventCategory::Trace,
                    json!({"status": status.as_str(), "error": err.to_string()}),
                    json!({}),
                );
                Ok(())
            }
        }
    }

    /// Pause an active run at the next model/tool checkpoint.
    pub fn pause_run(&self, run_id: &str) -> Result<RunRecord> {
        let run = self.store.get_run(run_id)?;
        if run.status.is_terminal() {
            return Err(MortenxError::Conflict("run already finished".into()));
        }
        let control = self
            .active
            .get(run_id)
            .map(|v| v.value().clone())
            .ok_or_else(|| MortenxError::Conflict("run is not active".into()))?;
        control.pause();
        let _ = self.publish_event(
            &run.thread_id,
            run_id,
            "custom.run_paused",
            EventCategory::Trace,
            json!({
                "name": "run_paused",
                "data": {"run_id": run_id, "thread_id": run.thread_id, "status": "paused"}
            }),
            json!({}),
        );
        Ok(run)
    }

    /// Resume a paused run.
    pub fn resume_run(&self, run_id: &str) -> Result<RunRecord> {
        let run = self.store.get_run(run_id)?;
        let control = self
            .active
            .get(run_id)
            .map(|v| v.value().clone())
            .ok_or_else(|| MortenxError::Conflict("run is not active".into()))?;
        control.resume();
        let _ = self.publish_event(
            &run.thread_id,
            run_id,
            "custom.run_resumed",
            EventCategory::Trace,
            json!({
                "name": "run_resumed",
                "data": {"run_id": run_id, "thread_id": run.thread_id, "status": "running"}
            }),
            json!({}),
        );
        Ok(run)
    }

    pub fn list_pending_approvals(&self, run_id: Option<&str>) -> Vec<PendingApproval> {
        let mut out: Vec<PendingApproval> = self
            .pending_approvals
            .iter()
            .filter(|e| run_id.is_none_or(|id| e.value().run_id == id))
            .map(|e| e.value().clone())
            .collect();
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        out
    }

    /// Resolve one pending tool approval.
    pub fn resolve_approval(&self, approval_id: &str, approved: bool) -> Result<PendingApproval> {
        let pending = self
            .pending_approvals
            .get(approval_id)
            .map(|v| v.value().clone())
            .ok_or_else(|| MortenxError::NotFound(format!("approval `{approval_id}`")))?;
        let sender = self
            .approval_waiters
            .remove(approval_id)
            .map(|(_, v)| v)
            .ok_or_else(|| {
                MortenxError::Conflict(format!("approval `{approval_id}` already resolved"))
            })?;
        sender.send(approved).map_err(|_| {
            MortenxError::Conflict(format!("approval `{approval_id}` is no longer waiting"))
        })?;
        Ok(pending)
    }

    /// Approve all pending approvals for a run and auto-approve later requests.
    pub fn approve_all_approvals(&self, run_id: &str) -> Result<Vec<String>> {
        let control = self
            .active
            .get(run_id)
            .map(|v| v.value().clone())
            .ok_or_else(|| MortenxError::Conflict("run is not active".into()))?;
        control.set_auto_approve(true);
        let ids: Vec<String> = self
            .pending_approvals
            .iter()
            .filter(|e| e.value().run_id == run_id)
            .map(|e| e.key().clone())
            .collect();
        for id in &ids {
            if let Some((_, sender)) = self.approval_waiters.remove(id) {
                let _ = sender.send(true);
            }
        }
        Ok(ids)
    }

    /// Cancel an active run (or mark a non-terminal run cancelled).
    pub fn cancel_run(&self, run_id: &str) -> Result<RunRecord> {
        let run = self.store.get_run(run_id)?;
        if run.status.is_terminal() {
            return Ok(run);
        }
        if let Some(control) = self.active.get(run_id) {
            control.value().cancel();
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

fn is_acp_proxy_agent(record: &AgentRecord) -> bool {
    if record.kind != "proxy" {
        return false;
    }
    let protocol = record
        .config
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if protocol.eq_ignore_ascii_case("acp") {
        return true;
    }
    protocol.is_empty()
        && record
            .config
            .get("command")
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
}

struct RunApprovalCallback {
    manager: Arc<RunManager>,
    thread_id: String,
    run_id: String,
    control: Arc<RunControl>,
}

#[async_trait::async_trait]
impl ApprovalCallback for RunApprovalCallback {
    async fn approve(&self, call: &ToolCall) -> Result<()> {
        if self.control.auto_approve() {
            return Ok(());
        }
        let approval_id = format!("apr_{}_{}", self.run_id, call.id);
        let pending = PendingApproval {
            approval_id: approval_id.clone(),
            run_id: self.run_id.clone(),
            thread_id: self.thread_id.clone(),
            tool_call_id: call.id.clone(),
            tool: call.name.clone(),
            arguments: call.arguments.clone(),
            created_at: mortenx_core::now_rfc3339(),
        };
        let (tx, rx) = oneshot::channel();
        self.manager
            .pending_approvals
            .insert(approval_id.clone(), pending.clone());
        self.manager
            .approval_waiters
            .insert(approval_id.clone(), tx);
        let _ = self.manager.publish_event(
            &self.thread_id,
            &self.run_id,
            "custom.approval_request",
            EventCategory::Middleware,
            json!({
                "name": "approval_request",
                "data": serde_json::to_value(&pending).unwrap_or_else(|_| json!({}))
            }),
            json!({}),
        );
        let decision = tokio::select! {
            _ = self.control.token().cancelled() => Err(MortenxError::Cancelled(
                "run cancelled while awaiting approval".into(),
            )),
            res = rx => match res {
                Ok(true) => Ok(()),
                Ok(false) => Err(MortenxError::Forbidden("approval denied by user".into())),
                Err(_) => Err(MortenxError::Forbidden("approval request cancelled".into())),
            },
        };
        self.manager.approval_waiters.remove(&approval_id);
        self.manager.pending_approvals.remove(&approval_id);
        let _ = self.manager.publish_event(
            &self.thread_id,
            &self.run_id,
            "custom.approval_resolved",
            EventCategory::Middleware,
            json!({
                "name": "approval_resolved",
                "data": {
                    "approval_id": approval_id,
                    "run_id": self.run_id,
                    "thread_id": self.thread_id,
                    "tool_call_id": call.id,
                    "tool": call.name,
                    "approved": decision.is_ok(),
                    "error": decision.as_ref().err().map(|e| e.to_string()),
                }
            }),
            json!({}),
        );
        decision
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

    fn find_python_for_test() -> std::path::PathBuf {
        let names: &[&str] = if cfg!(windows) {
            &["python3.exe", "python.exe"]
        } else {
            &["python3", "python"]
        };
        let mut candidates = Vec::new();
        for name in names {
            candidates.push(std::path::PathBuf::from(name));
            if let Some(paths) = std::env::var_os("PATH") {
                for dir in std::env::split_paths(&paths) {
                    let exe = dir.join(name);
                    if exe.is_file() {
                        candidates.push(exe);
                    }
                }
            }
        }
        for c in candidates {
            if let Ok(out) = std::process::Command::new(&c).arg("--version").output() {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                if out.status.success() && text.to_ascii_lowercase().contains("python") {
                    return c;
                }
            }
        }
        panic!("python required for ACP runtime test");
    }

    #[tokio::test]
    async fn manual_tool_approval_and_approve_all_flow() {
        use mortenx_core::config::ApprovalMode;
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = test_config();
        cfg.tools.approval_mode = ApprovalMode::Always;
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_tool_calls(vec![ToolCall::new(
            "c1",
            "write_file",
            json!({"path": "approved.txt", "content": "ok"}),
        )]);
        provider.push_text("done");
        provider.push_tool_calls(vec![ToolCall::new(
            "c2",
            "write_file",
            json!({"path": "batch.txt", "content": "batch"}),
        )]);
        provider.push_text("done2");
        let p2 = provider.clone();
        let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(p2.clone()));
        let manager = Arc::new(
            RunManager::new(cfg, dir.path())
                .unwrap()
                .with_provider_factory(factory),
        );
        let thread = manager.create_thread(NewThread::default()).unwrap();

        // Manual approve one pending tool call.
        let run = manager.create_run(&thread.id, req("write"), None).unwrap();
        let mut pending = Vec::new();
        for _ in 0..200 {
            pending = manager.list_pending_approvals(Some(&run.id));
            if !pending.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].tool, "write_file");
        manager
            .resolve_approval(&pending[0].approval_id, true)
            .unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 1000)
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.event_type == "custom.approval_request"));
        assert!(events
            .iter()
            .any(|e| e.event_type == "custom.approval_resolved"));

        // Approve-all resolves pending calls and auto-approves subsequent ones.
        let run2 = manager
            .create_run(&thread.id, req("write batch"), None)
            .unwrap();
        let mut pending2 = Vec::new();
        for _ in 0..200 {
            pending2 = manager.list_pending_approvals(Some(&run2.id));
            if !pending2.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!pending2.is_empty());
        let approved = manager.approve_all_approvals(&run2.id).unwrap();
        assert_eq!(approved.len(), 1);
        let done2 = manager
            .wait_run(&run2.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done2.status, RunStatus::Success, "{:?}", done2.error);
        let ws = manager.paths().thread_workspace(&thread.id).unwrap();
        assert_eq!(
            std::fs::read_to_string(ws.join("approved.txt")).unwrap(),
            "ok"
        );
        assert_eq!(
            std::fs::read_to_string(ws.join("batch.txt")).unwrap(),
            "batch"
        );
    }

    #[tokio::test]
    async fn pause_and_resume_run_between_model_and_tools() {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(MockProvider::new("mock-1").with_delay_ms(120));
        provider.push_tool_calls(vec![ToolCall::new("c1", "list_dir", json!({"path": "."}))]);
        provider.push_text("done");
        let manager = manager_with_provider(dir.path(), provider);
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let run = manager.create_run(&thread.id, req("list"), None).unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        manager.pause_run(&run.id).unwrap();
        tokio::time::sleep(Duration::from_millis(180)).await;
        let mid = manager
            .wait_run(&run.id, Some(Duration::from_millis(20)))
            .await
            .unwrap();
        assert_eq!(mid.status, RunStatus::Running);
        manager.resume_run(&run.id).unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 1000)
            .unwrap();
        assert!(events.iter().any(|e| e.event_type == "custom.run_paused"));
        assert!(events.iter().any(|e| e.event_type == "custom.run_resumed"));
    }

    #[tokio::test]
    async fn acp_proxy_agent_run_invokes_local_cli() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("mock_acp.py");
        std::fs::write(
            &script,
            r#"import sys, json
def send(o):
    sys.stdout.write(json.dumps(o) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    m = json.loads(line)
    method = m.get("method"); mid = m.get("id")
    if method == "initialize":
        send({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1,"capabilities":{},"agentInfo":{"name":"mock-acp","version":"0.1"}}})
    elif method == "session/new":
        send({"jsonrpc":"2.0","id":mid,"result":{"sessionId":"s1"}})
    elif method == "session/prompt":
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"acp hello"}}}})
        send({"jsonrpc":"2.0","id":mid,"result":{"stopReason":"end_turn"}})
    elif mid is not None:
        send({"jsonrpc":"2.0","id":mid,"error":{"message":"unknown"}})
"#,
        )
        .unwrap();
        let python = find_python_for_test();
        let manager = manager_with_provider(dir.path(), Arc::new(MockProvider::new("mock-1")));
        let agent = manager
            .store()
            .create_agent(
                "Local ACP",
                "test acp",
                "proxy",
                json!({
                    "protocol": "acp",
                    "command": python.to_string_lossy(),
                    "args": [script.to_string_lossy()]
                }),
            )
            .unwrap();
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let mut configurable = HashMap::new();
        configurable.insert("agent_id".to_string(), json!(agent.id));
        let request = RunCreateRequest {
            input: json!({"messages": [{"role": "user", "content": "hello acp"}]}),
            config: Some(RunRequestConfig {
                configurable,
                ..Default::default()
            }),
            ..Default::default()
        };
        let run = manager.create_run(&thread.id, request, None).unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
        let cp = manager
            .store()
            .latest_checkpoint(&thread.id)
            .unwrap()
            .unwrap();
        let msgs: Vec<Message> = serde_json::from_value(cp.state["messages"].clone()).unwrap();
        assert_eq!(msgs.last().unwrap().text(), "acp hello");
        let events = manager
            .store()
            .list_events(&thread.id, Some(&run.id), 0, 1000)
            .unwrap();
        assert!(events.iter().any(|e| e.event_type == "custom.acp_start"));
        assert!(events.iter().any(|e| e.event_type == "message.delta"));
    }

    #[tokio::test]
    async fn shell_tool_policy_always_allowed_ask_and_deny_stops_run() {
        use mortenx_core::config::ApprovalMode;

        fn shell_cfg(mode: ApprovalMode) -> AppConfig {
            let mut cfg = test_config();
            cfg.tools.shell_enabled = true;
            cfg.tools.approval_mode = mode;
            cfg
        }

        // Always allow: shell runs with no approval request.
        {
            let dir = tempfile::tempdir().unwrap();
            let provider = Arc::new(MockProvider::new("mock-1"));
            provider.push_tool_calls(vec![ToolCall::new(
                "s1",
                "bash",
                json!({"command": "echo allowed"}),
            )]);
            provider.push_text("done");
            let p2 = provider.clone();
            let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(p2.clone()));
            let manager = Arc::new(
                RunManager::new(shell_cfg(ApprovalMode::Auto), dir.path())
                    .unwrap()
                    .with_provider_factory(factory),
            );
            let thread = manager.create_thread(NewThread::default()).unwrap();
            let run = manager
                .create_run(&thread.id, req("run shell"), None)
                .unwrap();
            let done = manager
                .wait_run(&run.id, Some(Duration::from_secs(5)))
                .await
                .unwrap();
            assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
            assert_eq!(provider.recorded_requests().len(), 2);
            let events = manager
                .store()
                .list_events(&thread.id, Some(&run.id), 0, 1000)
                .unwrap();
            assert!(!events
                .iter()
                .any(|e| e.event_type == "custom.approval_request"));
        }

        // Always ask: pauses on approval and resumes after manual approval.
        {
            let dir = tempfile::tempdir().unwrap();
            let provider = Arc::new(MockProvider::new("mock-1"));
            provider.push_tool_calls(vec![ToolCall::new(
                "s2",
                "bash",
                json!({"command": "echo asked"}),
            )]);
            provider.push_text("done after approval");
            let p2 = provider.clone();
            let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(p2.clone()));
            let manager = Arc::new(
                RunManager::new(shell_cfg(ApprovalMode::Always), dir.path())
                    .unwrap()
                    .with_provider_factory(factory),
            );
            let thread = manager.create_thread(NewThread::default()).unwrap();
            let run = manager
                .create_run(&thread.id, req("run shell"), None)
                .unwrap();
            let mut pending = Vec::new();
            for _ in 0..300 {
                pending = manager.list_pending_approvals(Some(&run.id));
                if !pending.is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].tool, "bash");
            let mid = manager
                .wait_run(&run.id, Some(Duration::from_millis(30)))
                .await
                .unwrap();
            assert_eq!(mid.status, RunStatus::Running);
            manager
                .resolve_approval(&pending[0].approval_id, true)
                .unwrap();
            let done = manager
                .wait_run(&run.id, Some(Duration::from_secs(5)))
                .await
                .unwrap();
            assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
            assert_eq!(provider.recorded_requests().len(), 2);
        }

        // Always deny: hard-stop the conversation with policy reason; model is not called again.
        {
            let dir = tempfile::tempdir().unwrap();
            let provider = Arc::new(MockProvider::new("mock-1"));
            provider.push_tool_calls(vec![ToolCall::new(
                "s3",
                "bash",
                json!({"command": "echo denied"}),
            )]);
            provider.push_text("must not be called");
            let p2 = provider.clone();
            let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(p2.clone()));
            let manager = Arc::new(
                RunManager::new(shell_cfg(ApprovalMode::Never), dir.path())
                    .unwrap()
                    .with_provider_factory(factory),
            );
            let thread = manager.create_thread(NewThread::default()).unwrap();
            let run = manager
                .create_run(&thread.id, req("run shell"), None)
                .unwrap();
            let done = manager
                .wait_run(&run.id, Some(Duration::from_secs(5)))
                .await
                .unwrap();
            assert_eq!(done.status, RunStatus::Error);
            assert_eq!(done.stop_reason.as_deref(), Some("tool_call_policy_denied"));
            let err = done.error.unwrap_or_default();
            assert!(
                err.contains("denied by policy") || err.contains("policy"),
                "{err}"
            );
            assert_eq!(provider.recorded_requests().len(), 1);
            let events = manager
                .store()
                .list_events(&thread.id, Some(&run.id), 0, 1000)
                .unwrap();
            assert!(events
                .iter()
                .any(|e| e.event_type == "custom.tool_policy_denied"));
            assert!(!events.iter().any(|e| e.event_type == "tool.result"));
        }
    }

    #[tokio::test]
    async fn managed_agent_applies_selected_skills_and_knowledge_bases() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // Create two global skills; only the selected one should enter the prompt.
        let skills = mortenx_harness::SkillStore::from_config(
            &mortenx_core::config::SkillsConfig {
                enabled: true,
                dirs: vec!["skills".into()],
            },
            root,
        );
        for (name, body) in [
            ("selected-skill", "SELECTED SKILL BODY"),
            ("other-skill", "OTHER SKILL BODY"),
        ] {
            skills
                .create(&mortenx_harness::Skill {
                    name: name.into(),
                    description: format!("{name} desc"),
                    body: body.into(),
                    allowed_tools: vec![],
                    license: Some("MIT".into()),
                    compatibility: None,
                    metadata: json!({}),
                    path: None,
                })
                .unwrap();
        }
        let kb_store = mortenx_harness::KnowledgeBaseStore::from_project_root(root);
        let kb = kb_store.create("Product KB", "docs").unwrap();
        kb_store
            .add_file(&kb.id, "docs/guide.md", "KB SECRET CONTENT")
            .unwrap();
        let provider = Arc::new(MockProvider::new("mock-1"));
        provider.push_text("ok");
        let manager = manager_with_provider(root, provider.clone());
        let agent = manager
            .store()
            .create_agent(
                "Configured Agent",
                "agent with selection",
                "managed",
                json!({
                    "model": "mock",
                    "system_prompt": "custom system",
                    "max_turns": 5,
                    "skills": ["selected-skill"],
                    "knowledge_bases": [kb.id.clone()],
                }),
            )
            .unwrap();
        let thread = manager.create_thread(NewThread::default()).unwrap();
        let mut configurable = HashMap::new();
        configurable.insert("agent_id".to_string(), json!(agent.id));
        let request = RunCreateRequest {
            input: json!({"messages": [{"role": "user", "content": "/selected-skill hello"}]}),
            config: Some(RunRequestConfig {
                configurable,
                ..Default::default()
            }),
            ..Default::default()
        };
        let run = manager.create_run(&thread.id, request, None).unwrap();
        let done = manager
            .wait_run(&run.id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success, "{:?}", done.error);
        let requests = provider.recorded_requests();
        let system = requests[0].messages[0].text();
        assert!(system.contains("custom system"), "{system}");
        assert!(system.contains("selected-skill"), "{system}");
        assert!(system.contains("SELECTED SKILL BODY"), "{system}");
        assert!(!system.contains("OTHER SKILL BODY"), "{system}");
        assert!(system.contains("KB SECRET CONTENT"), "{system}");
        assert!(system.contains("Product KB"), "{system}");
    }
}
