//! Lightweight Chinese / English localization for the desktop UI.

use std::path::Path;

use serde_json::Value;

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    ZhCn,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::ZhCn => "zh-CN",
            Lang::En => "en-US",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::ZhCn => "中文",
            Lang::En => "English",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Lang::ZhCn => "中",
            Lang::En => "EN",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Lang::ZhCn => Lang::En,
            Lang::En => Lang::ZhCn,
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        let normalized = code.trim().to_ascii_lowercase().replace('_', "-");
        if normalized.starts_with("zh") {
            Some(Lang::ZhCn)
        } else if normalized.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }

    /// Detect language from environment; defaults to Chinese.
    pub fn detect() -> Self {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(val) = std::env::var(key) {
                if let Some(lang) = Lang::from_code(&val) {
                    return lang;
                }
            }
        }
        Lang::ZhCn
    }
}

/// All user-facing UI strings. Having a field-typed struct means both language
/// tables must define the same keys (the compiler catches missing entries).
#[derive(Debug, Clone, Copy)]
pub struct Messages {
    pub app_tagline: &'static str,
    pub nav_chats: &'static str,
    pub nav_skills: &'static str,
    pub nav_memory: &'static str,
    pub nav_projects: &'static str,
    pub nav_settings: &'static str,
    pub new_chat: &'static str,
    pub new_conversation: &'static str,
    pub search_chats: &'static str,
    pub composer_placeholder: &'static str,
    pub skill_name_placeholder: &'static str,
    pub skill_desc_placeholder: &'static str,
    pub skill_body_placeholder: &'static str,
    pub memory_query_placeholder: &'static str,
    pub memory_input_placeholder: &'static str,
    pub memory_category_placeholder: &'static str,
    pub project_name_placeholder: &'static str,
    pub project_desc_placeholder: &'static str,
    pub project_upload_name_placeholder: &'static str,
    pub project_upload_content_placeholder: &'static str,
    pub no_conversations: &'static str,
    pub no_matching_conversations: &'static str,
    pub working: &'static str,
    pub delete_chat: &'static str,
    pub move_to_project: &'static str,
    pub no_project: &'static str,
    pub project_current_badge: &'static str,
    pub sidebar_desc_skills: &'static str,
    pub sidebar_desc_memory: &'static str,
    pub sidebar_desc_projects: &'static str,
    pub sidebar_desc_settings: &'static str,
    pub agent_running: &'static str,
    pub ready: &'static str,
    pub switch_to_light: &'static str,
    pub switch_to_dark: &'static str,
    pub switch_language: &'static str,
    pub language: &'static str,
    pub light_theme: &'static str,
    pub dark_theme: &'static str,

    pub empty_response: &'static str,
    pub tool_call: &'static str,
    pub tool_error: &'static str,
    pub tool_result: &'static str,
    pub suggestion_1: &'static str,
    pub suggestion_2: &'static str,
    pub suggestion_3: &'static str,
    pub welcome_title: &'static str,
    pub welcome_subtitle: &'static str,
    pub model: &'static str,
    pub model_switcher_tooltip: &'static str,
    pub hide_panel: &'static str,
    pub show_panel: &'static str,
    pub working_indicator: &'static str,
    pub composer_hint: &'static str,
    pub tokens_usage: &'static str,
    pub stop: &'static str,
    pub send: &'static str,
    pub activity: &'static str,
    pub files_count: &'static str,
    pub refresh_files: &'static str,
    pub current_run: &'static str,
    pub input: &'static str,
    pub output: &'static str,
    pub total: &'static str,
    pub plan: &'static str,
    pub timeline_count: &'static str,
    pub run_activity_empty: &'static str,
    pub no_files: &'static str,
    pub loading_preview: &'static str,
    pub status_idle: &'static str,
    pub status_pending: &'static str,
    pub status_starting: &'static str,
    pub status_running: &'static str,
    pub status_cancelling: &'static str,
    pub status_success: &'static str,
    pub status_error: &'static str,
    pub status_cancelled: &'static str,
    pub status_interrupted: &'static str,
    pub run_failed: &'static str,
    pub run_error_title: &'static str,
    pub running_elapsed: &'static str,
    pub working_elapsed: &'static str,

    pub activity_run_started: &'static str,
    pub activity_run_finished: &'static str,
    pub activity_tools_executed: &'static str,
    pub activity_tool_results_updated: &'static str,
    pub activity_context_compacted: &'static str,
    pub activity_context_detail: &'static str,
    pub activity_mcp: &'static str,
    pub activity_approval: &'static str,
    pub activity_tool_title: &'static str,
    pub activity_tool_started_title: &'static str,
    pub activity_tool_error_title: &'static str,
    pub approval_tool: &'static str,
    pub stop_reason_prefix: &'static str,
    pub status_prefix: &'static str,
    pub model_prefix: &'static str,

