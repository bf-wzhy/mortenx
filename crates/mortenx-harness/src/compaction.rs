use mortenx_core::{Message, Role};

/// Result of compacting a conversation to fit a context budget.
#[derive(Debug, Clone)]
pub struct CompactionResult {
    pub messages: Vec<Message>,
    pub compacted: bool,
    pub summarized: usize,
    pub summary: String,
}

/// Estimate total tokens for a message list.
pub fn total_tokens(messages: &[Message]) -> usize {
    messages.iter().map(|m| m.estimated_tokens()).sum()
}

fn message_brief(m: &Message, max_chars: usize) -> String {
    let text = match m.role {
        Role::Assistant if !m.tool_calls.is_empty() => {
            let calls: Vec<String> = m
                .tool_calls
                .iter()
                .map(|c| format!("{}({})", c.name, c.arguments))
                .collect();
            format!(
                "{}{} [tool_calls: {}]",
                m.text(),
                if m.text().is_empty() { "" } else { " " },
                calls.join(", ")
            )
        }
        _ => m.text(),
    };
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated: String = collapsed.chars().take(max_chars).collect();
    if collapsed.chars().count() > max_chars {
        format!("{truncated}…")
    } else {
        truncated
    }
}

/// Deterministically compact older messages into a single summary system message.
///
/// Keeps all original system messages and the last `keep_last` non-system messages.
/// The kept suffix is adjusted so it never begins with a tool result (preserving
/// assistant tool-call / tool-result pairing).
pub fn compact_messages(
    messages: &[Message],
    max_tokens: usize,
    keep_last: usize,
    max_summary_chars: usize,
) -> CompactionResult {
    let current = total_tokens(messages);
    if current <= max_tokens {
        return CompactionResult {
            messages: messages.to_vec(),
            compacted: false,
            summarized: 0,
            summary: String::new(),
        };
    }
    let mut systems: Vec<Message> = Vec::new();
    let mut rest: Vec<Message> = Vec::new();
    for m in messages {
        if m.role == Role::System {
            systems.push(m.clone());
        } else {
            rest.push(m.clone());
        }
    }
    if rest.len() <= 1 {
        return CompactionResult {
            messages: messages.to_vec(),
            compacted: false,
            summarized: 0,
            summary: String::new(),
        };
    }
    let keep = keep_last.max(1).min(rest.len() - 1);
    let mut split = rest.len() - keep;
    while split > 0 && rest[split].role == Role::Tool {
        split -= 1;
    }
    if split == 0 {
        return CompactionResult {
            messages: messages.to_vec(),
            compacted: false,
            summarized: 0,
            summary: String::new(),
        };
    }
    let older = &rest[..split];
    let recent = &rest[split..];
    let mut summary =
        String::from("## Conversation Summary\nEarlier messages were compacted to save context:\n");
    for m in older {
        let brief = message_brief(m, 200);
        if brief.is_empty() {
            continue;
        }
        summary.push_str(&format!("- {}: {}\n", m.role.as_str(), brief));
        if summary.chars().count() >= max_summary_chars {
            break;
        }
    }
    let summary: String = summary.chars().take(max_summary_chars.max(100)).collect();
    let mut out = systems;
    let mut summary_msg = Message::system(summary.clone());
    summary_msg.hidden = true;
    out.push(summary_msg);
    out.extend(recent.iter().cloned());
    CompactionResult {
        messages: out,
        compacted: true,
        summarized: older.len(),
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_budget_is_unchanged() {
        let msgs = vec![
            Message::system("sys"),
            Message::user("hi"),
            Message::assistant("hello"),
        ];
        let r = compact_messages(&msgs, 10_000, 2, 4000);
        assert!(!r.compacted);
        assert_eq!(r.messages.len(), 3);
    }

    #[test]
    fn over_budget_summarizes_older_messages() {
        let mut msgs = vec![Message::system("sys")];
        for i in 0..10 {
            msgs.push(Message::user(format!(
                "user message number {i} with padding {}",
                "x".repeat(200)
            )));
            msgs.push(Message::assistant(format!(
                "assistant reply {i} {}",
                "y".repeat(200)
            )));
        }
        let r = compact_messages(&msgs, 200, 2, 4000);
        assert!(r.compacted);
        assert!(r.summarized > 0);
        // system preserved + summary + last 2
        assert_eq!(r.messages[0].role, Role::System);
        assert_eq!(r.messages[0].text(), "sys");
        assert!(r.messages[1].hidden);
        assert!(r.messages[1].text().contains("Conversation Summary"));
        assert_eq!(r.messages.len(), 4);
        assert!(total_tokens(&r.messages) < total_tokens(&msgs));
    }

    #[test]
    fn keeps_tool_call_pairing() {
        let msgs = vec![
            Message::user("do it"),
            Message::assistant_tool_calls(
                "".into(),
                vec![mortenx_core::ToolCall::new(
                    "c1",
                    "list_dir",
                    serde_json::json!({}),
                )],
            ),
            Message::tool_result("c1", "list_dir", "a.txt"),
            Message::assistant("done"),
        ];
        // keep_last=1 would start at Tool; algorithm should back up to include assistant call
        let r = compact_messages(&msgs, 1, 1, 4000);
        if r.compacted {
            let first_non_system_and_summary =
                r.messages.iter().find(|m| m.role != Role::System).unwrap();
            assert_ne!(first_non_system_and_summary.role, Role::Tool);
        }
    }

    #[test]
    fn summary_respects_char_cap() {
        let mut msgs = vec![Message::system("sys")];
        for i in 0..50 {
            msgs.push(Message::user(format!("message {i} {}", "z".repeat(300))));
        }
        let r = compact_messages(&msgs, 10, 1, 300);
        assert!(r.compacted);
        assert!(r.summary.chars().count() <= 300);
    }
}
