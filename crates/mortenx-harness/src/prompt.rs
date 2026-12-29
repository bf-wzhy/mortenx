use mortenx_core::config::AgentConfig;

/// Default lead-agent system prompt (subset of deer-flow prompt).
pub const DEFAULT_SYSTEM_PROMPT: &str = r#"You are mortenx, a helpful AI agent with access to tools.

Working principles:
- Understand the user's goal, then take concrete actions with tools when useful.
- All file operations happen inside a workspace sandbox. Use workspace-relative paths.
- Prefer reading before writing or editing. Use grep/glob to locate relevant code.
- When you have enough information, give a clear, concise final answer in the user's language.
- If a tool fails, read the error and adjust your approach rather than repeating the same call.
- Never claim you performed an action you did not perform.
- When plan mode is enabled, keep the todo list updated with actionable items."#;

/// Build the system prompt from agent config and dynamic sections (skills/memory/project).
pub fn build_system_prompt(config: &AgentConfig, dynamic_sections: &[String]) -> String {
    let mut prompt = config
        .system_prompt
        .clone()
        .unwrap_or_else(|| DEFAULT_SYSTEM_PROMPT.to_string());
    if config.plan_mode {
        prompt.push_str("\n\nPlan mode is enabled. Use the `todo` tool to track multi-step work.");
    }
    for section in dynamic_sections {
        let trimmed = section.trim();
        if trimmed.is_empty() {
            continue;
        }
        prompt.push_str("\n\n");
        prompt.push_str(trimmed);
    }
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_prompt_and_sections() {
        let cfg = AgentConfig {
            plan_mode: true,
            ..Default::default()
        };
        let prompt = build_system_prompt(&cfg, &["## Memory\n- likes rust".into(), "  ".into()]);
        assert!(prompt.contains("mortenx"));
        assert!(prompt.contains("todo"));
        assert!(prompt.contains("likes rust"));
    }

    #[test]
    fn custom_prompt_overrides_default() {
        let cfg = AgentConfig {
            system_prompt: Some("custom".into()),
            ..Default::default()
        };
        let prompt = build_system_prompt(&cfg, &[]);
        assert_eq!(prompt, "custom");
    }
}