    pub skills_title: &'static str,
    pub skills_subtitle: &'static str,
    pub refresh_skills: &'static str,
    pub new_skill: &'static str,
    pub create_skill: &'static str,
    pub cancel: &'static str,
    pub create: &'static str,
    pub no_skills: &'static str,
    pub no_skills_detail: &'static str,
    pub all_tools: &'static str,
    pub no_description: &'static str,
    pub allowed_tools: &'static str,
    pub delete_skill: &'static str,
    pub skill_required: &'static str,
    pub skill_detail_title: &'static str,

    pub memory_title: &'static str,
    pub memory_subtitle: &'static str,
    pub refresh_memories: &'static str,
    pub add_memory: &'static str,
    pub add: &'static str,
    pub no_memories: &'static str,
    pub no_memories_detail: &'static str,
    pub delete_memory: &'static str,

    pub projects_title: &'static str,
    pub projects_subtitle: &'static str,
    pub refresh_projects: &'static str,
    pub new_project: &'static str,
    pub no_projects: &'static str,
    pub no_projects_detail: &'static str,
    pub project_active: &'static str,
    pub project_archived: &'static str,
    pub project_trashed: &'static str,
    pub updated_at: &'static str,
    pub archive: &'static str,
    pub unarchive: &'static str,
    pub move_to_trash: &'static str,
    pub restore: &'static str,
    pub project_required: &'static str,
    pub project_shared_files: &'static str,
    pub project_no_shared_files: &'static str,
    pub project_upload: &'static str,
    pub project_threads: &'static str,
    pub project_add_thread: &'static str,
    pub project_remove_thread: &'static str,
    pub project_select_hint: &'static str,

    pub nav_search: &'static str,
    pub nav_tasks: &'static str,
    pub nav_stats: &'static str,
    pub sidebar_desc_search: &'static str,
    pub sidebar_desc_tasks: &'static str,
    pub sidebar_desc_stats: &'static str,
    pub thread_actions: &'static str,
    pub rename_chat: &'static str,
    pub rename_title: &'static str,
    pub thread_title_placeholder: &'static str,
    pub thread_title_required: &'static str,
    pub save: &'static str,
    pub fork_chat: &'static str,
    pub fork_title: &'static str,
    pub fork_title_placeholder: &'static str,
    pub fork_max_messages: &'static str,
    pub fork_max_placeholder: &'static str,
    pub export_chat: &'static str,
    pub export_title: &'static str,
    pub export_path: &'static str,
    pub export_path_placeholder: &'static str,
    pub export_format: &'static str,
    pub export_markdown: &'static str,
    pub export_json: &'static str,
    pub exported_to: &'static str,
    pub forked_to: &'static str,
    pub renamed_to: &'static str,
    pub thread_required: &'static str,
    pub fork_max_invalid: &'static str,
    pub export_path_required: &'static str,
    pub search_title: &'static str,
    pub search_subtitle: &'static str,
    pub search_global_placeholder: &'static str,
    pub search_empty: &'static str,
    pub search_empty_detail: &'static str,
    pub search_result_count: &'static str,
    pub search_matched_title: &'static str,
    pub search_matched_message: &'static str,
    pub stats_title: &'static str,
    pub stats_subtitle: &'static str,
    pub refresh_stats: &'static str,
    pub stat_threads: &'static str,
    pub stat_runs: &'static str,
    pub stat_active_runs: &'static str,
    pub stat_tokens: &'static str,
    pub stat_events: &'static str,
    pub stat_checkpoints: &'static str,
    pub stat_projects: &'static str,
    pub stat_tasks: &'static str,
    pub stat_by_status: &'static str,
    pub stat_models: &'static str,
    pub stat_model: &'static str,
    pub stat_runs_col: &'static str,
    pub stat_input_col: &'static str,
    pub stat_output_col: &'static str,
    pub stat_total_col: &'static str,
    pub stat_no_models: &'static str,
    pub tasks_title: &'static str,
    pub tasks_subtitle: &'static str,
    pub refresh_tasks: &'static str,
    pub new_task: &'static str,
    pub create_task: &'static str,
    pub no_tasks: &'static str,
    pub no_tasks_detail: &'static str,
    pub task_name_placeholder: &'static str,
    pub task_schedule_placeholder: &'static str,
    pub task_prompt_placeholder: &'static str,
    pub task_model_placeholder: &'static str,
    pub task_enabled: &'static str,
    pub task_paused: &'static str,
    pub task_trigger: &'static str,
    pub task_delete: &'static str,
    pub task_enable: &'static str,
    pub task_disable: &'static str,
    pub task_next_run: &'static str,
    pub task_last_run: &'static str,
    pub task_triggered: &'static str,
    pub task_required: &'static str,
    pub task_never: &'static str,

