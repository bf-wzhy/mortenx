//! Thread branching / fork helpers.

use mortenx_core::{now_rfc3339, MortenxError, Result};
use serde_json::{json, Value};

use crate::store::{NewThread, SqliteStore, ThreadRecord};

/// Fork a thread by copying its latest checkpoint into a new thread.
///
/// `title` overrides the copied source title when provided; `max_messages`
/// keeps only the first N messages from the checkpoint conversation.
pub fn fork_thread(
    store: &SqliteStore,
    source_id: &str,
    title: Option<&str>,
    max_messages: Option<usize>,
) -> Result<(ThreadRecord, usize)> {
    let source = store.get_thread(source_id)?;
    if let Some(0) = max_messages {
        return Err(MortenxError::InvalidInput(
            "max_messages must be at least 1".into(),
        ));
    }
    let title = match title {
        Some(t) => {
            let t = t.trim();
            if t.is_empty() {
                return Err(MortenxError::InvalidInput(
                    "thread title must not be empty".into(),
                ));
            }
            Some(t.to_string())
        }
        None => source.title.clone(),
    };

    let checkpoint = store.latest_checkpoint(source_id)?;
    let mut state: Option<Value> = checkpoint.map(|cp| cp.state);
    let mut message_count = 0usize;
    if let Some(state) = state.as_mut() {
        if let Some(messages) = state.get_mut("messages").and_then(|m| m.as_array_mut()) {
            if let Some(limit) = max_messages {
                messages.truncate(limit);
            }
            message_count = messages.len();
        }
        if let Some(t) = &title {
            if let Some(obj) = state.as_object_mut() {
                obj.insert("title".into(), Value::String(t.clone()));
            }
        }
    }

    let mut metadata = source.metadata.clone();
    if !metadata.is_object() {
        metadata = json!({});
    }
    if let Some(obj) = metadata.as_object_mut() {
        obj.insert("forked_from".into(), Value::String(source.id.clone()));
        obj.insert("forked_at".into(), Value::String(now_rfc3339()));
        if let Some(limit) = max_messages {
            obj.insert("forked_max_messages".into(), json!(limit));
        }
    }

    let thread = store.create_thread(NewThread {
        title,
        metadata,
        project_id: source.project_id,
    })?;
    if let Some(state) = state {
        store.save_checkpoint(&thread.id, state)?;
    }
    Ok((thread, message_count))
}

/// Search thread titles and latest-checkpoint messages (case-insensitive).
pub fn search_threads(store: &SqliteStore, query: &str, limit: usize) -> Result<Vec<Value>> {
    let query = query.trim();
    if query.is_empty() {
        return Err(MortenxError::InvalidInput(
            "search query must not be empty".into(),
        ));
    }
    let needle = query.to_lowercase();
    let limit = limit.clamp(1, 100);
    let mut results = Vec::new();
    for thread in store.list_threads(1000, 0, None)? {
        let mut matched_in: Vec<&str> = Vec::new();
        let mut matches: Vec<Value> = Vec::new();
        if let Some(title) = &thread.title {
            if title.to_lowercase().contains(&needle) {
                matched_in.push("title");
                matches.push(json!({
                    "field": "title",
                    "snippet": make_snippet(title, query, 80),
                }));
            }
        }
        let messages = crate::export::visible_messages(store, &thread.id)?;
        for (idx, msg) in messages.iter().enumerate() {
            let text = msg.text();
            if text.to_lowercase().contains(&needle) {
                matched_in.push("message");
                matches.push(json!({
                    "field": "message",
                    "message_index": idx,
                    "role": msg.role.as_str(),
                    "snippet": make_snippet(&text, query, 120),
                }));
                break;
            }
        }
        if !matched_in.is_empty() {
            results.push(json!({
                "thread_id": thread.id,
                "title": thread.title,
                "updated_at": thread.updated_at,
                "matched_in": matched_in,
                "snippet": matches[0]["snippet"],
                "matches": matches,
            }));
            if results.len() >= limit {
                break;
            }
        }
    }
    Ok(results)
}

