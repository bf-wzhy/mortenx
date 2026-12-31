use super::*;

thread_local! {
    static SELECTABLE_TEXT_SEQ: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn reset_selectable_text_ids() {
    SELECTABLE_TEXT_SEQ.with(|seq| seq.set(0));
}

/// Render text as a selectable run in the window-wide text selection layer so
/// it can be copied with the mouse and Cmd/Ctrl+C anywhere in the app.
pub(super) fn st(text: impl Into<SharedString>) -> SelectableText {
    let seq = SELECTABLE_TEXT_SEQ.with(|seq| {
        let current = seq.get();
        seq.set(current + 1);
        current
    });
    SelectableText::new(("mortenx-text", seq), text).in_paint_order()
}

pub(super) fn is_default_title(title: &str) -> bool {
    title == "New Conversation" || title == "新对话"
}

pub(super) fn display_agent_name(agent: &AgentItem, tr: &Messages) -> String {
    if agent.is_builtin {
        tr.builtin_agent_name.to_string()
    } else {
        agent.name.clone()
    }
}

pub(super) fn display_agent_desc(agent: &AgentItem, tr: &Messages) -> String {
    if agent.is_builtin {
        tr.builtin_agent_desc.to_string()
    } else {
        agent.description.clone()
    }
}

pub(super) fn display_thread_title(title: &str, tr: &Messages) -> String {
    if title.trim().is_empty() || is_default_title(title) {
        tr.new_conversation.to_string()
    } else {
        title.to_string()
    }
}

pub(super) fn status_text(tr: &Messages, status: &str) -> &'static str {
    match status {
        "idle" => tr.status_idle,
        "pending" => tr.status_pending,
        "starting" => tr.status_starting,
        "running" => tr.status_running,
        "cancelling" => tr.status_cancelling,
        "success" => tr.status_success,
        "error" => tr.status_error,
        "cancelled" => tr.status_cancelled,
        "interrupted" => tr.status_interrupted,
        _ => tr.status_idle,
    }
}

pub(super) fn localize_activity(tr: &Messages, entry: &ActivityEntry) -> (String, String) {
    match entry.kind.as_str() {
        "run" => (
            tr.activity_run_started.to_string(),
            tf(tr.model_prefix, &[&entry.detail]),
        ),
        "finished" => {
            let status = status_text(tr, &entry.title);
            let title = format!("{} · {}", tr.activity_run_finished, status);
            let detail = if entry.detail.is_empty() {
                String::new()
            } else if entry.is_error || entry.title == "error" {
                entry.detail.clone()
            } else {
                tf(tr.stop_reason_prefix, &[&entry.detail])
            };
            (title, detail)
        }
        "tools" => (
            tr.activity_tools_executed.to_string(),
            tr.activity_tool_results_updated.to_string(),
        ),
        "context" => (
            tr.activity_context_compacted.to_string(),
            tf(tr.activity_context_detail, &[&entry.detail]),
        ),
        "tool_start" => (
            tf(tr.activity_tool_started_title, &[&entry.title]),
            entry.detail.clone(),
        ),
        "tool" => (
            tf(tr.activity_tool_title, &[&entry.title]),
            entry.detail.clone(),
        ),
        "tool_error" => (
            tf(tr.activity_tool_error_title, &[&entry.title]),
            entry.detail.clone(),
        ),
        "approval" => (
            tr.activity_approval.to_string(),
            if entry.title.is_empty() {
                String::new()
            } else {
                tf(tr.approval_tool, &[&entry.title])
            },
        ),
        "mcp" => (tr.activity_mcp.to_string(), entry.detail.clone()),
        "message" => (tr.activity_message.to_string(), entry.detail.clone()),
        "delta" => (tr.activity_message_delta.to_string(), entry.detail.clone()),
        "error" => (
            if entry.title == "RunError" {
                tr.run_error_title.to_string()
            } else {
                entry.title.clone()
            },
            entry.detail.clone(),
        ),
        _ => (entry.title.clone(), entry.detail.clone()),
    }
}