    pub settings_title: &'static str,
    pub settings_subtitle: &'static str,
    pub models: &'static str,
    pub default_badge: &'static str,
    pub no_models: &'static str,
    pub models_note: &'static str,
    pub provider_default: &'static str,
    pub not_set: &'static str,
    pub configured: &'static str,
    pub model_badge: &'static str,
    pub provider_upstream: &'static str,
    pub base_url: &'static str,
    pub model_caps: &'static str,
    pub project_root: &'static str,
    pub database: &'static str,
    pub storage_backend: &'static str,
    pub default_model: &'static str,
    pub agent: &'static str,
    pub agent_info: &'static str,
    pub plan_mode: &'static str,
    pub shell_tool: &'static str,
    pub shell_enabled: &'static str,
    pub approval_mode: &'static str,
    pub approval_auto: &'static str,
    pub approval_always: &'static str,
    pub approval_never: &'static str,
    pub sandbox: &'static str,
    pub sandbox_value: &'static str,
    pub memory: &'static str,
    pub memory_value: &'static str,
    pub skills: &'static str,
    pub skills_dirs: &'static str,
    pub subagents: &'static str,
    pub subagents_value: &'static str,
    pub summarization: &'static str,
    pub summarization_value: &'static str,
    pub token_budget: &'static str,
    pub token_budget_value: &'static str,
    pub theme: &'static str,
    pub theme_dark: &'static str,
    pub theme_light: &'static str,
    pub upstream_note: &'static str,
    pub upstream_note_value: &'static str,
    pub runtime: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub enabled: &'static str,
    pub disabled: &'static str,
    pub startup_hint: &'static str,
}

