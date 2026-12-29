//! mortenx-core: shared domain types, configuration and errors for mortenx.

pub mod config;
pub mod error;
pub mod event;
pub mod message;
pub mod run;
pub mod tool;

pub use config::{load_config, AppConfig, ConfigError, ModelConfig};
pub use error::{MortenxError, Result};
pub use event::{EventCategory, RunEvent, StreamFrame};
pub use message::{Content, Message, Role, Usage};
pub use run::{Goal, RunStatus, TodoItem};
pub use tool::{ToolCall, ToolDefinition, ToolResult};

/// Generate a new short identifier with a prefix.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}

/// Current UTC timestamp as RFC3339 string.
pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
