//! GPUI desktop application: modern agent chat client built on gpui-kit.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use futures::StreamExt;
use gpui_kit::assets::IconName;
use gpui_kit::base::SelectableText;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{DropdownMenu, PopupMenuItem},
    scroll::ScrollableElement,
    text::TextView,
    v_flex, ActiveTheme, ElementExt, Icon, Sizable, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;
use mortenx_core::AppConfig;

use crate::bridge::{Bridge, WorkerCommand, WorkerEvent};
use crate::i18n::{load_language, messages, save_language, tf, Lang, Messages};
use crate::types::*;

mod actions;
mod agent_resources;
mod agents;
mod chat;
mod features;
mod helpers;
mod projects;
mod right_panel;
mod sidebar;
#[cfg(test)]
mod tests;
mod views;

pub(crate) use helpers::*;

#[derive(Parser, Debug)]
#[command(name = "mortenx-desktop", version, about = "mortenx desktop agent")]
struct Args {
    /// Project root directory (defaults to current directory)
    #[arg(long)]
    root: Option<PathBuf>,
    /// Path to config.yaml
    #[arg(long, env = "MORTENX_CONFIG")]
    config: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarView {
    Search,
    Tasks,
    Stats,
    Agent,
    Projects,
    Settings,
    Infrastructure,
    Account,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Login,
    Register,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavPlane {
    Data,
    Agents,
    Control,
    Projects,
    Infrastructure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgentTab {
    Agents,
    Skills,
    Knowledge,
    Memory,
    Mcp,
    Sessions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThreadDialog {
    Rename,
    Fork,
    Export,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Activity,
    Files,
    Context,
    Subagents,
    Agent,
}

/// Rough one-line display width (CJK chars ≈ 1 unit, ASCII ≈ 0.5) for context
/// message previews in the narrow right panel. Longer previews collapse.
const CONTEXT_MESSAGE_COLLAPSED_UNITS: f32 = 26.0;

/// Root GPUI view.
pub struct MortenxApp {
    config: Arc<AppConfig>,
    root: PathBuf,
    root_display: String,
    lang: Lang,
    db_path: String,
    commands: futures::channel::mpsc::UnboundedSender<WorkerCommand>,

    models: Vec<ModelInfo>,
    selected_model_idx: usize,
    dark: bool,

    sidebar_view: SidebarView,
    nav_plane: NavPlane,
    threads: Vec<ThreadSummary>,
    thread_search: Entity<InputState>,
    thread_search_query: String,
    sidebar_search_open: bool,
    thread_search_focused: bool,
    active_thread_id: Option<String>,
    active_thread_title: String,
    active_agent_id: Option<String>,
    active_agent_name: Option<String>,

    // Account / local cached login
    current_user: Option<UserInfo>,
    auth_mode: AuthMode,
    auth_identifier_input: Entity<InputState>,
    auth_email_input: Entity<InputState>,
    auth_password_input: Entity<InputState>,
    auth_display_name_input: Entity<InputState>,

    // Tool approvals / pause state
    pending_approvals: Vec<PendingApprovalItem>,
    is_paused: bool,

    // Active session sub-agents
    subagents: Vec<SubagentItem>,
    // ACP local CLI discovery
    acp_candidates: Vec<AcpCandidateItem>,
    discovering_acp: bool,

    messages: Vec<UiMessage>,
    context_messages: Vec<ContextMessage>,
    expanded_context_messages: HashSet<String>,
    expanded_chat_messages: HashSet<String>,
    expanded_activity: HashSet<String>,
    message_scroll: ScrollHandle,
    composer: Entity<TextareaState>,

    is_running: bool,
    active_run_id: Option<String>,
    run_status: String,
    run_error: Option<String>,
    usage: Option<UsageInfo>,
    activity: Vec<ActivityEntry>,
    todos: Vec<TodoView>,
    run_started_at: Option<Instant>,

    right_panel_open: bool,
    sidebar_open: bool,
    narrow_window: bool,
    right_tab: RightTab,
    artifacts: Vec<ArtifactInfo>,
    artifact_preview: Option<(String, String)>,

    agent_tab: AgentTab,
    dropdown_widths: HashMap<&'static str, Rc<Cell<Pixels>>>,
    agents: Vec<AgentItem>,
    selected_agent_id: Option<String>,
    show_agent_form: bool,
    editing_agent_id: Option<String>,
    agent_form_kind: String,
    agent_name_input: Entity<InputState>,
    agent_desc_input: Entity<InputState>,
    agent_model_input: Entity<InputState>,
    agent_system_prompt_input: Entity<TextareaState>,
    agent_max_turns_input: Entity<InputState>,
    agent_endpoint_input: Entity<InputState>,
    agent_remote_agent_input: Entity<InputState>,
    agent_api_key_input: Entity<InputState>,
    agent_selected_skills: HashSet<String>,
    agent_selected_knowledge: HashSet<String>,
    skills: Vec<SkillInfo>,
    skill_name: Entity<InputState>,
    skill_desc: Entity<InputState>,
    skill_license_input: Entity<InputState>,
    skill_compat_input: Entity<InputState>,
    skill_allowed_tools_input: Entity<InputState>,
    skill_body: Entity<TextareaState>,
    show_skill_form: bool,
    editing_skill_name: Option<String>,
    selected_skill: Option<SkillInfo>,

    // Global knowledge bases
    knowledge_bases: Vec<KnowledgeBaseItem>,
    active_knowledge_id: Option<String>,
    knowledge_files: Vec<KnowledgeFileItem>,
    knowledge_preview: Option<(String, String)>,
    show_knowledge_form: bool,
    kb_name_input: Entity<InputState>,
    kb_desc_input: Entity<InputState>,
    kb_file_path_input: Entity<InputState>,
    kb_file_content: Entity<TextareaState>,

    memories: Vec<MemoryItem>,
    mcp_servers: Vec<McpServerItem>,
    conversation_mcp_servers: Vec<McpServerItem>,
    conversation_mcp_agent_id: Option<String>,
    memory_query: Entity<InputState>,
    memory_query_text: String,
    memory_input: Entity<InputState>,
    memory_category: Entity<InputState>,

    projects: Vec<ProjectItem>,
    project_name: Entity<InputState>,
    project_desc: Entity<InputState>,
    project_uploads: HashMap<String, Vec<ProjectUploadItem>>,
    active_project_id: Option<String>,
    show_project_form: bool,
    thread_project_menu: Option<String>,

    // Global search view
    global_search: Entity<InputState>,
    global_search_query: String,
    search_results: Vec<SearchResultItem>,

    // Workspace stats view
    stats: Option<StatsView>,

    // Scheduled tasks view
    tasks: Vec<TaskItem>,
    task_name: Entity<InputState>,
    task_schedule: Entity<InputState>,
    task_model: Entity<InputState>,
    task_prompt: Entity<TextareaState>,
    show_task_form: bool,

    // Thread actions (rename / fork / export) inline dialog
    thread_dialog: Option<ThreadDialog>,
    rename_input: Entity<InputState>,
    fork_title_input: Entity<InputState>,
    fork_max_input: Entity<InputState>,
    export_path_input: Entity<InputState>,
    export_format: String,

    notice_banner: Option<String>,
    error_banner: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl MortenxApp {
    pub fn new(
        config: AppConfig,
        root: PathBuf,
        bridge: Bridge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Bridge {
            commands,
            mut events,
        } = bridge;
        let models = models_from_config(&config);
        let selected_model_idx = models.iter().position(|m| m.is_default).unwrap_or(0);
        let lang = load_language(&root);
        let tr = messages(lang);
        let root_display = root.display().to_string();
        let db_path = config
            .resolve_path(&root, &config.storage.path)
            .display()
            .to_string();

        let thread_search = cx.new(|cx| InputState::new(window, cx));
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr.composer_placeholder)
                .auto_grow(1, 6)
                .submit_on_enter(true)
        });

        let skill_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.skill_name_placeholder));
        let skill_desc =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.skill_desc_placeholder));
        let skill_body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr.skill_body_placeholder)
                .auto_grow(3, 8)
        });
        let skill_license_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.skill_license_placeholder));
        let skill_compat_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.skill_compat_placeholder));
        let skill_allowed_tools_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.skill_tools_placeholder));
        let kb_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.kb_name_placeholder));
        let kb_desc_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.kb_desc_placeholder));
        let kb_file_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.kb_file_path_placeholder));
        let kb_file_content = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr.kb_file_content_placeholder)
                .auto_grow(2, 6)
        });
        let memory_query =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.memory_query_placeholder));
        let memory_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.memory_input_placeholder));
        let memory_category =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.memory_category_placeholder));
        let project_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.project_name_placeholder));
        let project_desc =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.project_desc_placeholder));
        let global_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.search_global_placeholder));
        let task_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.task_name_placeholder));
        let task_schedule =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.task_schedule_placeholder));
        let task_model =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.task_model_placeholder));
        let task_prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr.task_prompt_placeholder)
                .auto_grow(2, 6)
        });
        let rename_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.thread_title_placeholder));
        let fork_title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.fork_title_placeholder));
        let fork_max_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.fork_max_placeholder));
        let export_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.export_path_placeholder));
        let agent_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_name_placeholder));
        let agent_desc_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_description_placeholder));
        let agent_model_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_model_placeholder));
        let agent_system_prompt_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr.agent_system_prompt_placeholder)
                .auto_grow(3, 8)
        });
        let agent_max_turns_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_max_turns_placeholder));
        let agent_endpoint_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_endpoint_placeholder));
        let agent_remote_agent_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_remote_agent_placeholder));
        let agent_api_key_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.agent_api_key_placeholder));
        let auth_identifier_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.auth_username_placeholder));
        let auth_email_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.auth_email_placeholder));
        let auth_password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr.auth_password_placeholder)
                .masked(true)
        });
        let auth_display_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr.auth_display_name_placeholder));

        let search_sub = cx.subscribe_in(
            &thread_search,
            window,
            |this: &mut Self, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.thread_search_query =
                        this.thread_search.read(cx).value().trim().to_string();
                    cx.notify();
                }
                InputEvent::Change => {
                    let value = this.thread_search.read(cx).value();
                    if value.trim().is_empty() && !this.thread_search_query.is_empty() {
                        this.thread_search_query.clear();
                        cx.notify();
                    }
                }
                InputEvent::Focus => {
                    this.thread_search_focused = true;
                    cx.notify();
                }
                InputEvent::Blur => {
                    this.thread_search_focused = false;
                    cx.notify();
                }
            },
        );
        let composer_sub = cx.subscribe_in(
            &composer,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { shift, secondary } = event {
                    if !*shift || *secondary {
                        this.send_message(window, cx);
                    }
                }
            },
        );
        let memory_search_sub = cx.subscribe_in(
            &memory_query,
            window,
            |this: &mut Self, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = this.memory_query.read(cx).value().trim().to_string();
                    this.memory_query_text = query.clone();
                    let agent_id = this.agent_scope_id();
                    this.commands
                        .unbounded_send(WorkerCommand::SearchMemory { agent_id, query })
                        .ok();
                    cx.notify();
                }
            },
        );
        let global_search_sub = cx.subscribe_in(
            &global_search,
            window,
            |this: &mut Self, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = this.global_search.read(cx).value().trim().to_string();
                    this.global_search_query = query.clone();
                    if query.is_empty() {
                        this.search_results.clear();
                    } else {
                        this.commands
                            .unbounded_send(WorkerCommand::SearchThreads { query, limit: 50 })
                            .ok();
                    }
                    cx.notify();
                }
            },
        );

        let bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            let narrow = window.viewport_size().width < px(1040.);
            if narrow != this.narrow_window {
                this.narrow_window = narrow;
                if narrow {
                    this.right_panel_open = false;
                }
                cx.notify();
            }
        });

        // Event pump: background worker -> GPUI foreground updates.
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |app, cx| app.handle_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let narrow_window = window.viewport_size().width < px(1040.);
        let dropdown_widths = [
            "new-chat",
            "panel-new-chat",
            "plane-switcher",
            "model-switcher",
            "thread-actions",
            "project-agent-add",
        ]
        .into_iter()
        .map(|key| (key, Rc::new(Cell::new(px(0.)))))
        .collect();
        Self {
            config: Arc::new(config),
            root,
            root_display,
            lang,
            db_path,
            commands,
            models,
            selected_model_idx,
            dark: false,
            sidebar_view: SidebarView::Agent,
            nav_plane: NavPlane::Data,
            threads: Vec::new(),
            thread_search,
            thread_search_query: String::new(),
            sidebar_search_open: false,
            thread_search_focused: false,
            active_thread_id: None,
            active_thread_title: tr.new_conversation.to_string(),
            active_agent_id: None,
            active_agent_name: None,
            current_user: None,
            auth_mode: AuthMode::Login,
            auth_identifier_input,
            auth_email_input,
            auth_password_input,
            auth_display_name_input,
            pending_approvals: Vec::new(),
            is_paused: false,
            subagents: Vec::new(),
            acp_candidates: Vec::new(),
            discovering_acp: false,
            messages: Vec::new(),
            context_messages: Vec::new(),
            expanded_context_messages: HashSet::new(),
            expanded_chat_messages: HashSet::new(),
            expanded_activity: HashSet::new(),
            message_scroll: ScrollHandle::default(),
            composer,
            is_running: false,
            active_run_id: None,
            run_status: "idle".to_string(),
            run_error: None,
            usage: None,
            activity: Vec::new(),
            todos: Vec::new(),
            run_started_at: None,
            right_panel_open: !narrow_window,
            sidebar_open: true,
            narrow_window,
            right_tab: RightTab::Activity,
            artifacts: Vec::new(),
            artifact_preview: None,
            agent_tab: AgentTab::Sessions,
            dropdown_widths,
            agents: Vec::new(),
            selected_agent_id: None,
            show_agent_form: false,
            editing_agent_id: None,
            agent_form_kind: "managed".into(),
            agent_name_input,
            agent_desc_input,
            agent_model_input,
            agent_system_prompt_input,
            agent_max_turns_input,
            agent_endpoint_input,
            agent_remote_agent_input,
            agent_api_key_input,
            agent_selected_skills: HashSet::new(),
            agent_selected_knowledge: HashSet::new(),
            skills: Vec::new(),
            skill_name,
            skill_desc,
            skill_license_input,
            skill_compat_input,
            skill_allowed_tools_input,
            skill_body,
            show_skill_form: false,
            editing_skill_name: None,
            selected_skill: None,
            knowledge_bases: Vec::new(),
            active_knowledge_id: None,
            knowledge_files: Vec::new(),
            knowledge_preview: None,
            show_knowledge_form: false,
            kb_name_input,
            kb_desc_input,
            kb_file_path_input,
            kb_file_content,
            memories: Vec::new(),
            mcp_servers: Vec::new(),
            conversation_mcp_servers: Vec::new(),
            conversation_mcp_agent_id: None,
            memory_query,
            memory_query_text: String::new(),
            memory_input,
            memory_category,
            projects: Vec::new(),
            project_name,
            project_desc,
            project_uploads: HashMap::new(),
            active_project_id: None,
            show_project_form: false,
            thread_project_menu: None,
            global_search,
            global_search_query: String::new(),
            search_results: Vec::new(),
            stats: None,
            tasks: Vec::new(),
            task_name,
            task_schedule,
            task_model,
            task_prompt,
            show_task_form: false,
            thread_dialog: None,
            rename_input,
            fork_title_input,
            fork_max_input,
            export_path_input,
            export_format: "markdown".into(),
            notice_banner: None,
            error_banner: None,
            _subscriptions: vec![
                search_sub,
                composer_sub,
                memory_search_sub,
                global_search_sub,
                bounds_sub,
            ],
        }
    }

    // ------------------------- Worker events -------------------------

    fn handle_event(&mut self, event: WorkerEvent, cx: &mut Context<Self>) {
        match event {
            WorkerEvent::Ready {
                models,
                default_model,
                root,
                db_path,
            } => {
                if !models.is_empty() {
                    self.models = models;
                }
                if let Some(name) = default_model {
                    if let Some(idx) = self.models.iter().position(|m| m.name == name) {
                        self.selected_model_idx = idx;
                    }
                }
                if !root.is_empty() {
                    self.root_display = root;
                }
                if !db_path.is_empty() {
                    self.db_path = db_path;
                }
            }
            WorkerEvent::Threads { threads } => {
                self.threads = threads;
            }
            WorkerEvent::ThreadCreated { thread } => {
                if let Some(existing) = self.threads.iter_mut().find(|t| t.id == thread.id) {
                    *existing = thread;
                } else {
                    self.threads.insert(0, thread);
                }
            }
            WorkerEvent::ThreadSelected {
                thread,
                messages,
                artifacts,
            } => {
                let switching = self.active_thread_id.as_deref() != Some(thread.id.as_str());
                if switching {
                    if self.active_thread_id.is_some() || !self.is_running {
                        self.is_running = false;
                        self.active_run_id = None;
                        self.run_status = "idle".into();
                        self.run_error = None;
                        self.activity.clear();
                        self.todos.clear();
                        self.usage = None;
                        self.run_started_at = None;
                        self.artifact_preview = None;
                    }
                    self.active_thread_id = Some(thread.id.clone());
                    self.messages = messages;
                    self.pending_approvals.clear();
                    self.is_paused = false;
                    self.subagents.clear();
                } else if !self.is_running {
                    self.messages = messages;
                }
                self.context_messages.clear();
                self.expanded_context_messages.clear();
                self.expanded_chat_messages.clear();
                self.expanded_activity.clear();
                self.active_thread_title = thread.title.clone();
                self.artifacts = artifacts;
                self.refresh_conversation_mcp();
                if let Some(existing) = self.threads.iter_mut().find(|t| t.id == thread.id) {
                    *existing = thread;
                } else {
                    self.threads.insert(0, thread);
                }
                self.sidebar_view = SidebarView::Agent;
                self.agent_tab = AgentTab::Sessions;
                self.nav_plane = NavPlane::Data;
                self.message_scroll.scroll_to_bottom();
            }
            WorkerEvent::ThreadDeleted { thread_id } => {
                self.threads.retain(|t| t.id != thread_id);
                self.error_banner = None;
                self.notice_banner = None;
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.reset_conversation();
                }
            }
            WorkerEvent::ThreadRenamed { thread } => {
                if let Some(existing) = self.threads.iter_mut().find(|t| t.id == thread.id) {
                    *existing = thread.clone();
                } else {
                    self.threads.insert(0, thread.clone());
                }
                if self.active_thread_id.as_deref() == Some(thread.id.as_str()) {
                    self.active_thread_title = thread.title.clone();
                }
                self.notice_banner = Some(tf(
                    messages(self.lang).renamed_to,
                    &[&display_thread_title(&thread.title, messages(self.lang))],
                ));
            }
            WorkerEvent::ThreadForked {
                source_thread_id: _,
                thread,
                message_count,
            } => {
                if let Some(existing) = self.threads.iter_mut().find(|t| t.id == thread.id) {
                    *existing = thread.clone();
                } else {
                    self.threads.insert(0, thread.clone());
                }
                let tr = messages(self.lang);
                self.notice_banner = Some(tf(
                    tr.forked_to,
                    &[
                        &display_thread_title(&thread.title, tr),
                        &message_count.to_string(),
                    ],
                ));
                self.select_thread(thread.id.clone(), cx);
            }
            WorkerEvent::ThreadExported {
                thread_id: _,
                format: _,
                path,
            } => {
                self.notice_banner = Some(tf(messages(self.lang).exported_to, &[&path]));
            }
            WorkerEvent::SearchResults { query, results } => {
                if query.trim() == self.global_search_query.trim() {
                    self.search_results = results;
                }
            }
            WorkerEvent::Stats { stats } => {
                self.stats = Some(stats);
            }
            WorkerEvent::Tasks { tasks } => {
                self.tasks = tasks;
            }
            WorkerEvent::TaskTriggered {
                task_id: _,
                thread_id,
                run_id,
                status: _,
            } => {
                self.notice_banner = Some(tf(
                    messages(self.lang).task_triggered,
                    &[&run_id, &thread_id],
                ));
            }
            WorkerEvent::Transcript {
                thread_id,
                messages,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.messages = messages;
                    self.message_scroll.scroll_to_bottom();
                }
            }
            WorkerEvent::Context {
                thread_id,
                messages,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str())
                    || self.active_thread_id.is_none()
                {
                    self.context_messages = messages;
                }
            }
            WorkerEvent::TranscriptDelta { thread_id, delta } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    match self.messages.last_mut() {
                        Some(last)
                            if last.role == "assistant" && last.id == "streaming-assistant" =>
                        {
                            last.content.push_str(&delta);
                        }
                        _ => {
                            let mut msg = UiMessage::streaming_assistant();
                            msg.content = delta.clone();
                            self.messages.push(msg);
                        }
                    }
                    let delta_for_context = delta;
                    match self.context_messages.last_mut() {
                        Some(last)
                            if last.role == "assistant" && last.id == "streaming-assistant" =>
                        {
                            last.append_delta(&delta_for_context);
                        }
                        _ => {
                            self.context_messages
                                .push(ContextMessage::streaming_assistant(&delta_for_context));
                        }
                    }
                    self.message_scroll.scroll_to_bottom();
                }
            }
            WorkerEvent::RunStarted {
                thread_id,
                run_id,
                model,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str())
                    || self.active_thread_id.is_none()
                {
                    self.active_thread_id = Some(thread_id.clone());
                    self.is_running = true;
                    self.is_paused = false;
                    self.pending_approvals.clear();
                    self.active_run_id = Some(run_id);
                    self.run_status = "running".into();
                    self.run_error = None;
                    self.run_started_at = Some(Instant::now());
                    self.todos.clear();
                    self.activity.push(ActivityEntry::new("run", "", model));
                    sort_activity_desc(&mut self.activity);
                }
            }
            WorkerEvent::Activity { thread_id, entry } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if let Some(existing) = self.activity.iter_mut().find(|e| e.id == entry.id) {
                        *existing = entry;
                    } else {
                        self.activity.push(entry);
                    }
                    sort_activity_desc(&mut self.activity);
                }
            }
            WorkerEvent::ActivityTimeline { thread_id, entries } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.activity = entries;
                    sort_activity_desc(&mut self.activity);
                }
            }
            WorkerEvent::Usage {
                thread_id, usage, ..
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.usage = Some(usage);
                }
            }
            WorkerEvent::Title { thread_id, title } => {
                if let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id) {
                    t.title = title.clone();
                }
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.active_thread_title = title;
                }
            }
            WorkerEvent::Todo { thread_id, todos } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.todos = todos;
                }
            }
            WorkerEvent::RunError {
                thread_id,
                name,
                message,
                ..
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.run_error = Some(format!("{name}: {message}"));
                    self.activity
                        .push(ActivityEntry::new("error", name, message).error());
                    sort_activity_desc(&mut self.activity);
                }
            }
            WorkerEvent::RunFinished {
                thread_id,
                status,
                error,
                stop_reason,
                title,
                usage,
                ..
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str())
                    || self.active_thread_id.is_none()
                {
                    self.is_running = false;
                    self.is_paused = false;
                    self.pending_approvals.clear();
                    self.active_run_id = None;
                    self.run_status = status.clone();
                    let tr = messages(self.lang);
                    let run_error = if status == "error" {
                        if stop_reason.as_deref() == Some("tool_call_policy_denied") {
                            Some(tf(
                                tr.stop_tool_policy_denied,
                                &[error.as_deref().unwrap_or("")],
                            ))
                        } else {
                            Some(error.unwrap_or_else(|| tr.run_failed.into()))
                        }
                    } else {
                        error
                    };
                    self.run_error = run_error.clone();
                    if let Some(u) = usage {
                        self.usage = Some(u);
                    }
                    if let Some(t) = title {
                        self.active_thread_title = t.clone();
                        if let Some(thread) = self.threads.iter_mut().find(|t| t.id == thread_id) {
                            thread.title = t;
                        }
                    }
                    let detail = match (stop_reason, run_error) {
                        (Some(reason), _) => reason,
                        (None, Some(err)) => err,
                        (None, None) => String::new(),
                    };
                    let mut entry = ActivityEntry::new("finished", status.clone(), detail);
                    if status == "error" {
                        entry = entry.error();
                    }
                    self.activity.push(entry);
                    sort_activity_desc(&mut self.activity);
                }
            }
            WorkerEvent::Skills { agent_id, skills } => {
                if agent_id == self.agent_scope_id() {
                    if let Some(selected) = &self.selected_skill {
                        self.selected_skill =
                            skills.iter().find(|s| s.name == selected.name).cloned();
                    }
                    self.skills = skills;
                }
            }
            WorkerEvent::Memory {
                agent_id,
                items,
                query,
            } => {
                if agent_id == self.agent_scope_id() {
                    let current_query = self.memory_query_text.trim().to_string();
                    match query {
                        None => self.memories = items,
                        Some(q) if q == current_query => self.memories = items,
                        Some(_) => {}
                    }
                }
            }
            WorkerEvent::McpServers { agent_id, servers } => {
                if agent_id == self.agent_scope_id() {
                    self.mcp_servers = servers.clone();
                }
                if agent_id.is_some() && agent_id == self.conversation_agent_id() {
                    self.conversation_mcp_servers = servers;
                    self.conversation_mcp_agent_id = agent_id;
                }
            }
            WorkerEvent::KnowledgeBases { knowledge_bases } => {
                self.knowledge_bases = knowledge_bases;
                let still_exists = self
                    .active_knowledge_id
                    .as_ref()
                    .is_some_and(|id| self.knowledge_bases.iter().any(|kb| &kb.id == id));
                if !still_exists {
                    self.active_knowledge_id = self.knowledge_bases.first().map(|kb| kb.id.clone());
                    self.knowledge_files.clear();
                    self.knowledge_preview = None;
                    if let Some(id) = self.active_knowledge_id.clone() {
                        let _ = self.commands.unbounded_send(
                            WorkerCommand::RefreshKnowledgeFiles {
                                knowledge_base_id: id,
                            },
                        );
                    }
                }
            }
            WorkerEvent::KnowledgeFiles {
                knowledge_base_id,
                files,
            } => {
                if self.active_knowledge_id.as_deref() == Some(knowledge_base_id.as_str()) {
                    self.knowledge_files = files;
                    if let Some((path, _)) = &self.knowledge_preview {
                        if !self.knowledge_files.iter().any(|f| &f.path == path) {
                            self.knowledge_preview = None;
                        }
                    }
                }
            }
            WorkerEvent::KnowledgeFileContent {
                knowledge_base_id,
                path,
                content,
            } => {
                if self.active_knowledge_id.as_deref() == Some(knowledge_base_id.as_str()) {
                    self.knowledge_preview = Some((path, content));
                }
            }
            WorkerEvent::Agents { agents } => {
                self.agents = agents;
                let active_valid = self
                    .active_agent_id
                    .as_ref()
                    .is_some_and(|id| self.agents.iter().any(|a| &a.id == id));
                if !active_valid {
                    if let Some(default) = self.agents.iter().find(|a| a.is_builtin) {
                        self.active_agent_id = Some(default.id.clone());
                        self.active_agent_name =
                            Some(display_agent_name(default, messages(self.lang)));
                    } else {
                        self.active_agent_id = None;
                        self.active_agent_name = None;
                    }
                }
                self.refresh_conversation_mcp();
                let selected_valid = self
                    .selected_agent_id
                    .as_ref()
                    .is_some_and(|id| self.agents.iter().any(|a| &a.id == id));
                if !selected_valid {
                    self.selected_agent_id = self
                        .agents
                        .iter()
                        .find(|a| a.is_builtin)
                        .or_else(|| self.agents.first())
                        .map(|a| a.id.clone());
                    if self.nav_plane == NavPlane::Agents {
                        self.refresh_scope_resources(cx);
                    }
                }
            }
            WorkerEvent::Projects { projects } => {
                self.projects = projects.clone();
                if self.nav_plane == NavPlane::Projects && self.active_project_id.is_none() {
                    if let Some(first) = projects.first() {
                        self.active_project_id = Some(first.id.clone());
                    }
                }
                for project in &projects {
                    let _ = self
                        .commands
                        .unbounded_send(WorkerCommand::RefreshProjectUploads {
                            project_id: project.id.clone(),
                        });
                }
            }
            WorkerEvent::ProjectUploads {
                project_id,
                uploads,
            } => {
                self.project_uploads.insert(project_id, uploads);
            }
            WorkerEvent::Artifacts {
                thread_id,
                artifacts,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.artifacts = artifacts;
                }
            }
            WorkerEvent::ArtifactContent {
                thread_id,
                path,
                content,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.artifact_preview = Some((path, content));
                }
            }
            WorkerEvent::AuthState { user } => {
                if let Some(user) = &user {
                    self.notice_banner =
                        Some(tf(messages(self.lang).auth_welcome, &[&user.display_name]));
                    self.error_banner = None;
                } else {
                    self.notice_banner = None;
                }
                self.current_user = user;
            }
            WorkerEvent::Approvals {
                thread_id,
                approvals,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.pending_approvals = approvals;
                }
            }
            WorkerEvent::ApprovalRequested {
                thread_id,
                approval,
                ..
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if let Some(existing) = self
                        .pending_approvals
                        .iter_mut()
                        .find(|a| a.approval_id == approval.approval_id)
                    {
                        *existing = approval;
                    } else {
                        self.pending_approvals.push(approval);
                    }
                    self.right_tab = RightTab::Activity;
                }
            }
            WorkerEvent::ApprovalResolved {
                thread_id,
                approval_id,
                approved,
                ..
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.pending_approvals
                        .retain(|a| a.approval_id != approval_id);
                    let tr = messages(self.lang);
                    self.notice_banner = Some(
                        if approved {
                            tr.approval_approved
                        } else {
                            tr.approval_denied
                        }
                        .to_string(),
                    );
                }
            }
            WorkerEvent::RunPaused { thread_id, .. } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.is_paused = true;
                    self.run_status = "paused".into();
                }
            }
            WorkerEvent::RunResumed { thread_id, .. } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.is_paused = false;
                    self.run_status = "running".into();
                }
            }
            WorkerEvent::Subagents {
                thread_id,
                subagents,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    self.subagents = subagents;
                }
            }
            WorkerEvent::SubagentStarted {
                thread_id,
                subagent,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if let Some(existing) = self.subagents.iter_mut().find(|s| s.id == subagent.id)
                    {
                        *existing = subagent;
                    } else {
                        self.subagents.insert(0, subagent);
                    }
                }
            }
            WorkerEvent::SubagentUpdated {
                thread_id,
                subagent,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if let Some(existing) = self.subagents.iter_mut().find(|s| s.id == subagent.id)
                    {
                        *existing = subagent;
                    } else {
                        self.subagents.insert(0, subagent);
                    }
                }
            }
            WorkerEvent::AcpCandidates { candidates } => {
                self.acp_candidates = candidates;
                self.discovering_acp = false;
            }
            WorkerEvent::Error { message } => {
                self.error_banner = Some(message);
                self.notice_banner = None;
                self.is_running = false;
                self.discovering_acp = false;
            }
        }
        cx.notify();
    }

    // ------------------------- Actions -------------------------

    fn tr(&self) -> &'static Messages {
        messages(self.lang)
    }

    fn status_text(&self, status: &str) -> &'static str {
        status_text(self.tr(), status)
    }

    fn toggle_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_default_title = is_default_title(&self.active_thread_title);
        self.lang = self.lang.other();
        let _ = save_language(&self.root, self.lang);
        let tr = messages(self.lang);
        if was_default_title {
            self.active_thread_title = tr.new_conversation.to_string();
        }
        self.composer.update(cx, |s, cx| {
            s.set_placeholder(tr.composer_placeholder, window, cx)
        });
        self.skill_name.update(cx, |s, cx| {
            s.set_placeholder(tr.skill_name_placeholder, window, cx)
        });
        self.skill_desc.update(cx, |s, cx| {
            s.set_placeholder(tr.skill_desc_placeholder, window, cx)
        });
        self.skill_body.update(cx, |s, cx| {
            s.set_placeholder(tr.skill_body_placeholder, window, cx)
        });
        self.memory_query.update(cx, |s, cx| {
            s.set_placeholder(tr.memory_query_placeholder, window, cx)
        });
        self.memory_input.update(cx, |s, cx| {
            s.set_placeholder(tr.memory_input_placeholder, window, cx)
        });
        self.memory_category.update(cx, |s, cx| {
            s.set_placeholder(tr.memory_category_placeholder, window, cx)
        });
        self.project_name.update(cx, |s, cx| {
            s.set_placeholder(tr.project_name_placeholder, window, cx)
        });
        self.project_desc.update(cx, |s, cx| {
            s.set_placeholder(tr.project_desc_placeholder, window, cx)
        });
        self.global_search.update(cx, |s, cx| {
            s.set_placeholder(tr.search_global_placeholder, window, cx)
        });
        self.task_name.update(cx, |s, cx| {
            s.set_placeholder(tr.task_name_placeholder, window, cx)
        });
        self.task_schedule.update(cx, |s, cx| {
            s.set_placeholder(tr.task_schedule_placeholder, window, cx)
        });
        self.task_model.update(cx, |s, cx| {
            s.set_placeholder(tr.task_model_placeholder, window, cx)
        });
        self.task_prompt.update(cx, |s, cx| {
            s.set_placeholder(tr.task_prompt_placeholder, window, cx)
        });
        self.rename_input.update(cx, |s, cx| {
            s.set_placeholder(tr.thread_title_placeholder, window, cx)
        });
        self.fork_title_input.update(cx, |s, cx| {
            s.set_placeholder(tr.fork_title_placeholder, window, cx)
        });
        self.fork_max_input.update(cx, |s, cx| {
            s.set_placeholder(tr.fork_max_placeholder, window, cx)
        });
        self.export_path_input.update(cx, |s, cx| {
            s.set_placeholder(tr.export_path_placeholder, window, cx)
        });
        self.auth_identifier_input.update(cx, |s, cx| {
            s.set_placeholder(tr.auth_username_placeholder, window, cx)
        });
        self.auth_email_input.update(cx, |s, cx| {
            s.set_placeholder(tr.auth_email_placeholder, window, cx)
        });
        self.auth_password_input.update(cx, |s, cx| {
            s.set_placeholder(tr.auth_password_placeholder, window, cx)
        });
        self.auth_display_name_input.update(cx, |s, cx| {
            s.set_placeholder(tr.auth_display_name_placeholder, window, cx)
        });
        self.skill_license_input.update(cx, |s, cx| {
            s.set_placeholder(tr.skill_license_placeholder, window, cx)
        });
        self.skill_compat_input.update(cx, |s, cx| {
            s.set_placeholder(tr.skill_compat_placeholder, window, cx)
        });
        self.skill_allowed_tools_input.update(cx, |s, cx| {
            s.set_placeholder(tr.skill_tools_placeholder, window, cx)
        });
        self.kb_name_input.update(cx, |s, cx| {
            s.set_placeholder(tr.kb_name_placeholder, window, cx)
        });
        self.kb_desc_input.update(cx, |s, cx| {
            s.set_placeholder(tr.kb_desc_placeholder, window, cx)
        });
        self.kb_file_path_input.update(cx, |s, cx| {
            s.set_placeholder(tr.kb_file_path_placeholder, window, cx)
        });
        self.kb_file_content.update(cx, |s, cx| {
            s.set_placeholder(tr.kb_file_content_placeholder, window, cx)
        });
        cx.notify();
    }

    fn selected_model(&self) -> Option<&ModelInfo> {
        self.models
            .get(self.selected_model_idx)
            .or_else(|| self.models.first())
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark = !self.dark;
        let mode = if self.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        apply_theme(mode, Some(window), cx);
        cx.notify();
    }

    fn refresh_current_thread(&mut self, cx: &mut Context<Self>) {
        if let Some(thread_id) = self.active_thread_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::RefreshArtifacts { thread_id })
                .ok();
        }
        cx.notify();
    }

    fn open_artifact(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            return;
        };
        self.artifact_preview = Some((path.clone(), messages(self.lang).loading_preview.into()));
        self.right_panel_open = true;
        self.right_tab = RightTab::Files;
        self.commands
            .unbounded_send(WorkerCommand::ReadArtifact { thread_id, path })
            .ok();
        cx.notify();
    }

    // ------------------------- Rendering -------------------------

    fn agent_scope_id(&self) -> Option<String> {
        if self.nav_plane == NavPlane::Agents {
            self.selected_agent_id.clone()
        } else {
            None
        }
    }

    fn conversation_agent_id(&self) -> Option<String> {
        if let Some(thread_id) = &self.active_thread_id {
            if let Some(thread) = self.threads.iter().find(|t| &t.id == thread_id) {
                if let Some(agent_id) = &thread.agent_id {
                    return Some(agent_id.clone());
                }
            }
        }
        self.active_agent_id.clone().or_else(|| {
            self.agents
                .iter()
                .find(|a| a.is_builtin)
                .or_else(|| self.agents.first())
                .map(|a| a.id.clone())
        })
    }

    fn conversation_agent(&self) -> Option<AgentItem> {
        let id = self.conversation_agent_id()?;
        self.agents
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .or_else(|| self.agents.iter().find(|a| a.is_builtin).cloned())
    }

    fn refresh_conversation_mcp(&self) {
        if let Some(agent_id) = self.conversation_agent_id() {
            let _ = self.commands.unbounded_send(WorkerCommand::RefreshMcp {
                agent_id: Some(agent_id),
            });
        }
    }

    fn refresh_scope_resources(&mut self, cx: &mut Context<Self>) {
        let scope = self.agent_scope_id();
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshSkills {
            agent_id: scope.clone(),
        });
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshMemory {
            agent_id: scope.clone(),
        });
        let _ = self
            .commands
            .unbounded_send(WorkerCommand::RefreshMcp { agent_id: scope });
        let _ = self
            .commands
            .unbounded_send(WorkerCommand::RefreshKnowledgeBases);
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
        cx.notify();
    }

    fn select_agent_tab(&mut self, tab: AgentTab, cx: &mut Context<Self>) {
        if self.nav_plane == NavPlane::Agents {
            self.agent_tab = tab;
            self.error_banner = None;
            let scope = self.agent_scope_id();
            match tab {
                AgentTab::Agents => {
                    let _ = self.commands.unbounded_send(WorkerCommand::RefreshAgents);
                    self.refresh_scope_resources(cx);
                }
                AgentTab::Skills => {
                    let _ = self
                        .commands
                        .unbounded_send(WorkerCommand::RefreshSkills { agent_id: scope });
                }
                AgentTab::Knowledge => {
                    let _ = self
                        .commands
                        .unbounded_send(WorkerCommand::RefreshKnowledgeBases);
                }
                AgentTab::Memory => {
                    self.memory_query_text.clear();
                    let _ = self
                        .commands
                        .unbounded_send(WorkerCommand::RefreshMemory { agent_id: scope });
                }
                AgentTab::Mcp => {
                    let _ = self
                        .commands
                        .unbounded_send(WorkerCommand::RefreshMcp { agent_id: scope });
                }
                AgentTab::Sessions => {
                    let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
                }
            }
            cx.notify();
        } else {
            self.open_agent_tab(tab, cx);
        }
    }

    fn open_agent_tab(&mut self, tab: AgentTab, cx: &mut Context<Self>) {
        self.sidebar_view = SidebarView::Agent;
        self.agent_tab = tab;
        self.nav_plane = match tab {
            AgentTab::Sessions => NavPlane::Data,
            AgentTab::Agents => NavPlane::Agents,
            AgentTab::Skills | AgentTab::Knowledge | AgentTab::Memory | AgentTab::Mcp => {
                NavPlane::Control
            }
        };
        self.error_banner = None;
        let scope = self.agent_scope_id();
        match tab {
            AgentTab::Agents => {
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshAgents);
            }
            AgentTab::Skills => {
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshSkills { agent_id: scope });
            }
            AgentTab::Knowledge => {
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshKnowledgeBases);
            }
            AgentTab::Memory => {
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshMemory { agent_id: scope });
            }
            AgentTab::Mcp => {
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshMcp { agent_id: scope });
            }
            AgentTab::Sessions => {
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
            }
        }
        if self.nav_plane == NavPlane::Agents {
            self.refresh_scope_resources(cx);
        }
        cx.notify();
    }

    fn switch_plane(&mut self, plane: NavPlane, cx: &mut Context<Self>) {
        match plane {
            NavPlane::Data => self.open_agent_tab(AgentTab::Sessions, cx),
            NavPlane::Agents => {
                self.open_agent_tab(AgentTab::Agents, cx);
                self.sidebar_open = true;
            }
            NavPlane::Control => {
                self.sidebar_view = SidebarView::Agent;
                self.agent_tab = AgentTab::Skills;
                self.nav_plane = NavPlane::Control;
                self.error_banner = None;
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshSkills { agent_id: None });
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshMemory { agent_id: None });
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshMcp { agent_id: None });
                let _ = self
                    .commands
                    .unbounded_send(WorkerCommand::RefreshKnowledgeBases);
                cx.notify();
            }
            NavPlane::Projects => {
                self.nav_plane = plane;
                self.sidebar_view = SidebarView::Projects;
                self.sidebar_open = true;
                self.error_banner = None;
                if self.active_project_id.is_none() {
                    if let Some(first) = self.projects.first() {
                        self.active_project_id = Some(first.id.clone());
                    }
                }
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshProjects);
                cx.notify();
            }
            NavPlane::Infrastructure => {
                self.nav_plane = plane;
                self.sidebar_view = SidebarView::Infrastructure;
                self.error_banner = None;
                cx.notify();
            }
        }
    }

    fn open_sidebar_view(&mut self, view: SidebarView, cx: &mut Context<Self>) {
        self.sidebar_view = view;
        self.error_banner = None;
        match view {
            SidebarView::Agent => {
                self.open_agent_tab(AgentTab::Agents, cx);
                return;
            }
            SidebarView::Search => {
                self.nav_plane = NavPlane::Data;
                let query = self.global_search_query.trim().to_string();
                if !query.is_empty() {
                    let _ = self
                        .commands
                        .unbounded_send(WorkerCommand::SearchThreads { query, limit: 50 });
                }
            }
            SidebarView::Tasks => {
                self.nav_plane = NavPlane::Control;
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshTasks);
            }
            SidebarView::Stats => {
                self.nav_plane = NavPlane::Control;
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshStats);
            }
            SidebarView::Projects => {
                self.nav_plane = NavPlane::Projects;
                self.sidebar_open = true;
                if self.active_project_id.is_none() {
                    if let Some(first) = self.projects.first() {
                        self.active_project_id = Some(first.id.clone());
                    }
                }
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshProjects);
            }
            SidebarView::Settings => {
                self.nav_plane = NavPlane::Control;
            }
            SidebarView::Infrastructure => {
                self.nav_plane = NavPlane::Infrastructure;
            }
            SidebarView::Account => {
                self.nav_plane = NavPlane::Control;
            }
        }
        cx.notify();
    }

    fn is_chat_view(&self) -> bool {
        self.nav_plane == NavPlane::Data
            && self.sidebar_view == SidebarView::Agent
            && self.agent_tab == AgentTab::Sessions
    }

    fn dropdown_width(&self, key: &'static str) -> Rc<Cell<Pixels>> {
        self.dropdown_widths
            .get(key)
            .cloned()
            .unwrap_or_else(|| Rc::new(Cell::new(px(0.))))
    }

    fn render_management_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.sidebar_view {
            SidebarView::Search => self.render_search_view(cx),
            SidebarView::Tasks => self.render_tasks_view(cx),
            SidebarView::Stats => self.render_stats_view(cx),
            SidebarView::Agent => self.render_agent_view(cx),
            SidebarView::Projects => self.render_projects_view(cx),
            SidebarView::Settings => self.render_settings_view(cx),
            SidebarView::Infrastructure => self.render_infrastructure_view(cx),
            SidebarView::Account => self.render_account_view(cx),
        }
    }

    fn render_root(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let sidebar = self.render_sidebar(cx);
        let main = self.render_management_view(cx);
        // Main area floats as a rounded card above the slightly darker app background.
        let main_card = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .child(main)
            .into_any_element();
        let content = if self.is_chat_view() && self.right_panel_open {
            h_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap_3()
                .child(main_card)
                .child(self.render_right_panel(cx))
                .into_any_element()
        } else {
            h_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(main_card)
                .into_any_element()
        };
        h_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(theme.font_family.clone())
            .text_size(px(14.))
            .p_3()
            .gap_3()
            .child(sidebar)
            .child(content)
            .into_any_element()
    }
}