static EN: Messages = Messages {
    app_tagline: "agent desktop",
    nav_chats: "Chats",
    nav_skills: "Skills",
    nav_memory: "Memory",
    nav_projects: "Projects",
    nav_settings: "Settings",
    new_chat: "New Chat",
    new_conversation: "New Conversation",
    search_chats: "Search chats…",
    composer_placeholder: "Message mortenx…  (Enter to send, Shift+Enter for newline)",
    skill_name_placeholder: "skill-name",
    skill_desc_placeholder: "Short description",
    skill_body_placeholder: "Skill instructions (Markdown)…",
    memory_query_placeholder: "Search memories…",
    memory_input_placeholder: "Add a memory note…",
    memory_category_placeholder: "category",
    project_name_placeholder: "Project name",
    project_desc_placeholder: "Description",
    project_upload_name_placeholder: "Shared file name",
    project_upload_content_placeholder: "Shared file content",
    no_conversations: "No conversations yet",
    no_matching_conversations: "No matching conversations",
    working: "working",
    delete_chat: "Delete chat",
    move_to_project: "Move to project",
    no_project: "No project",
    project_current_badge: "current",
    sidebar_desc_skills: "Extend mortenx with reusable SKILL.md workflows.",
    sidebar_desc_memory: "Long-term notes injected into future conversations.",
    sidebar_desc_projects: "Group threads and documents around a workspace.",
    sidebar_desc_settings: "Models, tools, sandbox and runtime configuration.",
    agent_running: "Agent running",
    ready: "Ready",
    switch_to_light: "Switch to light theme",
    switch_to_dark: "Switch to dark theme",
    switch_language: "Switch language (中文 / English)",
    language: "Language",
    light_theme: "Light theme",
    dark_theme: "Dark theme",

    empty_response: "(empty response)",
    tool_call: "Tool call · {}",
    tool_error: "Tool error · {}",
    tool_result: "Tool result · {}",
    suggestion_1: "Introduce yourself and list your capabilities",
    suggestion_2: "Write a Rust function that reverses a string",
    suggestion_3: "Plan a small research task and track it with todo",
    welcome_title: "How can I help you today?",
    welcome_subtitle: "Local agent harness · workspace sandbox · skills, memory, subagents & MCP",
    model: "Model",
    model_switcher_tooltip: "Select a configured model (local name · upstream model)",
    hide_panel: "Hide activity & files",
    show_panel: "Show activity & files",
    working_indicator: "mortenx is working…",
    composer_hint: "Enter to send · Shift+Enter for newline",
    tokens_usage: "tokens: {} in / {} out",
    stop: "Stop",
    send: "Send",
    activity: "Activity",
    files_count: "Files ({})",
    refresh_files: "Refresh files",
    current_run: "CURRENT RUN",
    input: "INPUT",
    output: "OUTPUT",
    total: "TOTAL",
    plan: "PLAN",
    timeline_count: "TIMELINE ({})",
    run_activity_empty: "Run activity will appear here",
    no_files: "No files in this thread workspace yet",
    loading_preview: "Loading preview…",
    status_idle: "Idle",
    status_pending: "Queued",
    status_starting: "Starting",
    status_running: "Running",
    status_cancelling: "Cancelling",
    status_success: "Done",
    status_error: "Error",
    status_cancelled: "Cancelled",
    status_interrupted: "Interrupted",
    run_failed: "Run failed.",
    run_error_title: "Run error",
    running_elapsed: "{} · {}s",
    working_elapsed: "working · {}",

    activity_run_started: "Run started",
    activity_run_finished: "Run finished",
    activity_tools_executed: "Tools executed",
    activity_tool_results_updated: "Tool results updated",
    activity_context_compacted: "Context compacted",
    activity_context_detail: "{} earlier messages summarized",
    activity_mcp: "MCP tools attached",
    activity_approval: "Approval requested",
    activity_tool_title: "Tool · {}",
    activity_tool_started_title: "Tool running · {}",
    activity_tool_error_title: "Tool error · {}",
    approval_tool: "Tool: {}",
    stop_reason_prefix: "stop_reason: {}",
    status_prefix: "status: {}",
    model_prefix: "Model: {}",

    skills_title: "Skills",
    skills_subtitle: "Reusable SKILL.md workflows — activate with /skill-name in a chat",
    refresh_skills: "Refresh skills",
    new_skill: "New Skill",
    create_skill: "Create skill",
    cancel: "Cancel",
    create: "Create",
    no_skills: "No skills yet",
    no_skills_detail: "Create a skill or drop a SKILL.md into the skills/ directory.",
    all_tools: "all tools",
    no_description: "No description",
    allowed_tools: "Allowed tools: {}",
    delete_skill: "Delete skill",
    skill_required: "skill name is required",
    skill_detail_title: "Skill · {}",

    memory_title: "Memory",
    memory_subtitle: "Long-term notes stored locally and injected into future conversations",
    refresh_memories: "Refresh memories",
    add_memory: "Add memory",
    add: "Add",
    no_memories: "No memories",
    no_memories_detail: "Ask the agent to remember something, or add a note above.",
    delete_memory: "Delete memory",

    projects_title: "Projects",
    projects_subtitle: "Group threads and documents around a workspace",
    refresh_projects: "Refresh projects",
    new_project: "New project",
    no_projects: "No projects yet",
    no_projects_detail: "Create a project to organize related conversations and documents.",
    project_active: "active",
    project_archived: "archived",
    project_trashed: "trashed",
    updated_at: "Updated {}",
    archive: "Archive",
    unarchive: "Unarchive",
    move_to_trash: "Move to trash",
    restore: "Restore",
    project_required: "project name is required",
    project_shared_files: "Shared data area",
    project_no_shared_files: "No shared files yet",
    project_upload: "Upload",
    project_threads: "Project conversations",
    project_add_thread: "Add",
    project_remove_thread: "Remove",
    project_select_hint: "Select a project to manage its conversations and shared files",

    nav_search: "Search",
    nav_tasks: "Tasks",
    nav_stats: "Stats",
    sidebar_desc_search: "Search thread titles and message content across the workspace.",
    sidebar_desc_tasks: "Create, trigger and manage scheduled tasks.",
    sidebar_desc_stats: "Workspace usage, runs, tokens and model distribution.",
    thread_actions: "Thread actions",
    rename_chat: "Rename",
    rename_title: "Rename chat",
    thread_title_placeholder: "Chat title",
    thread_title_required: "Chat title must not be empty",
    save: "Save",
    fork_chat: "Fork",
    fork_title: "Fork chat",
    fork_title_placeholder: "New thread title (optional)",
    fork_max_messages: "Max messages",
    fork_max_placeholder: "Keep all messages by default",
    export_chat: "Export",
    export_title: "Export chat",
    export_path: "Output path",
    export_path_placeholder: "exports/thread.md",
    export_format: "Format",
    export_markdown: "Markdown",
    export_json: "JSON",
    exported_to: "Exported to {}",
    forked_to: "Forked to {} ({} messages)",
    renamed_to: "Renamed to {}",
    thread_required: "Open a chat first",
    fork_max_invalid: "max messages must be a positive integer",
    export_path_required: "export path is required",
    search_title: "Search",
    search_subtitle: "Search thread titles and message content across all conversations",
    search_global_placeholder: "Search titles and messages…",
    search_empty: "Search conversations",
    search_empty_detail: "Type a keyword to search thread titles and message content.",
    search_result_count: "{} result(s) for \"{}\"",
    search_matched_title: "title",
    search_matched_message: "message",
    stats_title: "Workspace stats",
    stats_subtitle: "Threads, runs, token usage and model distribution",
    refresh_stats: "Refresh stats",
    stat_threads: "Threads",
    stat_runs: "Runs",
    stat_active_runs: "Active runs",
    stat_tokens: "Tokens",
    stat_events: "Events",
    stat_checkpoints: "Checkpoints",
    stat_projects: "Projects",
    stat_tasks: "Scheduled tasks",
    stat_by_status: "Runs by status",
    stat_models: "Model usage",
    stat_model: "Model",
    stat_runs_col: "Runs",
    stat_input_col: "Input",
    stat_output_col: "Output",
    stat_total_col: "Total",
    stat_no_models: "No model usage yet",
    tasks_title: "Scheduled tasks",
    tasks_subtitle: "Run prompts on a schedule (e.g. every 60s, @hourly, @daily)",
    refresh_tasks: "Refresh tasks",
    new_task: "New task",
    create_task: "Create task",
    no_tasks: "No scheduled tasks",
    no_tasks_detail: "Create a task to run a prompt automatically or trigger it manually.",
    task_name_placeholder: "Task name",
    task_schedule_placeholder: "Schedule (e.g. every 60s, @daily)",
    task_prompt_placeholder: "Prompt to run…",
    task_model_placeholder: "Model (optional, defaults to configured model)",
    task_enabled: "enabled",
    task_paused: "paused",
    task_trigger: "Trigger now",
    task_delete: "Delete task",
    task_enable: "Enable",
    task_disable: "Disable",
    task_next_run: "next run: {}",
    task_last_run: "last run: {} · {}",
    task_triggered: "Triggered task: run {} on thread {}",
    task_required: "task name and schedule are required",
    task_never: "never",

    settings_title: "Settings",
    settings_subtitle: "Runtime, model providers, tools and sandbox configuration",
    models: "Models",
    default_badge: "default",
    no_models: "No models configured",
    models_note: "Note: `models[].name` is the local display/selection name. Upstream requests send `models[].model`.",
    provider_default: "(provider default)",
    not_set: "not set",
    configured: "configured",
    model_badge: "name: {}",
    provider_upstream: "provider: {} · upstream model: {}",
    base_url: "base_url: {}",
    model_caps: "tools: {} · vision: {} · thinking: {} · key: {}",
    project_root: "Project root",
    database: "Database",
    storage_backend: "Storage backend",
    default_model: "Default model",
    agent: "Agent",
    agent_info: "{} · max_turns {}",
    plan_mode: "Plan mode",
    shell_tool: "Shell tool",
    shell_enabled: "enabled · timeout {}s",
    approval_mode: "Approval mode",
    approval_auto: "auto",
    approval_always: "always",
    approval_never: "never",
    sandbox: "Sandbox",
    sandbox_value: "{} (allow symlinks: {})",
    memory: "Memory",
    memory_value: "enabled · {} · max {}",
    skills: "Skills",
    skills_dirs: "dirs: {}",
    subagents: "Subagents",
    subagents_value: "enabled · max_concurrent {}",
    summarization: "Summarization",
    summarization_value: "max_context_tokens {}",
    token_budget: "Token budget",
    token_budget_value: "max_tokens {}",
    theme: "Theme",
    theme_dark: "dark",
    theme_light: "light",
    upstream_note: "Upstream note",
    upstream_note_value: "model field is sent to cloud API; name is local",
    runtime: "Runtime",
    yes: "yes",
    no: "no",
    enabled: "enabled",
    disabled: "disabled",
    startup_hint: "mortenx desktop starting — root: {} (close the window to quit)",
};

