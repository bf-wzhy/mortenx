//! Conversation export helpers shared by the gateway and CLI.

use mortenx_core::{Message, Result};
use serde_json::{json, Value};

use crate::store::{SqliteStore, ThreadRecord};

/// Load visible conversation messages from the thread's latest checkpoint.
pub fn visible_messages(store: &SqliteStore, thread_id: &str) -> Result<Vec<Message>> {
    store.get_thread(thread_id)?;
    let messages = match store.latest_checkpoint(thread_id)? {
        Some(cp) => cp
            .state
            .get("messages")
            .cloned()
            .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
            .unwrap_or_default(),
        None => Vec::new(),
    };
    Ok(messages.into_iter().filter(|m| !m.hidden).collect())
}

/// Build a structured export payload for a thread.
pub fn build_thread_export(
    store: &SqliteStore,
    thread_id: &str,
    exported_at: &str,
) -> Result<Value> {
    let thread = store.get_thread(thread_id)?;
    let messages = visible_messages(store, thread_id)?;
    let runs = store.list_runs(thread_id, 1000)?;
    let events = store.list_thread_events(thread_id)?;
    let checkpoint = store.latest_checkpoint(thread_id)?;
    Ok(json!({
        "export_version": 1,
        "exported_at": exported_at,
        "thread": thread_json(&thread),
        "checkpoint": checkpoint.map(|cp| json!({
            "checkpoint_id": cp.checkpoint_id,
            "step": cp.step,
            "created_at": cp.created_at,
        })),
        "messages": messages,
        "message_count": messages.len(),
        "runs": runs,
        "events": events,
    }))
}

fn thread_json(t: &ThreadRecord) -> Value {
    json!({
        "id": t.id,
        "thread_id": t.id,
        "title": t.title,
        "metadata": t.metadata,
        "project_id": t.project_id,
        "created_at": t.created_at,
        "updated_at": t.updated_at,
    })
}

/// Render an export payload as a human-readable Markdown transcript.
pub fn render_markdown(export: &Value) -> String {
    let thread = &export["thread"];
    let title = thread["title"].as_str().unwrap_or("(untitled)");
    let id = thread["id"].as_str().unwrap_or("");
    let updated_at = thread["updated_at"].as_str().unwrap_or("");
    let mut out = String::new();
    out.push_str(&format!("# {title}\n\n"));
    out.push_str(&format!("- Thread ID: `{id}`\n"));
    if !updated_at.is_empty() {
        out.push_str(&format!("- Updated: {updated_at}\n"));
    }
    if let Some(exported) = export["exported_at"].as_str() {
        out.push_str(&format!("- Exported: {exported}\n"));
    }
    out.push_str("\n---\n\n");

    let messages = export["messages"].as_array().cloned().unwrap_or_default();
    if messages.is_empty() {
        out.push_str("_No messages._\n");
        return out;
    }
    for msg in &messages {
        let role = msg["role"].as_str().unwrap_or("unknown");
        let heading = match role {
            "user" => "User".to_string(),
            "assistant" => "Assistant".to_string(),
            "system" => "System".to_string(),
            "tool" => match msg["name"].as_str() {
                Some(name) if !name.is_empty() => format!("Tool ({name})"),
                _ => "Tool".to_string(),
            },
            other => other.to_string(),
        };
        out.push_str(&format!("## {heading}\n\n"));
        let text = message_text(msg);
        if !text.trim().is_empty() {
            out.push_str(text.trim_end());
            out.push_str("\n\n");
        }
        if let Some(calls) = msg["tool_calls"].as_array() {
            for call in calls {
                let name = call["name"].as_str().unwrap_or("tool");
                let args = call["arguments"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| call["arguments"].to_string());
                out.push_str(&format!(
                    "**Tool call `{name}`**\n\n```json\n{args}\n```\n\n"
                ));
            }
        }
    }
    out
}

fn message_text(msg: &Value) -> String {
    match &msg["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Build export payload and render Markdown in one call.
pub fn export_thread_markdown(
    store: &SqliteStore,
    thread_id: &str,
    exported_at: &str,
) -> Result<String> {
    let export = build_thread_export(store, thread_id, exported_at)?;
    Ok(render_markdown(&export))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewThread;
    use mortenx_core::Message;
    use serde_json::json;

    #[test]
    fn export_includes_messages_and_renders_markdown() {
        let store = SqliteStore::open_in_memory().unwrap();
        let thread = store
            .create_thread(NewThread {
                title: Some("Export Test".into()),
                ..Default::default()
            })
            .unwrap();
        let mut hidden = Message::assistant("secret");
        hidden.hidden = true;
        let state = json!({
            "messages": [
                Message::system("sys prompt"),
                Message::user("hello"),
                Message::assistant("world"),
                hidden,
                Message::assistant_tool_calls(
                    Default::default(),
                    vec![mortenx_core::ToolCall::new("c1", "read_file", json!({"path": "a.txt"}))]
                ),
            ]
        });
        store.save_checkpoint(&thread.id, state).unwrap();

        let export = build_thread_export(&store, &thread.id, "2026-01-01T00:00:00Z").unwrap();
        assert_eq!(export["message_count"], 4);
        assert_eq!(export["thread"]["title"], "Export Test");
        let md = render_markdown(&export);
        assert!(md.contains("# Export Test"));
        assert!(md.contains("## User\n\nhello"));
        assert!(md.contains("## Assistant\n\nworld"));
        assert!(md.contains("**Tool call `read_file`**"));
        assert!(!md.contains("secret"));
    }
}