impl Render for MortenxApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        reset_selectable_text_ids();
        self.render_root(cx)
    }
}

/// Entry point for the desktop application.
pub fn run() {
    let args = Args::parse();
    // Default to concise logs: gpui/gpui-platform probe fonts with a
    // deliberately-missing family and report notification availability at
    // info level on every launch, which is noisy and not an application error.
    // Users can still override with RUST_LOG.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(
            "warn,gpui=error,gpui_platform_macos=error,mortenx_desktop=info",
        )
    });
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
    let (config, root, _config_path) = resolve_desktop_config(args.root, args.config);
    let lang = load_language(&root);
    let tr = messages(lang);
    println!("{}", tf(tr.startup_hint, &[&root.display().to_string()]));
    let config_for_app = config.clone();
    let config_for_worker = config.clone();
    let root_for_app = root.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_theme(ThemeMode::Light, None, cx);
            let bridge = Bridge::spawn(config_for_worker.clone(), root_for_app.clone());
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("mortenx".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(80.), px(60.)),
                    size(px(1440.), px(920.)),
                ))),
                window_min_size: Some(size(px(1020.), px(660.))),
                ..Default::default()
            };
            let cfg = config_for_app.clone();
            let root = root_for_app.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| MortenxApp::new(cfg.clone(), root.clone(), bridge, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
