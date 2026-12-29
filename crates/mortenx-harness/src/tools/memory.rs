use async_trait::async_trait;
use mortenx_core::{MortenxError, Result, ToolCall, ToolDefinition};
use serde_json::json;

use super::{optional_string_arg, optional_usize_arg, string_arg, Tool, ToolContext};

/// Tool allowing the agent to persist a memory note.
pub struct RememberTool;

#[async_trait]
impl Tool for RememberTool {
    fn name(&self) -> &str {
        "remember"
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "remember",
            "Save a durable note about the user or project for future conversations.",
            json!({
                "type": "object",
                "properties": {
                    "content": {"type": "string", "description": "Concise fact to remember"},
                    "category": {"type": "string", "description": "Optional category (preference, fact, project...)"}
                },
                "required": ["content"]
            }),
        )
    }

    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let store = ctx
            .memory
            .as_ref()
            .ok_or_else(|| MortenxError::Tool("memory is disabled".into()))?;
        let content = string_arg(&call.arguments, "content")?;
        let category = optional_string_arg(&call.arguments, "category");
        let entry = store.add(&content, category)?;
        Ok(format!("remembered ({})", entry.id))
    }
}

/// Tool allowing the agent to search memories.
pub struct RecallTool;

#[async_trait]
impl Tool for RecallTool {
    fn name(&self) -> &str {
        "recall"
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "recall",
            "Search long-term memories for relevant notes.",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "top_k": {"type": "integer", "minimum": 1, "default": 5}
                },
                "required": ["query"]
            }),
        )
    }

    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let store = ctx
            .memory
            .as_ref()
            .ok_or_else(|| MortenxError::Tool("memory is disabled".into()))?;
        let query = string_arg(&call.arguments, "query")?;
        let top_k = optional_usize_arg(&call.arguments, "top_k").unwrap_or(5);
        let hits = store.search(&query, top_k);
        if hits.is_empty() {
            return Ok("no matching memories".into());
        }
        Ok(hits
            .iter()
            .map(|e| {
                format!(
                    "- [{}] {} ({})",
                    e.category.clone().unwrap_or_else(|| "general".into()),
                    e.content,
                    e.id
                )
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryStore;
    use crate::sandbox::Workspace;
    use crate::tools::ToolRegistry;
    use std::sync::Arc;

    #[tokio::test]
    async fn remember_and_recall_tools() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let mut ctx = ToolContext::new(ws, "t", "r");
        let store = Arc::new(MemoryStore::in_memory(10));
        ctx.memory = Some(store.clone());
        let reg = ToolRegistry::with_builtins();
        let r = reg
            .execute(
                &ToolCall::new(
                    "1",
                    "remember",
                    json!({"content":"prefers dark mode","category":"preference"}),
                ),
                &ctx,
            )
            .await;
        assert!(!r.is_error, "{}", r.content);
        assert_eq!(store.len(), 1);
        let r = reg
            .execute(&ToolCall::new("2", "recall", json!({"query":"dark"})), &ctx)
            .await;
        assert!(r.content.contains("prefers dark mode"));

        let mut ctx2 = ToolContext::new(Arc::new(Workspace::new(dir.path()).unwrap()), "t", "r");
        ctx2.memory = None;
        let r = reg
            .execute(
                &ToolCall::new("3", "remember", json!({"content":"x"})),
                &ctx2,
            )
            .await;
        assert!(r.is_error);
        assert!(r.content.contains("disabled"));
    }
}
