use std::path::{Path, PathBuf};

use mortenx_core::config::ModelConfig;
use mortenx_core::{AppConfig, Message, Role, Usage};
use serde_json::Value;

/// Tool call attached to an assistant message (display summary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// UI-friendly message projection (system/hidden messages are omitted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub tool_calls: Vec<UiToolCall>,
    pub tool_name: Option<String>,
    pub tool_call_id: Option<String>,
    pub is_error: bool,
}

impl UiMessage {
    pub fn from_core(message: &Message) -> Option<Self> {
        if message.hidden || message.role == Role::System {
            return None;
        }
        let tool_calls = message
            .tool_calls
            .iter()
            .map(|c| UiToolCall {
                id: c.id.clone(),
                name: c.name.clone(),
                arguments: serde_json::to_string_pretty(&c.arguments)
                    .unwrap_or_else(|_| c.arguments.to_string()),
            })
            .collect();
        Some(Self {
            id: message
                .id
                .clone()
                .unwrap_or_else(|| mortenx_core::new_id("ui_msg")),
            role: message.role.as_str().to_string(),
            content: message.text(),
            tool_calls,
            tool_name: message.name.clone(),
            tool_call_id: message.tool_call_id.clone(),
            is_error: message
                .metadata
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        })
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            id: mortenx_core::new_id("ui_msg"),
            role: "user".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_name: None,
            tool_call_id: None,
            is_error: false,
        }
    }

    /// Placeholder assistant message that receives incremental stream deltas
    /// until the next full transcript snapshot replaces it.
    pub fn streaming_assistant() -> Self {
        Self {
            id: "streaming-assistant".into(),
            role: "assistant".into(),
            content: String::new(),
            tool_calls: Vec::new(),
            tool_name: None,
            tool_call_id: None,
            is_error: false,
        }
    }
}

pub fn ui_messages_from_core(messages: &[Message]) -> Vec<UiMessage> {
    messages.iter().filter_map(UiMessage::from_core).collect()
}

/// Full context message projection for the right-panel Context tab.
/// Unlike [`UiMessage`], system and hidden messages are preserved because they
/// are part of what the model receives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub created_at: Option<String>,
    pub hidden: bool,
    pub bytes: usize,
    pub tokens: usize,
}

fn estimate_text_tokens(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    (ascii / 4) + (non_ascii * 2 / 3) + 4
}

impl ContextMessage {
    pub fn from_core(message: &Message) -> Self {
        let mut content = message.text();
        for call in &message.tool_calls {
            if !content.is_empty() {
                content.push('\n');
            }
            let args = serde_json::to_string(&call.arguments)
                .unwrap_or_else(|_| call.arguments.to_string());
            content.push_str(&format!("→ {}({})", call.name, args));
        }
        let bytes = content.len();
        let tokens = message.estimated_tokens();
        Self {
            id: message
                .id
                .clone()
                .unwrap_or_else(|| mortenx_core::new_id("ctx_msg")),
            role: message.role.as_str().to_string(),
            content,
            created_at: Some(
                message
                    .created_at
                    .clone()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(mortenx_core::now_rfc3339),
            ),
            hidden: message.hidden,
            bytes,
            tokens,
        }
    }

    pub fn streaming_assistant(delta: &str) -> Self {
        Self {
            id: "streaming-assistant".into(),
            role: "assistant".into(),
            content: delta.to_string(),
            created_at: Some(mortenx_core::now_rfc3339()),
            hidden: false,
            bytes: delta.len(),
            tokens: estimate_text_tokens(delta),
        }
    }

    pub fn append_delta(&mut self, delta: &str) {
        self.content.push_str(delta);
        self.bytes = self.content.len();
        self.tokens = estimate_text_tokens(&self.content);
    }
}

pub fn context_messages_from_core(messages: &[Message]) -> Vec<ContextMessage> {
    messages.iter().map(ContextMessage::from_core).collect()
}