/// Apply the app theme mode plus the mortenx silver-gray palette overrides.
///
/// gpui-component's built-in dark theme is near-black; mortenx uses a lighter
/// silver-gray dark palette and a bright silver-white light palette. The
/// overrides are re-applied after every `Theme::change` because loading a
/// registered theme resets colors to the built-in defaults.
pub fn apply_theme(mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
    Theme::change(mode, window, cx);
    let dark = matches!(mode, ThemeMode::Dark);
    Theme::update(cx, |theme| {
        // Generous rounded rectangles for cards and controls.
        theme.radius = px(10.);
        theme.radius_lg = px(16.);
        let c = &mut theme.colors;
        if dark {
            // Lighter silver-gray dark mode (not black): slightly darker app
            // background with lighter card surfaces floating on top.
            let background = rgb(0x2A2F37).into();
            let sidebar = rgb(0x3B424F).into();
            let surface = rgb(0x4A5464).into();
            let surface_hover = rgb(0x596476).into();
            let border = rgb(0x667389).into();
            let fg = rgb(0xF5F8FC).into();
            let fg_muted = rgb(0xD4DCE7).into();
            c.background = background;
            c.foreground = fg;
            c.border = border;
            c.sidebar = sidebar;
            c.sidebar_border = border;
            c.sidebar_foreground = rgb(0xE8EDF4).into();
            c.sidebar_accent = surface_hover;
            c.sidebar_accent_foreground = rgb(0xFFFFFF).into();
            c.sidebar_primary = rgb(0x8FB6FF).into();
            c.sidebar_primary_foreground = rgb(0x162033).into();
            c.primary = rgb(0x7FA9F7).into();
            c.primary_hover = rgb(0x95B9FF).into();
            c.primary_active = rgb(0x6B96E8).into();
            c.primary_foreground = rgb(0x111A28).into();
            c.secondary = surface_hover;
            c.secondary_hover = rgb(0x667386).into();
            c.secondary_active = rgb(0x748197).into();
            c.secondary_foreground = fg;
            c.muted = rgb(0x565F6E).into();
            c.muted_foreground = fg_muted;
            c.accent = rgb(0x50617E).into();
            c.accent_foreground = rgb(0xEEF4FF).into();
            c.list = surface;
            c.list_hover = surface_hover;
            c.list_active = rgb(0x50617E).into();
            c.list_active_border = rgb(0x90B4EA).into();
            c.list_even = rgb(0x4E5868).into();
            c.list_head = rgb(0x525D6E).into();
            c.input = rgb(0x738095).into();
            c.popover = surface;
            c.popover_foreground = fg;
            c.group_box = rgb(0x48505D).into();
            c.group_box_foreground = fg;
            c.ring = rgb(0x95B9FF).into();
            c.selection = rgb(0x566E94).into();
            c.caret = fg;
            c.success = rgb(0x6ECFA2).into();
            c.warning = rgb(0xE5BA63).into();
            c.danger = rgb(0xF29393).into();
            c.info = rgb(0x95B9FF).into();
            c.link = rgb(0xA5C8FF).into();
            c.link_hover = rgb(0xBED8FF).into();
            c.link_active = rgb(0x8DB4F2).into();
            c.button = surface_hover;
            c.button_hover = rgb(0x697689).into();
            c.button_active = rgb(0x78859B).into();
            c.button_foreground = fg;
            c.button_primary = c.primary;
            c.button_primary_hover = c.primary_hover;
            c.button_primary_active = c.primary_active;
            c.button_primary_foreground = c.primary_foreground;
            c.button_secondary = c.secondary;
            c.button_secondary_hover = c.secondary_hover;
            c.button_secondary_active = c.secondary_active;
            c.button_secondary_foreground = c.secondary_foreground;
            c.tab_bar = rgb(0x3D4552).into();
            c.tab_active = surface_hover;
            c.tab_active_foreground = rgb(0xFFFFFF).into();
            c.tab_foreground = fg_muted;
            c.title_bar = sidebar;
            c.title_bar_border = border;
            c.status_bar = sidebar;
            c.status_bar_border = border;
            c.table = surface;
            c.table_even = rgb(0x4E5868).into();
            c.table_hover = surface_hover;
            c.table_active = rgb(0x50617E).into();
            c.table_head = rgb(0x525D6E).into();
            c.table_head_foreground = rgb(0xDCE3EC).into();
            c.scrollbar = rgb(0x4F5A6B).into();
            c.scrollbar_thumb = rgb(0x8B98AC).into();
            c.scrollbar_thumb_hover = rgb(0xAEBCD0).into();
            c.switch = rgb(0x748093).into();
            c.switch_thumb = rgb(0xF6F8FB).into();
        } else {
            // Bright silver-white light mode (default): slightly darker app
            // background with bright card surfaces floating on top.
            let background = rgb(0xE6EAF0).into();
            let sidebar = rgb(0xF7F9FB).into();
            let surface = rgb(0xFFFFFF).into();
            let surface_soft = rgb(0xF0F3F7).into();
            let surface_hover = rgb(0xE7ECF3).into();
            let border = rgb(0xD3DAE3).into();
            let fg = rgb(0x1F2933).into();
            let fg_muted = rgb(0x5E6A79).into();
            c.background = background;
            c.foreground = fg;
            c.border = border;
            c.sidebar = sidebar;
            c.sidebar_border = border;
            c.sidebar_foreground = rgb(0x2A3441).into();
            c.sidebar_accent = rgb(0xDCE4EE).into();
            c.sidebar_accent_foreground = rgb(0x111A24).into();
            c.sidebar_primary = rgb(0x3D6FD6).into();
            c.sidebar_primary_foreground = rgb(0xFFFFFF).into();
            c.primary = rgb(0x3D6FD6).into();
            c.primary_hover = rgb(0x4F80E6).into();
            c.primary_active = rgb(0x315CB8).into();
            c.primary_foreground = rgb(0xFFFFFF).into();
            c.secondary = rgb(0xE3E8EF).into();
            c.secondary_hover = rgb(0xD8DFE8).into();
            c.secondary_active = rgb(0xCCD5E0).into();
            c.secondary_foreground = rgb(0x24303D).into();
            c.muted = rgb(0xE6EAF0).into();
            c.muted_foreground = fg_muted;
            c.accent = rgb(0xDDE7F6).into();
            c.accent_foreground = rgb(0x1D3A66).into();
            c.list = surface;
            c.list_hover = surface_hover;
            c.list_active = rgb(0xDCE8F7).into();
            c.list_active_border = rgb(0x93B1DB).into();
            c.list_even = rgb(0xF8FAFC).into();
            c.list_head = surface_soft;
            c.input = rgb(0xCCD4DE).into();
            c.popover = surface;
            c.popover_foreground = fg;
            c.group_box = surface_soft;
            c.group_box_foreground = fg;
            c.ring = rgb(0x4F80E6).into();
            c.selection = rgb(0xD1E1F7).into();
            c.caret = fg;
            c.success = rgb(0x2E9E6B).into();
            c.warning = rgb(0xC58B1B).into();
            c.danger = rgb(0xC94A4A).into();
            c.info = rgb(0x3D6FD6).into();
            c.link = rgb(0x2F62C4).into();
            c.link_hover = rgb(0x4F80E6).into();
            c.link_active = rgb(0x244FA6).into();
            c.button = rgb(0xE6EBF1).into();
            c.button_hover = rgb(0xDCE3EB).into();
            c.button_active = rgb(0xCFD8E3).into();
            c.button_foreground = fg;
            c.button_primary = c.primary;
            c.button_primary_hover = c.primary_hover;
            c.button_primary_active = c.primary_active;
            c.button_primary_foreground = c.primary_foreground;
            c.button_secondary = c.secondary;
            c.button_secondary_hover = c.secondary_hover;
            c.button_secondary_active = c.secondary_active;
            c.button_secondary_foreground = c.secondary_foreground;
            c.tab_bar = rgb(0xE8ECF1).into();
            c.tab_active = surface;
            c.tab_active_foreground = fg;
            c.tab_foreground = fg_muted;
            c.title_bar = sidebar;
            c.title_bar_border = border;
            c.status_bar = sidebar;
            c.status_bar_border = border;
            c.table = surface;
            c.table_even = rgb(0xF7F9FB).into();
            c.table_hover = rgb(0xEDF1F6).into();
            c.table_active = rgb(0xDCE8F7).into();
            c.table_head = surface_soft;
            c.table_head_foreground = rgb(0x2A3441).into();
            c.scrollbar = rgb(0xD5DBE3).into();
            c.scrollbar_thumb = rgb(0xB4BECA).into();
            c.scrollbar_thumb_hover = rgb(0x96A3B2).into();
            c.switch = rgb(0xC3CCD8).into();
            c.switch_thumb = rgb(0xFFFFFF).into();
        }
    });
}

pub(super) fn single_line_preview(content: &str) -> String {
    content.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn context_preview_needs_expand(content: &str) -> bool {
    if content.contains('\n') || content.contains('\r') {
        return true;
    }
    let units: f32 = content
        .chars()
        .map(|ch| if ch.is_ascii() { 0.5 } else { 1.0 })
        .sum();
    units > CONTEXT_MESSAGE_COLLAPSED_UNITS
}

pub(super) fn truncate_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max).collect();
        format!("{truncated}…")
    }
}

pub(super) fn mcp_group_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "mcp".to_string()
    } else if trimmed.to_ascii_lowercase().ends_with("mcp") {
        trimmed.to_string()
    } else {
        format!("{trimmed} mcp")
    }
}

pub(super) fn sort_activity_desc(entries: &mut [ActivityEntry]) {
    entries.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.seq.cmp(&a.seq))
    });
}

pub(super) fn short_time(ts: &str) -> String {
    let t = ts.replace('T', " ");
    t.chars().take(16).collect()
}

pub(super) fn format_size(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    }
}