static ZH_CN: Messages = Messages {
    app_tagline: "智能体桌面端",
    nav_chats: "对话",
    nav_skills: "技能",
    nav_memory: "记忆",
    nav_projects: "项目",
    nav_settings: "设置",
    new_chat: "新建对话",
    new_conversation: "新对话",
    search_chats: "搜索对话…",
    composer_placeholder: "给 mortenx 发消息…（Enter 发送，Shift+Enter 换行）",
    skill_name_placeholder: "技能名称",
    skill_desc_placeholder: "简短描述",
    skill_body_placeholder: "技能说明（Markdown）…",
    memory_query_placeholder: "搜索记忆…",
    memory_input_placeholder: "添加一条记忆…",
    memory_category_placeholder: "分类",
    project_name_placeholder: "项目名称",
    project_desc_placeholder: "描述",
    project_upload_name_placeholder: "公共文件名",
    project_upload_content_placeholder: "公共文件内容",
    no_conversations: "暂无对话",
    no_matching_conversations: "没有匹配的对话",
    working: "运行中",
    delete_chat: "删除对话",
    move_to_project: "移入项目",
    no_project: "未加入项目",
    project_current_badge: "当前",
    sidebar_desc_skills: "使用可复用的 SKILL.md 工作流扩展 mortenx。",
    sidebar_desc_memory: "长期记忆，会在后续对话中自动注入。",
    sidebar_desc_projects: "围绕工作区组织对话与文档。",
    sidebar_desc_settings: "模型、工具、沙箱与运行时配置。",
    agent_running: "智能体运行中",
    ready: "就绪",
    switch_to_light: "切换到亮色主题",
    switch_to_dark: "切换到暗色主题",
    switch_language: "切换语言（中文 / English）",
    language: "语言",
    light_theme: "亮色主题",
    dark_theme: "暗色主题",

    empty_response: "（空响应）",
    tool_call: "工具调用 · {}",
    tool_error: "工具错误 · {}",
    tool_result: "工具结果 · {}",
    suggestion_1: "介绍一下你自己以及你的能力",
    suggestion_2: "用 Rust 写一个反转字符串的函数",
    suggestion_3: "规划一个小型研究任务并用 todo 跟踪",
    welcome_title: "今天有什么可以帮你？",
    welcome_subtitle: "本地智能体框架 · 工作区沙箱 · 技能、记忆、子智能体与 MCP",
    model: "模型",
    model_switcher_tooltip: "选择已配置模型（本地名称 · 上游模型）",
    hide_panel: "隐藏活动与文件面板",
    show_panel: "显示活动与文件面板",
    working_indicator: "mortenx 正在处理…",
    composer_hint: "Enter 发送 · Shift+Enter 换行",
    tokens_usage: "Token：输入 {} / 输出 {}",
    stop: "停止",
    send: "发送",
    activity: "活动",
    files_count: "文件 ({})",
    refresh_files: "刷新文件",
    current_run: "当前运行",
    input: "输入",
    output: "输出",
    total: "总计",
    plan: "计划",
    timeline_count: "时间线 ({})",
    run_activity_empty: "运行活动会显示在这里",
    no_files: "当前线程工作区暂无文件",
    loading_preview: "正在加载预览…",
    status_idle: "空闲",
    status_pending: "排队中",
    status_starting: "启动中",
    status_running: "运行中",
    status_cancelling: "取消中",
    status_success: "已完成",
    status_error: "错误",
    status_cancelled: "已取消",
    status_interrupted: "已中断",
    run_failed: "运行失败。",
    run_error_title: "运行错误",
    running_elapsed: "{} · {} 秒",
    working_elapsed: "运行中 · {}",

    activity_run_started: "运行开始",
    activity_run_finished: "运行结束",
    activity_tools_executed: "工具执行完成",
    activity_tool_results_updated: "工具结果已更新",
    activity_context_compacted: "上下文已压缩",
    activity_context_detail: "已摘要 {} 条较早消息",
    activity_mcp: "已挂载 MCP 工具",
    activity_approval: "等待审批",
    activity_tool_title: "工具 · {}",
    activity_tool_started_title: "工具执行中 · {}",
    activity_tool_error_title: "工具错误 · {}",
    approval_tool: "工具：{}",
    stop_reason_prefix: "停止原因：{}",
    status_prefix: "状态：{}",
    model_prefix: "模型：{}",

    skills_title: "技能",
    skills_subtitle: "可复用的 SKILL.md 工作流 — 在对话中使用 /skill-name 激活",
    refresh_skills: "刷新技能",
    new_skill: "新建技能",
    create_skill: "创建技能",
    cancel: "取消",
    create: "创建",
    no_skills: "暂无技能",
    no_skills_detail: "创建技能，或将 SKILL.md 放入 skills/ 目录。",
    all_tools: "全部工具",
    no_description: "暂无描述",
    allowed_tools: "允许工具：{}",
    delete_skill: "删除技能",
    skill_required: "请输入技能名称",
    skill_detail_title: "技能 · {}",

    memory_title: "记忆",
    memory_subtitle: "保存在本地的长期记忆，会在后续对话中注入",
    refresh_memories: "刷新记忆",
    add_memory: "添加记忆",
    add: "添加",
    no_memories: "暂无记忆",
    no_memories_detail: "让智能体记住一些内容，或在上方添加一条记忆。",
    delete_memory: "删除记忆",

    projects_title: "项目",
    projects_subtitle: "围绕工作区组织对话与文档",
    refresh_projects: "刷新项目",
    new_project: "新建项目",
    no_projects: "暂无项目",
    no_projects_detail: "创建项目来组织相关对话与文档。",
    project_active: "进行中",
    project_archived: "已归档",
    project_trashed: "回收站",
    updated_at: "更新于 {}",
    archive: "归档",
    unarchive: "取消归档",
    move_to_trash: "移入回收站",
    restore: "恢复",
    project_required: "请输入项目名称",
    project_shared_files: "公共数据区域",
    project_no_shared_files: "暂无公共文件",
    project_upload: "上传",
    project_threads: "项目会话",
    project_add_thread: "加入",
    project_remove_thread: "移出",
    project_select_hint: "选择项目以管理其会话与公共文件",

    nav_search: "搜索",
    nav_tasks: "定时任务",
    nav_stats: "统计",
    sidebar_desc_search: "搜索所有会话标题与消息内容。",
    sidebar_desc_tasks: "创建、触发与管理定时任务。",
    sidebar_desc_stats: "工作区用量、运行状态、Token 与模型分布。",
    thread_actions: "会话操作",
    rename_chat: "重命名",
    rename_title: "重命名对话",
    thread_title_placeholder: "对话标题",
    thread_title_required: "对话标题不能为空",
    save: "保存",
    fork_chat: "分叉",
    fork_title: "分叉对话",
    fork_title_placeholder: "新线程标题（可选）",
    fork_max_messages: "最大消息数",
    fork_max_placeholder: "默认保留全部消息",
    export_chat: "导出",
    export_title: "导出对话",
    export_path: "输出路径",
    export_path_placeholder: "exports/thread.md",
    export_format: "格式",
    export_markdown: "Markdown",
    export_json: "JSON",
    exported_to: "已导出到 {}",
    forked_to: "已分叉为 {}（{} 条消息）",
    renamed_to: "已重命名为 {}",
    thread_required: "请先打开一个对话",
    fork_max_invalid: "最大消息数必须是正整数",
    export_path_required: "请输入导出路径",
    search_title: "全局搜索",
    search_subtitle: "搜索所有对话的标题与消息内容",
    search_global_placeholder: "搜索标题与消息内容…",
    search_empty: "搜索对话",
    search_empty_detail: "输入关键词搜索线程标题和消息内容。",
    search_result_count: "找到 {} 条与“{}”相关的结果",
    search_matched_title: "标题",
    search_matched_message: "消息",
    stats_title: "工作区统计",
    stats_subtitle: "线程、运行、Token 用量与模型分布",
    refresh_stats: "刷新统计",
    stat_threads: "线程",
    stat_runs: "运行次数",
    stat_active_runs: "活跃运行",
    stat_tokens: "Token",
    stat_events: "事件",
    stat_checkpoints: "检查点",
    stat_projects: "项目",
    stat_tasks: "定时任务",
    stat_by_status: "运行状态分布",
    stat_models: "模型使用",
    stat_model: "模型",
    stat_runs_col: "次数",
    stat_input_col: "输入",
    stat_output_col: "输出",
    stat_total_col: "总计",
    stat_no_models: "暂无模型使用记录",
    tasks_title: "定时任务",
    tasks_subtitle: "按计划自动执行提示词（例如 every 60s、@hourly、@daily）",
    refresh_tasks: "刷新任务",
    new_task: "新建任务",
    create_task: "创建任务",
    no_tasks: "暂无定时任务",
    no_tasks_detail: "创建任务以自动执行提示词，或手动触发。",
    task_name_placeholder: "任务名称",
    task_schedule_placeholder: "计划表达式（如 every 60s、@daily）",
    task_prompt_placeholder: "要执行的提示词…",
    task_model_placeholder: "模型（可选，默认使用配置的模型）",
    task_enabled: "已启用",
    task_paused: "已暂停",
    task_trigger: "立即触发",
    task_delete: "删除任务",
    task_enable: "启用",
    task_disable: "暂停",
    task_next_run: "下次运行：{}",
    task_last_run: "上次运行：{} · {}",
    task_triggered: "已触发任务：运行 {}（线程 {}）",
    task_required: "请填写任务名称和计划表达式",
    task_never: "从未",

    settings_title: "设置",
    settings_subtitle: "运行时、模型提供方、工具与沙箱配置",
    models: "模型",
    default_badge: "默认",
    no_models: "尚未配置模型",
    models_note:
        "说明：`models[].name` 是本系统的展示/选择名；发送给上游的请求使用 `models[].model`。",
    provider_default: "（提供方默认）",
    not_set: "未设置",
    configured: "已配置",
    model_badge: "配置名：{}",
    provider_upstream: "提供方：{} · 上游模型：{}",
    base_url: "接口地址：{}",
    model_caps: "工具：{} · 视觉：{} · 思考：{} · 密钥：{}",
    project_root: "项目根目录",
    database: "数据库",
    storage_backend: "存储后端",
    default_model: "默认模型",
    agent: "智能体",
    agent_info: "{} · 最大轮数 {}",
    plan_mode: "计划模式",
    shell_tool: "Shell 工具",
    shell_enabled: "已启用 · 超时 {} 秒",
    approval_mode: "审批模式",
    approval_auto: "自动",
    approval_always: "总是审批",
    approval_never: "永不批准",
    sandbox: "沙箱",
    sandbox_value: "{}（允许符号链接：{}）",
    memory: "记忆",
    memory_value: "已启用 · {} · 上限 {}",
    skills: "技能",
    skills_dirs: "目录：{}",
    subagents: "子智能体",
    subagents_value: "已启用 · 最大并发 {}",
    summarization: "上下文摘要",
    summarization_value: "最大上下文 Token {}",
    token_budget: "Token 预算",
    token_budget_value: "最大 Token {}",
    theme: "主题",
    theme_dark: "暗色",
    theme_light: "亮色",
    upstream_note: "上游字段说明",
    upstream_note_value: "发送给云端 API 的是 model 字段，name 仅在本地使用",
    runtime: "运行时",
    yes: "是",
    no: "否",
    enabled: "已启用",
    disabled: "已禁用",
    startup_hint: "mortenx 桌面端已启动 — 项目根目录：{}（关闭窗口退出）",
};

