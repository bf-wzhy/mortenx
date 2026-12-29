use async_trait::async_trait;
use mortenx_core::{MortenxError, Result, TodoItem, ToolCall, ToolDefinition};
use serde_json::{json, Value};

use super::{Tool, ToolContext};

/// Tool for maintaining the plan-mode todo list.
pub struct TodoTool;

pub fn validate_todo_status(status: &str) -> Result<String> {
    match status {
        "pending" | "in_progress" | "completed" | "cancelled" => Ok(status.to_string()),
        other => Err(MortenxError::Tool(format!(
            "invalid todo status `{other}`; expected pending|in_progress|completed|cancelled"
        ))),
    }
}

pub fn parse_todos(value: &Value) -> Result<Vec<TodoItem>> {
    let arr = value
        .as_array()
        .ok_or_else(|| MortenxError::Tool("`todos` must be an array".into()))?;
    let mut out = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| MortenxError::Tool(format!("todos[{idx}] must be an object")))?;
        let content = obj
            .get("content")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                MortenxError::Tool(format!("todos[{idx}] requires non-empty `content`"))
            })?;
        let status = obj
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("pending");
        let status = validate_todo_status(status)?;
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| (idx + 1).to_string());
        out.push(TodoItem {
            id,
            content,
            status,
        });
    }
    Ok(out)
}

pub fn render_todos(todos: &[TodoItem]) -> String {
    if todos.is_empty() {
        return "(todo list cleared)".into();
    }
    todos
        .iter()
        .map(|t| {
            let mark = match t.status.as_str() {
                "completed" => "x",
                "in_progress" => "~",
                "cancelled" => "-",
                _ => " ",
            };
            format!("[{mark}] {} ({})", t.content, t.status)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[async_trait]
impl Tool for TodoTool {
    fn name(&self) -> &str {
        "todo"
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "todo",
            "Replace the current todo list. Use it to plan and track multi-step work.",
            json!({
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "content": {"type": "string"},
                                "status": {"type": "string", "enum": ["pending", "in_progress", "completed", "cancelled"]},
                                "id": {"type": "string"}
                            },
                            "required": ["content"]
                        }
                    }
                },
                "required": ["todos"]
            }),
        )
    }

    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let todos = parse_todos(call.arguments.get("todos").unwrap_or(&Value::Null))?;
        if let Some(slot) = &ctx.todo {
            *slot.lock() = todos.clone();
        }
        if let Some(sink) = &ctx.sink {
            sink.emit(crate::events::AgentEvent::Custom {
                name: "todo".into(),
                data: json!({"todos": todos}),
            });
        }
        Ok(render_todos(&todos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::CollectingSink;
    use crate::tools::ToolRegistry;
    use parking_lot::Mutex;
    use std::sync::Arc;

    #[tokio::test]
    async fn todo_tool_updates_list_and_emits_event() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(crate::sandbox::Workspace::new(dir.path()).unwrap());
        let mut ctx = ToolContext::new(ws, "t", "r");
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::new(CollectingSink::new());
        ctx.todo = Some(store.clone());
        ctx.sink = Some(sink.clone());
        let reg = ToolRegistry::with_builtins();
        let r = reg
            .execute(
                &ToolCall::new(
                    "1",
                    "todo",
                    json!({"todos":[{"content":"write code","status":"in_progress"},{"content":"test"}]}),
                ),
                &ctx,
            )
            .await;
        assert!(!r.is_error, "{}", r.content);
        assert_eq!(store.lock().len(), 2);
        assert!(r.content.contains("[~] write code (in_progress)"));
        assert!(r.content.contains("[ ] test (pending)"));
        let events = sink.events();
        assert!(events.iter().any(
            |e| matches!(e, crate::events::AgentEvent::Custom { name, .. } if name == "todo")
        ));

        let bad = reg
            .execute(
                &ToolCall::new(
                    "2",
                    "todo",
                    json!({"todos":[{"content":"x","status":"bogus"}]}),
                ),
                &ctx,
            )
            .await;
        assert!(bad.is_error);
        assert!(bad.content.contains("invalid todo status"));
    }
}
