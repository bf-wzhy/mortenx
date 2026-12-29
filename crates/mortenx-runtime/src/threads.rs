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
}