/// Sidebar thread summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    pub id: String,
    pub title: String,
    pub project_id: Option<String>,
    pub agent_id: Option<String>,
    pub updated_at: String,
    pub created_at: String,
}

impl From<&mortenx_runtime::ThreadRecord> for ThreadSummary {
    fn from(t: &mortenx_runtime::ThreadRecord) -> Self {
        Self {
            id: t.id.clone(),
            title: t
                .title
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "New Conversation".into()),
            project_id: t.project_id.clone(),
            agent_id: t
                .metadata
                .get("agent_id")
                .and_then(|v| v.as_str())
                .map(String::from),
            updated_at: t.updated_at.clone(),
            created_at: t.created_at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactInfo {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub body: String,
    pub allowed_tools: Vec<String>,
}

impl From<&mortenx_harness::Skill> for SkillInfo {
    fn from(s: &mortenx_harness::Skill) -> Self {
        Self {
            name: s.name.clone(),
            description: s.description.clone(),
            body: s.body.clone(),
            allowed_tools: s.allowed_tools.clone(),
        }
    }
}

impl From<&mortenx_runtime::AgentSkillRecord> for SkillInfo {
    fn from(s: &mortenx_runtime::AgentSkillRecord) -> Self {
        Self {
            name: s.name.clone(),
            description: s.description.clone(),
            body: s.body.clone(),
            allowed_tools: s.allowed_tools.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryItem {
    pub id: String,
    pub content: String,
    pub category: Option<String>,
    pub created_at: String,
}

impl From<&mortenx_harness::MemoryEntry> for MemoryItem {
    fn from(e: &mortenx_harness::MemoryEntry) -> Self {
        Self {
            id: e.id.clone(),
            content: e.content.clone(),
            category: e.category.clone(),
            created_at: e.created_at.clone(),
        }
    }
}

impl From<&mortenx_runtime::AgentMemoryRecord> for MemoryItem {
    fn from(e: &mortenx_runtime::AgentMemoryRecord) -> Self {
        Self {
            id: e.id.clone(),
            content: e.content.clone(),
            category: e.category.clone(),
            created_at: e.created_at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerItem {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<String>,
    pub enabled: bool,
}

impl From<&mortenx_core::config::McpServerConfig> for McpServerItem {
    fn from(s: &mortenx_core::config::McpServerConfig) -> Self {
        let mut env: Vec<String> = s.env.keys().cloned().collect();
        env.sort();
        Self {
            name: s.name.clone(),
            command: s.command.clone(),
            args: s.args.clone(),
            env,
            enabled: s.enabled,
        }
    }
}

impl From<&mortenx_runtime::AgentMcpRecord> for McpServerItem {
    fn from(s: &mortenx_runtime::AgentMcpRecord) -> Self {
        let mut env: Vec<String> = s.env.keys().cloned().collect();
        env.sort();
        Self {
            name: s.name.clone(),
            command: s.command.clone(),
            args: s.args.clone(),
            env,
            enabled: s.enabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub model: String,
    pub system_prompt: String,
    pub max_turns: u32,
    pub endpoint: String,
    pub remote_agent: String,
    pub api_key: String,
    pub is_builtin: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl AgentItem {
    pub fn is_proxy(&self) -> bool {
        self.kind == "proxy"
    }
}

impl From<&mortenx_runtime::AgentRecord> for AgentItem {
    fn from(a: &mortenx_runtime::AgentRecord) -> Self {
        let text = |key: &str| {
            a.config
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let max_turns = a
            .config
            .get("max_turns")
            .and_then(|v| v.as_u64())
            .unwrap_or(50) as u32;
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            description: a.description.clone(),
            kind: a.kind.clone(),
            model: text("model"),
            system_prompt: text("system_prompt"),
            max_turns,
            endpoint: text("endpoint"),
            remote_agent: text("remote_agent"),
            api_key: text("api_key"),
            is_builtin: a.id == mortenx_runtime::BUILTIN_AGENT_ID
                || a.config
                    .get("builtin")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            created_at: a.created_at.clone(),
            updated_at: a.updated_at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub status: String,
    pub trashed_at: Option<String>,
    pub updated_at: String,
    pub agent_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectUploadItem {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub path: String,
    pub size: i64,
    pub created_at: String,
}

impl From<&mortenx_runtime::ProjectUpload> for ProjectUploadItem {
    fn from(u: &mortenx_runtime::ProjectUpload) -> Self {
        Self {
            id: u.id.clone(),
            project_id: u.project_id.clone(),
            name: u.name.clone(),
            path: format!("shared/{}", u.name),
            size: u.size,
            created_at: u.created_at.clone(),
        }
    }
}

impl From<&mortenx_runtime::Project> for ProjectItem {
    fn from(p: &mortenx_runtime::Project) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            description: p.description.clone(),
            instructions: p.instructions.clone(),
            status: p.status.clone(),
            trashed_at: p.trashed_at.clone(),
            updated_at: p.updated_at.clone(),
            agent_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UsageInfo {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

impl UsageInfo {
    pub fn from_usage(u: &Usage) -> Self {
        Self {
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
            total_tokens: u.total(),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        let input = obj
            .get("input_tokens")
            .or_else(|| obj.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output = obj
            .get("output_tokens")
            .or_else(|| obj.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let total = obj
            .get("total_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(input + output);
        Some(Self {
            input_tokens: input,
            output_tokens: output,
            total_tokens: total,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoView {
    pub id: String,
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityEntry {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub is_error: bool,
    pub created_at: String,
    /// Full raw event payload for audit display.
    pub raw: String,
    /// Thread-global sequence number for persisted events.
    pub seq: Option<i64>,
    /// Owning message activity id for grouped delta events.
    pub group_id: Option<String>,
}

impl ActivityEntry {
    pub fn new(
        kind: impl Into<String>,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            id: mortenx_core::new_id("act"),
            kind: kind.into(),
            title: title.into(),
            detail: detail.into(),
            is_error: false,
            created_at: mortenx_core::now_rfc3339(),
            raw: String::new(),
            seq: None,
            group_id: None,
        }
    }

    pub fn error(mut self) -> Self {
        self.is_error = true;
        self
    }
}

/// Model option shown in the UI model selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub name: String,
    pub display_name: String,
    pub provider: String,
    pub model: String,
    pub supports_tools: bool,
    pub supports_vision: bool,
    pub thinking: bool,
    pub is_default: bool,
}

impl ModelInfo {
    pub fn from_config(m: &ModelConfig, default_name: Option<&str>) -> Self {
        Self {
            name: m.name.clone(),
            display_name: m.display_name.clone().unwrap_or_else(|| m.name.clone()),
            provider: m.provider.clone(),
            model: m.model.clone(),
            supports_tools: m.supports_tools,
            supports_vision: m.supports_vision,
            thinking: m.thinking,
            is_default: default_name == Some(m.name.as_str()),
        }
    }
}

pub fn models_from_config(config: &AppConfig) -> Vec<ModelInfo> {
    let default_name = config.default_model_name();
    config
        .models
        .iter()
        .map(|m| ModelInfo::from_config(m, default_name))
        .collect()
}

pub fn validate_thread_id(thread_id: &str) -> bool {
    !thread_id.is_empty()
        && thread_id.len() <= 128
        && thread_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Resolve desktop configuration from explicit paths / environment / defaults.
pub fn resolve_desktop_config(
    root: Option<PathBuf>,
    config_path: Option<PathBuf>,
) -> (AppConfig, PathBuf, PathBuf) {
    let root =
        root.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = root.canonicalize().unwrap_or(root);
    let config_path = match config_path {
        Some(p) if p.is_absolute() => p,
        Some(p) => root.join(p),
        None => match std::env::var("MORTENX_CONFIG") {
            Ok(p) if !p.is_empty() => {
                let p = PathBuf::from(p);
                if p.is_absolute() {
                    p
                } else {
                    root.join(p)
                }
            }
            _ => root.join("config.yaml"),
        },
    };
    let config = if config_path.exists() {
        mortenx_core::load_config(&config_path).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "failed to load config, falling back to default mock config");
            default_desktop_config()
        })
    } else {
        default_desktop_config()
    };
    (config, root, config_path)
}

/// Default offline configuration with a mock model.
pub fn default_desktop_config() -> AppConfig {
    let mut cfg = AppConfig::default();
    if cfg.models.is_empty() {
        cfg.models.push(ModelConfig {
            name: "mock".into(),
            display_name: Some("Mock Model (offline)".into()),
            provider: "mock".into(),
            model: "mock-1".into(),
            supports_tools: true,
            ..Default::default()
        });
        cfg.default_model = Some("mock".into());
    }
    cfg
}

/// Check whether a path exists (used for settings display).
pub fn path_display(path: &Path) -> String {
    path.display().to_string()
}

/// Global search hit shown in the Search view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResultItem {
    pub thread_id: String,
    pub title: String,
    pub snippet: String,
    pub matched_in: Vec<String>,
    pub updated_at: String,
}

impl SearchResultItem {
    pub fn from_value(v: &Value) -> Option<Self> {
        let thread_id = v.get("thread_id")?.as_str()?.to_string();
        let title = v
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let snippet = v
            .get("snippet")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        let matched_in = v
            .get("matched_in")
            .and_then(|m| m.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let updated_at = v
            .get("updated_at")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        Some(Self {
            thread_id,
            title,
            snippet,
            matched_in,
            updated_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelUsage {
    pub model_name: String,
    pub runs: i64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

/// Workspace statistics view-model parsed from `SqliteStore::stats()`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatsView {
    pub threads: i64,
    pub runs_total: i64,
    pub runs_active: i64,
    pub runs_by_status: Vec<(String, i64)>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub events: i64,
    pub checkpoints: i64,
    pub projects_active: i64,
    pub projects_archived: i64,
    pub projects_trashed: i64,
    pub tasks_total: i64,
    pub tasks_enabled: i64,
    pub models: Vec<ModelUsage>,
}

impl StatsView {
    pub fn from_value(v: &Value) -> Self {
        let i = |val: Option<&Value>| val.and_then(|x| x.as_i64()).unwrap_or(0);
        let u = |val: Option<&Value>| val.and_then(|x| x.as_u64()).unwrap_or(0);
        let by_status = v["runs"]["by_status"]
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(k, val)| (k.clone(), val.as_i64().unwrap_or(0)))
                    .collect()
            })
            .unwrap_or_default();
        let models = v["models"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|m| ModelUsage {
                        model_name: m
                            .get("model_name")
                            .and_then(|x| x.as_str())
                            .unwrap_or("(unknown)")
                            .to_string(),
                        runs: m.get("runs").and_then(|x| x.as_i64()).unwrap_or(0),
                        input_tokens: m.get("input_tokens").and_then(|x| x.as_u64()).unwrap_or(0),
                        output_tokens: m.get("output_tokens").and_then(|x| x.as_u64()).unwrap_or(0),
                        total_tokens: m.get("total_tokens").and_then(|x| x.as_u64()).unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            threads: i(v.get("threads")),
            runs_total: i(v.get("runs").and_then(|r| r.get("total"))),
            runs_active: i(v.get("runs").and_then(|r| r.get("active"))),
            runs_by_status: by_status,
            input_tokens: u(v.get("tokens").and_then(|t| t.get("input"))),
            output_tokens: u(v.get("tokens").and_then(|t| t.get("output"))),
            total_tokens: u(v.get("tokens").and_then(|t| t.get("total"))),
            events: i(v.get("events")),
            checkpoints: i(v.get("checkpoints")),
            projects_active: i(v.get("projects").and_then(|p| p.get("active"))),
            projects_archived: i(v.get("projects").and_then(|p| p.get("archived"))),
            projects_trashed: i(v.get("projects").and_then(|p| p.get("trashed"))),
            tasks_total: i(v.get("scheduled_tasks").and_then(|t| t.get("total"))),
            tasks_enabled: i(v.get("scheduled_tasks").and_then(|t| t.get("enabled"))),
            models,
        }
    }
}

/// Scheduled task row shown in the Tasks view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub schedule: String,
    pub enabled: bool,
    pub prompt: String,
    pub thread_id: Option<String>,
    pub model_name: Option<String>,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
}

impl From<&mortenx_runtime::ScheduledTask> for TaskItem {
    fn from(t: &mortenx_runtime::ScheduledTask) -> Self {
        Self {
            id: t.id.clone(),
            name: t.name.clone(),
            description: t.description.clone(),
            schedule: t.schedule.clone(),
            enabled: t.enabled,
            prompt: t.prompt.clone(),
            thread_id: t.thread_id.clone(),
            model_name: t.model_name.clone(),
            next_run_at: t.next_run_at.clone(),
            last_run_at: t.last_run_at.clone(),
            last_status: t.last_status.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mortenx_core::ToolCall;

    #[test]
    fn context_message_fills_missing_timestamp() {
        let mut msg = Message::user("hello");
        msg.created_at = None;
        let ctx = ContextMessage::from_core(&msg);
        assert!(ctx
            .created_at
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty()));
        assert_eq!(ctx.role, "user");
        assert_eq!(ctx.content, "hello");
    }

    #[test]
    fn converts_core_messages_filters_system_and_hidden() {
        let mut hidden = Message::assistant("secret");
        hidden.hidden = true;
        let msgs = vec![
            Message::system("sys"),
            Message::user("hello"),
            hidden,
            Message::assistant_tool_calls(
                "".into(),
                vec![ToolCall::new(
                    "c1",
                    "read_file",
                    serde_json::json!({"path":"a.txt"}),
                )],
            ),
            Message::tool_result("c1", "read_file", "content"),
        ];
        let ui = ui_messages_from_core(&msgs);
        assert_eq!(ui.len(), 3);
        assert_eq!(ui[0].role, "user");
        assert_eq!(ui[1].role, "assistant");
        assert_eq!(ui[1].tool_calls.len(), 1);
        assert_eq!(ui[1].tool_calls[0].name, "read_file");
        assert_eq!(ui[2].role, "tool");
        assert_eq!(ui[2].tool_name.as_deref(), Some("read_file"));
    }

    #[test]
    fn model_info_preserves_local_name_and_wire_model() {
        let cfg = mortenx_core::config::parse_config_str(
            r#"
models:
  - name: local-display
    display_name: Local Display
    provider: openai
    model: cloud-wire-model
default_model: local-display
"#,
        )
        .unwrap();
        let models = models_from_config(&cfg);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "local-display");
        assert_eq!(models[0].model, "cloud-wire-model");
        assert!(models[0].is_default);
    }

    #[test]
    fn resolves_default_config_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let (cfg, root, path) = resolve_desktop_config(Some(dir.path().to_path_buf()), None);
        assert_eq!(root, dir.path().canonicalize().unwrap());
        assert_eq!(path, root.join("config.yaml"));
        assert_eq!(cfg.default_model_name(), Some("mock"));
        assert_eq!(cfg.model(None).unwrap().model, "mock-1");
    }

    #[test]
    fn usage_parsing_from_frame_values() {
        let u = UsageInfo::from_value(
            &serde_json::json!({"input_tokens": 10, "output_tokens": 5, "total_tokens": 15}),
        )
        .unwrap();
        assert_eq!(u.total_tokens, 15);
        let u =
            UsageInfo::from_value(&serde_json::json!({"prompt_tokens": 3, "completion_tokens": 4}))
                .unwrap();
        assert_eq!(u.total_tokens, 7);
        assert!(UsageInfo::from_value(&serde_json::json!("nope")).is_none());
    }

    #[test]
    fn thread_id_validation() {
        assert!(validate_thread_id("thread_abc-123"));
        assert!(!validate_thread_id("../evil"));
        assert!(!validate_thread_id(""));
    }
}