/// Get the string table for a language.
pub fn messages(lang: Lang) -> &'static Messages {
    match lang {
        Lang::En => &EN,
        Lang::ZhCn => &ZH_CN,
    }
}

/// Replace sequential `{}` placeholders in a localized template.
pub fn tf(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut parts = template.split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (idx, part) in parts.enumerate() {
        if let Some(arg) = args.get(idx) {
            out.push_str(arg);
        }
        out.push_str(part);
    }
    out
}

fn preferences_path(project_root: &Path) -> std::path::PathBuf {
    project_root.join(".mortenx").join("preferences.json")
}

/// Load language preference from `<root>/.mortenx/preferences.json`, falling
/// back to environment detection (default Chinese).
pub fn load_language(project_root: &Path) -> Lang {
    let path = preferences_path(project_root);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if let Some(code) = value.get("language").and_then(|v| v.as_str()) {
                if let Some(lang) = Lang::from_code(code) {
                    return lang;
                }
            }
        }
    }
    Lang::detect()
}

/// Persist language preference, preserving any other keys in the file.
pub fn save_language(project_root: &Path, lang: Lang) -> std::io::Result<()> {
    let path = preferences_path(project_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_else(|| Value::Object(Default::default()));
    if !value.is_object() {
        value = Value::Object(Default::default());
    }
    if let Some(obj) = value.as_object_mut() {
        obj.insert("language".into(), Value::String(lang.code().into()));
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&value)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_and_switch() {
        assert_eq!(Lang::from_code("zh-CN"), Some(Lang::ZhCn));
        assert_eq!(Lang::from_code("zh_CN"), Some(Lang::ZhCn));
        assert_eq!(Lang::from_code("en-US"), Some(Lang::En));
        assert_eq!(Lang::from_code("fr"), None);
        assert_eq!(Lang::ZhCn.other(), Lang::En);
        assert_eq!(Lang::En.other(), Lang::ZhCn);
        assert_eq!(Lang::ZhCn.code(), "zh-CN");
        assert_eq!(Lang::En.code(), "en-US");
    }

    #[test]
    fn translations_exist_for_key_surfaces() {
        let en = messages(Lang::En);
        let zh = messages(Lang::ZhCn);
        assert_eq!(en.new_chat, "New Chat");
        assert_eq!(zh.new_chat, "新建对话");
        assert_eq!(en.nav_skills, "Skills");
        assert_eq!(zh.nav_skills, "技能");
        assert_eq!(en.send, "Send");
        assert_eq!(zh.send, "发送");
        assert_eq!(en.status_running, "Running");
        assert_eq!(zh.status_running, "运行中");
        assert_eq!(tf(zh.tokens_usage, &["10", "5"]), "Token：输入 10 / 输出 5");
        assert_eq!(tf(en.tokens_usage, &["10", "5"]), "tokens: 10 in / 5 out");
        assert!(en.app_tagline != zh.app_tagline);
        assert!(en.activity_run_started != zh.activity_run_started);
    }

    #[test]
    fn preferences_roundtrip_and_preserve_other_keys() {
        let dir = tempfile::tempdir().unwrap();
        // Default (no file): falls back to detected env or Chinese, but is valid.
        let _ = load_language(dir.path());
        save_language(dir.path(), Lang::En).unwrap();
        assert_eq!(load_language(dir.path()), Lang::En);
        // Preserve unrelated keys when updating.
        let path = dir.path().join(".mortenx/preferences.json");
        std::fs::write(&path, r#"{"language":"zh-CN","theme":"dark"}"#).unwrap();
        assert_eq!(load_language(dir.path()), Lang::ZhCn);
        save_language(dir.path(), Lang::En).unwrap();
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["language"], "en-US");
        assert_eq!(value["theme"], "dark");
    }
}
