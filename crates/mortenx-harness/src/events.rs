use std::sync::Arc;

use mortenx_core::{Message, ToolResult};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Internal agent event emitted during a run; runtime maps these to stream frames.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentEvent {
    /// Full assistant message chunk (streamed as `messages-tuple`).
    Message { message: Message, metadata: Value },
    /// Incremental assistant text delta emitted while the model streams tokens.
    MessageDelta { delta: String, metadata: Value },
    /// Graph state snapshot (`values` stream mode).
    Values { values: Value },
    /// Node update (`updates` stream mode).
    Update { node: String, update: Value },
    /// Named custom event (`custom` stream mode).
    Custom { name: String, data: Value },
    /// A tool call started running (parallel tool batches emit one per call
    /// before any result arrives).
    ToolStart {
        call: mortenx_core::ToolCall,
        metadata: Value,
    },
    /// Tool result event for tracing/subagent cards.
    ToolResult { result: ToolResult },
}

/// Sink that receives agent events synchronously.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: AgentEvent);
}

/// Drops all events (useful in SDK tests).
#[derive(Debug, Default)]
pub struct NoopSink;

impl EventSink for NoopSink {
    fn emit(&self, _event: AgentEvent) {}
}

/// Stores events in memory for assertions.
#[derive(Debug, Default)]
pub struct CollectingSink {
    events: Mutex<Vec<AgentEvent>>,
}

impl CollectingSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn events(&self) -> Vec<AgentEvent> {
        self.events.lock().clone()
    }

    pub fn drain(&self) -> Vec<AgentEvent> {
        std::mem::take(&mut *self.events.lock())
    }
}

impl EventSink for CollectingSink {
    fn emit(&self, event: AgentEvent) {
        self.events.lock().push(event);
    }
}

/// Fan-out sink broadcasting events to multiple sinks.
pub struct MultiSink {
    sinks: Vec<Arc<dyn EventSink>>,
}

impl MultiSink {
    pub fn new(sinks: Vec<Arc<dyn EventSink>>) -> Self {
        Self { sinks }
    }
}

impl EventSink for MultiSink {
    fn emit(&self, event: AgentEvent) {
        for s in &self.sinks {
            s.emit(event.clone());
        }
    }
}