fn make_snippet(text: &str, query: &str, radius: usize) -> String {
    let lower = text.to_lowercase();
    let q = query.to_lowercase();
    let byte_pos = lower.find(&q).unwrap_or(0);
    let char_pos = lower[..byte_pos].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = char_pos.saturating_sub(radius / 2);
    let end = (char_pos + q.chars().count() + radius / 2).min(chars.len());
    let mut snippet = String::new();
    if start > 0 {
        snippet.push_str("...");
    }
    snippet.extend(&chars[start..end]);
    if end < chars.len() {
        snippet.push_str("...");
    }
    snippet.replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use mortenx_core::Message;

    #[test]
    fn fork_copies_checkpoint_and_metadata() {
        let store = SqliteStore::open_in_memory().unwrap();
        let source = store
            .create_thread(NewThread {
                title: Some("Source".into()),
                metadata: json!({"tag": "x"}),
                ..Default::default()
            })
            .unwrap();
        let cp = store
            .save_checkpoint(
                &source.id,
                json!({"messages": [Message::user("one"), Message::assistant("two"), Message::user("three")]}),
            )
            .unwrap();
        assert!(cp.step >= 1);

        let (forked, count) = fork_thread(&store, &source.id, None, Some(2)).unwrap();
        assert_ne!(forked.id, source.id);
        assert_eq!(forked.title.as_deref(), Some("Source"));
        assert_eq!(count, 2);
        assert_eq!(forked.metadata["tag"], "x");
        assert_eq!(forked.metadata["forked_from"], source.id.as_str());
        let forked_cp = store.latest_checkpoint(&forked.id).unwrap().unwrap();
        let msgs = forked_cp.state["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1]["content"], "two");

        // source unchanged
        let src_cp = store.latest_checkpoint(&source.id).unwrap().unwrap();
        assert_eq!(src_cp.state["messages"].as_array().unwrap().len(), 3);

        assert!(fork_thread(&store, &source.id, Some("  "), None).is_err());
        assert!(fork_thread(&store, &source.id, None, Some(0)).is_err());
        assert!(fork_thread(&store, "thread_missing", None, None).is_err());
    }

    #[test]
    fn search_threads_matches_titles_and_messages() {
        let store = SqliteStore::open_in_memory().unwrap();
        let a = store
            .create_thread(NewThread {
                title: Some("Rust Release Plan".into()),
                ..Default::default()
            })
            .unwrap();
        store
            .save_checkpoint(&a.id, json!({"messages": [Message::user("unrelated")]}))
            .unwrap();
        let b = store
            .create_thread(NewThread {
                title: Some("Other".into()),
                ..Default::default()
            })
            .unwrap();
        store
            .save_checkpoint(
                &b.id,
                json!({"messages": [Message::user("please investigate the needle here"), Message::assistant("ok")]}),
            )
            .unwrap();
        let mut hidden = Message::user("needle hidden");
        hidden.hidden = true;
        let c = store
            .create_thread(NewThread {
                title: Some("Hidden Only".into()),
                ..Default::default()
            })
            .unwrap();
        store
            .save_checkpoint(&c.id, json!({"messages": [hidden]}))
            .unwrap();

        let title_hits = search_threads(&store, "release", 10).unwrap();
        assert_eq!(title_hits.len(), 1);
        assert_eq!(title_hits[0]["thread_id"], a.id.as_str());
        assert_eq!(title_hits[0]["matched_in"][0], "title");

        let msg_hits = search_threads(&store, "NEEDLE", 10).unwrap();
        assert_eq!(msg_hits.len(), 1, "{msg_hits:?}");
        assert_eq!(msg_hits[0]["thread_id"], b.id.as_str());
        assert_eq!(msg_hits[0]["matched_in"][0], "message");
        assert_eq!(msg_hits[0]["matches"][0]["role"], "user");
        assert!(msg_hits[0]["snippet"].as_str().unwrap().contains("needle"));

        assert!(search_threads(&store, "   ", 10).is_err());
        let limited = search_threads(&store, "needle", 1).unwrap();
        assert_eq!(limited.len(), 1);
    }
}
