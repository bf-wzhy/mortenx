use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Event category used for consumer routing (mirrors deer-flow catalog).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventCategory {
    Message,
    Trace,
    Outputs,
    Error,
    Middleware,
    Context,
    Subagent,
    Workspace,
    Custom,
}

impl EventCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventCategory::Message => "message",
            EventCategory::Trace => "trace",
            EventCategory::Outputs => "outputs",
            EventCategory::Error => "error",
            EventCategory::Middleware => "middleware",
            EventCategory::Context => "context",
            EventCategory::Subagent => "subagent",
            EventCategory::Workspace => "workspace",
            EventCategory::Custom => "custom",
        }
    }
}

/// Persisted run event envelope (thread-global monotonic `seq`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunEvent {
    pub thread_id: String,
    pub run_id: String,
    pub seq: i64,
    pub event_type: String,
    pub category: EventCategory,
    pub content: Value,
    #[serde(default)]
    pub metadata: Value,
    pub created_at: String,
    /// Verbatim payload of the original emitted event for audit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_json: Option<String>,
}

impl RunEvent {
    pub fn new(
        thread_id: impl Into<String>,
        run_id: impl Into<String>,
        seq: i64,
        event_type: impl Into<String>,
        category: EventCategory,
        content: Value,
    ) -> Self {
        Self {
            thread_id: thread_id.into(),
            run_id: run_id.into(),
            seq,
            event_type: event_type.into(),
            category,
            content,
            metadata: Value::Object(Default::default()),
            created_at: crate::now_rfc3339(),
            raw_json: None,
        }
    }
}

/// SSE frame emitted on the run stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamFrame {
    /// SSE event name: metadata | values | messages-tuple | updates | custom | error | end
    pub event: String,
    pub data: Value,
}

impl StreamFrame {
    pub fn new(event: impl Into<String>, data: Value) -> Self {
        Self {
            event: event.into(),
            data,
        }
    }
}
