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
                self.active_thread_title = thread.title.clone();
                self.artifacts = artifacts;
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
                    self.activity.clear();
                    self.todos.clear();
                    self.activity.push(ActivityEntry::new("run", "", model));
                }
            }
            WorkerEvent::Activity { thread_id, entry } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if let Some(existing) = self.activity.iter_mut().find(|e| e.id == entry.id) {
                        *existing = entry;
                    } else {
                        self.activity.push(entry);
                    }
                    if self.activity.len() > 300 {
                        let overflow = self.activity.len() - 300;
                        self.activity.drain(0..overflow);
                    }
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
                    self.mcp_servers = servers;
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
                        let _ =
                            self.commands
                                .unbounded_send(WorkerCommand::RefreshKnowledgeFiles {
                                    knowledge_base_id: id,
                                });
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

    fn reset_conversation(&mut self) {
        let default_title = messages(self.lang).new_conversation.to_string();
        self.active_thread_id = None;
        self.active_thread_title = default_title;
        self.messages.clear();
        self.context_messages.clear();
        self.expanded_context_messages.clear();
        self.expanded_chat_messages.clear();
        self.is_running = false;
        self.active_run_id = None;
        self.run_status = "idle".into();
        self.run_error = None;
        self.usage = None;
        self.activity.clear();
        self.todos.clear();
        self.artifacts.clear();
        self.artifact_preview = None;
        self.run_started_at = None;
        self.error_banner = None;
        self.notice_banner = None;
        self.thread_dialog = None;
        self.pending_approvals.clear();
        self.is_paused = false;
        self.subagents.clear();
    }

    fn start_chat_with_agent(&mut self, agent: AgentItem, cx: &mut Context<Self>) {
        self.active_agent_id = Some(agent.id.clone());
        self.selected_agent_id = Some(agent.id.clone());
        self.active_agent_name = Some(display_agent_name(&agent, messages(self.lang)));
        self.reset_conversation();
        self.sidebar_view = SidebarView::Agent;
        self.agent_tab = AgentTab::Sessions;
        self.nav_plane = NavPlane::Data;
        self.error_banner = None;
        self.notice_banner = None;
        self.thread_dialog = None;
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
        cx.notify();
    }

    fn select_thread(&mut self, thread_id: String, cx: &mut Context<Self>) {
        self.error_banner = None;
        self.thread_dialog = None;
        self.sidebar_view = SidebarView::Agent;
        self.agent_tab = AgentTab::Sessions;
        self.nav_plane = NavPlane::Data;
        self.commands
            .unbounded_send(WorkerCommand::SelectThread { thread_id })
            .ok();
        cx.notify();
    }

    fn clear_agent_form_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = "";
        self.agent_name_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_desc_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_model_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_system_prompt_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_max_turns_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_endpoint_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_remote_agent_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_api_key_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_selected_skills.clear();
        self.agent_selected_knowledge.clear();
    }

    fn open_agent_create(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_agent_id = None;
        self.agent_form_kind = kind.to_string();
        self.clear_agent_form_inputs(window, cx);
        self.show_agent_form = true;
        self.error_banner = None;
        self.notice_banner = None;
        cx.notify();
    }

    fn open_agent_edit(&mut self, agent: AgentItem, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_agent_id = Some(agent.id.clone());
        self.agent_form_kind = if agent.is_proxy() {
            "proxy".into()
        } else {
            "managed".into()
        };
        let set_input = |input: &Entity<InputState>,
                         value: String,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        };
        set_input(&self.agent_name_input, agent.name.clone(), window, cx);
        set_input(
            &self.agent_desc_input,
            agent.description.clone(),
            window,
            cx,
        );
        set_input(&self.agent_model_input, agent.model.clone(), window, cx);
        self.agent_system_prompt_input.update(cx, |s, cx| {
            s.set_value(agent.system_prompt.clone(), window, cx)
        });
        set_input(
            &self.agent_max_turns_input,
            agent.max_turns.to_string(),
            window,
            cx,
        );
        set_input(
            &self.agent_endpoint_input,
            agent.endpoint.clone(),
            window,
            cx,
        );
        set_input(
            &self.agent_remote_agent_input,
            agent.remote_agent.clone(),
            window,
            cx,
        );
        set_input(&self.agent_api_key_input, agent.api_key.clone(), window, cx);
        self.agent_selected_skills = agent.skills.iter().cloned().collect();
        self.agent_selected_knowledge = agent.knowledge_bases.iter().cloned().collect();
        self.show_agent_form = true;
        self.error_banner = None;
        self.notice_banner = None;
        cx.notify();
    }

    fn cancel_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_agent_form = false;
        self.editing_agent_id = None;
        self.clear_agent_form_inputs(window, cx);
        cx.notify();
    }

    fn submit_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tr = messages(self.lang);
        let name = self.agent_name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(tr.agent_name_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        let description = self.agent_desc_input.read(cx).value().trim().to_string();
        let kind = self.agent_form_kind.clone();
        let is_proxy = kind == "proxy";
        let endpoint = self
            .agent_endpoint_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if is_proxy && endpoint.is_empty() {
            self.error_banner = Some(tr.agent_endpoint_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        let mut selected_skills: Vec<String> = self.agent_selected_skills.iter().cloned().collect();
        selected_skills.sort();
        let mut selected_knowledge: Vec<String> =
            self.agent_selected_knowledge.iter().cloned().collect();
        selected_knowledge.sort();
        let mut config = if is_proxy {
            let remote_agent = self
                .agent_remote_agent_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let api_key = self.agent_api_key_input.read(cx).value().trim().to_string();
            serde_json::json!({
                "endpoint": endpoint,
                "remote_agent": remote_agent,
                "api_key": api_key,
            })
        } else {
            let model = self.agent_model_input.read(cx).value().trim().to_string();
            let system_prompt = self
                .agent_system_prompt_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let max_turns = self
                .agent_max_turns_input
                .read(cx)
                .value()
                .trim()
                .parse::<u32>()
                .unwrap_or(50)
                .clamp(1, 1000);
            serde_json::json!({
                "model": model,
                "system_prompt": system_prompt,
                "max_turns": max_turns,
            })
        };
        if let Some(obj) = config.as_object_mut() {
            obj.insert("skills".into(), serde_json::json!(selected_skills));
            obj.insert(
                "knowledge_bases".into(),
                serde_json::json!(selected_knowledge),
            );
        }
        if let Some(id) = self.editing_agent_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::UpdateAgent {
                    id,
                    name,
                    description,
                    kind,
                    config,
                })
                .ok();
        } else {
            self.commands
                .unbounded_send(WorkerCommand::CreateAgent {
                    name,
                    description,
                    kind,
                    config,
                })
                .ok();
        }
        self.show_agent_form = false;
        self.editing_agent_id = None;
        self.clear_agent_form_inputs(window, cx);
        self.error_banner = None;
        self.notice_banner = None;
        cx.notify();
    }

    fn delete_agent(&mut self, id: String, cx: &mut Context<Self>) {
        if self.editing_agent_id.as_deref() == Some(id.as_str()) {
            self.show_agent_form = false;
            self.editing_agent_id = None;
        }
        self.error_banner = None;
        self.notice_banner = None;
        self.commands
            .unbounded_send(WorkerCommand::DeleteAgent { id })
            .ok();
        cx.notify();
    }

    fn toggle_sidebar_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_search_open {
            self.sidebar_search_open = false;
            self.thread_search_focused = false;
            self.thread_search_query.clear();
            self.thread_search
                .update(cx, |s, cx| s.set_value("", window, cx));
        } else {
            if !self.is_chat_view() {
                self.sidebar_view = SidebarView::Agent;
                self.agent_tab = AgentTab::Sessions;
                self.nav_plane = NavPlane::Data;
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
            }
            self.sidebar_open = true;
            self.sidebar_search_open = true;
            self.thread_search_focused = false;
            self.error_banner = None;
        }
        cx.notify();
    }

    fn open_thread_dialog(
        &mut self,
        dialog: ThreadDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tr = messages(self.lang);
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(tr.thread_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        };
        self.error_banner = None;
        self.notice_banner = None;
        match dialog {
            ThreadDialog::Rename => {
                let title = self.active_thread_title.clone();
                self.rename_input
                    .update(cx, |state, cx| state.set_value(title, window, cx));
            }
            ThreadDialog::Fork => {
                self.fork_title_input
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.fork_max_input
                    .update(cx, |state, cx| state.set_value("", window, cx));
            }
            ThreadDialog::Export => {
                self.export_format = "markdown".into();
                let path = format!("exports/{thread_id}.md");
                self.export_path_input
                    .update(cx, |state, cx| state.set_value(path, window, cx));
            }
        }
        self.thread_dialog = Some(dialog);
        cx.notify();
    }

    fn cancel_thread_dialog(&mut self, cx: &mut Context<Self>) {
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    fn submit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(messages(self.lang).thread_required.into());
            cx.notify();
            return;
        };
        let title = self.rename_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.error_banner = Some(messages(self.lang).thread_title_required.into());
            cx.notify();
            return;
        }
        self.commands
            .unbounded_send(WorkerCommand::RenameThread { thread_id, title })
            .ok();
        self.rename_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    fn submit_fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(messages(self.lang).thread_required.into());
            cx.notify();
            return;
        };
        let title = self.fork_title_input.read(cx).value().trim().to_string();
        let max_raw = self.fork_max_input.read(cx).value().trim().to_string();
        let max_messages = if max_raw.is_empty() {
            None
        } else {
            match max_raw.parse::<usize>() {
                Ok(n) if n > 0 => Some(n),
                _ => {
                    self.error_banner = Some(messages(self.lang).fork_max_invalid.into());
                    cx.notify();
                    return;
                }
            }
        };
        self.commands
            .unbounded_send(WorkerCommand::ForkThread {
                thread_id,
                title: if title.is_empty() { None } else { Some(title) },
                max_messages,
            })
            .ok();
        self.fork_title_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.fork_max_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    fn submit_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(messages(self.lang).thread_required.into());
            cx.notify();
            return;
        };
        let output = self.export_path_input.read(cx).value().trim().to_string();
        if output.is_empty() {
            self.error_banner = Some(messages(self.lang).export_path_required.into());
            cx.notify();
            return;
        }
        self.commands
            .unbounded_send(WorkerCommand::ExportThread {
                thread_id,
                format: self.export_format.clone(),
                output,
            })
            .ok();
        self.export_path_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    fn toggle_export_format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.export_format == "json" {
            "markdown"
        } else {
            "json"
        };
        self.export_format = next.into();
        let current = self.export_path_input.read(cx).value().to_string();
        let updated = if next == "json" {
            if let Some(stem) = current.strip_suffix(".md") {
                format!("{stem}.json")
            } else if current.ends_with(".json") {
                current.clone()
            } else {
                format!("{current}.json")
            }
        } else if let Some(stem) = current.strip_suffix(".json") {
            format!("{stem}.md")
        } else if current.ends_with(".md") {
            current.clone()
        } else {
            format!("{current}.md")
        };
        self.export_path_input
            .update(cx, |state, cx| state.set_value(updated, window, cx));
        cx.notify();
    }

    fn submit_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.task_name.read(cx).value().trim().to_string();
        let schedule = self.task_schedule.read(cx).value().trim().to_string();
        if name.is_empty() || schedule.is_empty() {
            self.error_banner = Some(messages(self.lang).task_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        let prompt = self.task_prompt.read(cx).value().trim().to_string();
        let model = self.task_model.read(cx).value().trim().to_string();
        self.commands
            .unbounded_send(WorkerCommand::CreateTask {
                name,
                schedule,
                prompt,
                description: String::new(),
                model: if model.is_empty() { None } else { Some(model) },
            })
            .ok();
        self.task_name
            .update(cx, |state, cx| state.clean(window, cx));
        self.task_schedule
            .update(cx, |state, cx| state.clean(window, cx));
        self.task_model
            .update(cx, |state, cx| state.clean(window, cx));
        self.task_prompt
            .update(cx, |state, cx| state.clean(window, cx));
        self.show_task_form = false;
        self.error_banner = None;
        cx.notify();
    }

    fn delete_thread(&mut self, thread_id: String, cx: &mut Context<Self>) {
        self.error_banner = None;
        self.notice_banner = None;
        self.thread_project_menu = None;
        if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
            self.thread_dialog = None;
        }
        self.commands
            .unbounded_send(WorkerCommand::DeleteThread { thread_id })
            .ok();
        cx.notify();
    }

    fn send_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_running {
            return;
        }
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.active_thread_id.is_none() && self.active_agent_id.is_none() {
            self.error_banner = Some(messages(self.lang).agent_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        self.composer
            .update(cx, |state, cx| state.clean(window, cx));
        self.error_banner = None;
        self.run_error = None;
        self.usage = None;
        self.activity.clear();
        self.todos.clear();
        self.artifact_preview = None;
        self.is_running = true;
        self.is_paused = false;
        self.pending_approvals.clear();
        self.run_status = "starting".into();
        self.run_started_at = Some(Instant::now());
        let model = self.selected_model().map(|m| m.name.clone());
        let agent_id = self
            .agent_scope_id()
            .or_else(|| self.active_agent_id.clone());
        self.commands
            .unbounded_send(WorkerCommand::SendMessage {
                thread_id: self.active_thread_id.clone(),
                text,
                model,
                agent_id,
            })
            .ok();
        self.message_scroll.scroll_to_bottom();
        cx.notify();
    }

    fn cancel_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run_id) = self.active_run_id.clone() {
            self.run_status = "cancelling".into();
            self.commands
                .unbounded_send(WorkerCommand::CancelRun { run_id })
                .ok();
            cx.notify();
        }
    }

    fn pause_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run_id) = self.active_run_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::PauseRun { run_id })
                .ok();
            self.is_paused = true;
            self.run_status = "paused".into();
            cx.notify();
        }
    }

    fn resume_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run_id) = self.active_run_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::ResumeRun { run_id })
                .ok();
            self.is_paused = false;
            self.run_status = "running".into();
            cx.notify();
        }
    }

    fn resolve_approval(&mut self, approval_id: String, approved: bool, cx: &mut Context<Self>) {
        self.commands
            .unbounded_send(WorkerCommand::ResolveApproval {
                approval_id,
                approved,
            })
            .ok();
        self.error_banner = None;
        cx.notify();
    }

    fn approve_all_approvals(&mut self, cx: &mut Context<Self>) {
        let run_id = self
            .active_run_id
            .clone()
            .or_else(|| self.pending_approvals.first().map(|a| a.run_id.clone()));
        if let Some(run_id) = run_id {
            self.commands
                .unbounded_send(WorkerCommand::ApproveAllApprovals { run_id })
                .ok();
            self.error_banner = None;
            cx.notify();
        }
    }

    fn submit_auth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tr = messages(self.lang);
        let password = self.auth_password_input.read(cx).value().to_string();
        if password.trim().is_empty() {
            self.error_banner = Some(tr.auth_required_fields.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        match self.auth_mode {
            AuthMode::Login => {
                let identifier = self
                    .auth_identifier_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                if identifier.is_empty() {
                    self.error_banner = Some(tr.auth_required_fields.into());
                    self.notice_banner = None;
                    cx.notify();
                    return;
                }
                self.commands
                    .unbounded_send(WorkerCommand::Login {
                        identifier,
                        password,
                    })
                    .ok();
                self.auth_password_input
                    .update(cx, |s, cx| s.clean(window, cx));
            }
            AuthMode::Register => {
                let username = self
                    .auth_identifier_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                let email = self.auth_email_input.read(cx).value().trim().to_string();
                if username.is_empty() || email.is_empty() {
                    self.error_banner = Some(tr.auth_required_fields.into());
                    self.notice_banner = None;
                    cx.notify();
                    return;
                }
                let display_name = self
                    .auth_display_name_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                self.commands
                    .unbounded_send(WorkerCommand::Register {
                        username,
                        email,
                        password,
                        display_name: if display_name.is_empty() {
                            None
                        } else {
                            Some(display_name)
                        },
                    })
                    .ok();
                self.auth_password_input
                    .update(cx, |s, cx| s.clean(window, cx));
            }
        }
        self.error_banner = None;
        cx.notify();
    }

    fn logout(&mut self, cx: &mut Context<Self>) {
        self.commands.unbounded_send(WorkerCommand::Logout).ok();
        self.notice_banner = None;
        self.error_banner = None;
        cx.notify();
    }

    fn discover_acp_agents(&mut self, cx: &mut Context<Self>) {
        self.discovering_acp = true;
        self.error_banner = None;
        self.notice_banner = None;
        self.commands
            .unbounded_send(WorkerCommand::DiscoverAcpAgents)
            .ok();
        cx.notify();
    }

    fn add_acp_candidate(&mut self, candidate: AcpCandidateItem, cx: &mut Context<Self>) {
        let command = if candidate.executable.trim().is_empty() {
            candidate.command.clone()
        } else {
            candidate.executable.clone()
        };
        self.commands
            .unbounded_send(WorkerCommand::CreateAgent {
                name: candidate.name.clone(),
                description: "ACP proxy agent".into(),
                kind: "proxy".into(),
                config: serde_json::json!({
                    "protocol": "acp",
                    "command": command,
                    "args": candidate.args,
                    "env": {},
                }),
            })
            .ok();
        self.notice_banner = Some(tf(messages(self.lang).acp_added, &[&candidate.name]));
        self.error_banner = None;
        cx.notify();
    }

    fn clear_skill_form_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = "";
        self.skill_name
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_desc
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_license_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_compat_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_allowed_tools_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_body
            .update(cx, |s, cx| s.set_value(empty, window, cx));
    }

    fn open_skill_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_skill_name = None;
        self.clear_skill_form_inputs(window, cx);
        self.show_skill_form = true;
        self.error_banner = None;
        cx.notify();
    }

    fn open_skill_edit(&mut self, skill: SkillInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_skill_name = Some(skill.name.clone());
        self.skill_name
            .update(cx, |s, cx| s.set_value(skill.name.clone(), window, cx));
        self.skill_desc.update(cx, |s, cx| {
            s.set_value(skill.description.clone(), window, cx)
        });
        self.skill_license_input
            .update(cx, |s, cx| s.set_value(skill.license.clone(), window, cx));
        self.skill_compat_input.update(cx, |s, cx| {
            s.set_value(skill.compatibility.clone(), window, cx)
        });
        self.skill_allowed_tools_input.update(cx, |s, cx| {
            s.set_value(skill.allowed_tools.join(", "), window, cx)
        });
        self.skill_body
            .update(cx, |s, cx| s.set_value(skill.body.clone(), window, cx));
        self.show_skill_form = true;
        self.error_banner = None;
        cx.notify();
    }

    fn submit_skill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tr = messages(self.lang);
        let name = self.skill_name.read(cx).value().trim().to_string();
        let description = self.skill_desc.read(cx).value().trim().to_string();
        let body = self.skill_body.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(tr.skill_required.into());
            cx.notify();
            return;
        }
        if description.is_empty() {
            self.error_banner = Some(tr.skill_desc_required.into());
            cx.notify();
            return;
        }
        let license = self.skill_license_input.read(cx).value().trim().to_string();
        let compatibility = self.skill_compat_input.read(cx).value().trim().to_string();
        let allowed_tools: Vec<String> = self
            .skill_allowed_tools_input
            .read(cx)
            .value()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let agent_id = self.agent_scope_id();
        if let Some(original_name) = self.editing_skill_name.clone() {
            self.commands
                .unbounded_send(WorkerCommand::UpdateSkill {
                    agent_id,
                    original_name,
                    name,
                    description,
                    body,
                    allowed_tools,
                    license: (!license.is_empty()).then_some(license),
                    compatibility: (!compatibility.is_empty()).then_some(compatibility),
                })
                .ok();
        } else {
            self.commands
                .unbounded_send(WorkerCommand::CreateSkill {
                    agent_id,
                    name,
                    description,
                    body,
                    allowed_tools,
                    license: (!license.is_empty()).then_some(license),
                    compatibility: (!compatibility.is_empty()).then_some(compatibility),
                })
                .ok();
        }
        self.clear_skill_form_inputs(window, cx);
        self.show_skill_form = false;
        self.editing_skill_name = None;
        self.error_banner = None;
        cx.notify();
    }

    fn submit_knowledge_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.kb_name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(messages(self.lang).kb_name_required.into());
            cx.notify();
            return;
        }
        let description = self.kb_desc_input.read(cx).value().trim().to_string();
        self.commands
            .unbounded_send(WorkerCommand::CreateKnowledgeBase { name, description })
            .ok();
        self.kb_name_input.update(cx, |s, cx| s.clean(window, cx));
        self.kb_desc_input.update(cx, |s, cx| s.clean(window, cx));
        self.show_knowledge_form = false;
        self.error_banner = None;
        cx.notify();
    }

    fn delete_knowledge_base(&mut self, id: String, cx: &mut Context<Self>) {
        if self.active_knowledge_id.as_deref() == Some(id.as_str()) {
            self.active_knowledge_id = None;
            self.knowledge_files.clear();
            self.knowledge_preview = None;
        }
        self.commands
            .unbounded_send(WorkerCommand::DeleteKnowledgeBase { id })
            .ok();
        cx.notify();
    }

    fn select_knowledge_base(&mut self, id: String, cx: &mut Context<Self>) {
        self.active_knowledge_id = Some(id.clone());
        self.knowledge_files.clear();
        self.knowledge_preview = None;
        self.commands
            .unbounded_send(WorkerCommand::RefreshKnowledgeFiles {
                knowledge_base_id: id,
            })
            .ok();
        self.error_banner = None;
        cx.notify();
    }

    fn submit_knowledge_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kb_id) = self.active_knowledge_id.clone() else {
            return;
        };
        let path = self.kb_file_path_input.read(cx).value().trim().to_string();
        if path.is_empty() {
            self.error_banner = Some(messages(self.lang).kb_file_path_required.into());
            cx.notify();
            return;
        }
        let content = self.kb_file_content.read(cx).value().to_string();
        self.commands
            .unbounded_send(WorkerCommand::AddKnowledgeFile {
                knowledge_base_id: kb_id,
                path,
                content,
            })
            .ok();
        self.kb_file_path_input
            .update(cx, |s, cx| s.clean(window, cx));
        self.kb_file_content.update(cx, |s, cx| s.clean(window, cx));
        self.error_banner = None;
        cx.notify();
    }

    fn pick_knowledge_file(&mut self, cx: &mut Context<Self>) {
        if let Some(kb_id) = self.active_knowledge_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::PickKnowledgeFile {
                    knowledge_base_id: kb_id,
                })
                .ok();
            self.error_banner = None;
            cx.notify();
        }
    }

    fn delete_knowledge_file(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(kb_id) = self.active_knowledge_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::DeleteKnowledgeFile {
                    knowledge_base_id: kb_id,
                    path,
                })
                .ok();
            self.error_banner = None;
            cx.notify();
        }
    }

    fn open_knowledge_file(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(kb_id) = self.active_knowledge_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::ReadKnowledgeFile {
                    knowledge_base_id: kb_id,
                    path,
                })
                .ok();
            cx.notify();
        }
    }

    fn submit_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.memory_input.read(cx).value().trim().to_string();
        if content.is_empty() {
            return;
        }
        let category = self.memory_category.read(cx).value().trim().to_string();
        let agent_id = self.agent_scope_id();
        self.commands
            .unbounded_send(WorkerCommand::AddMemory {
                agent_id,
                content,
                category: if category.is_empty() {
                    None
                } else {
                    Some(category)
                },
            })
            .ok();
        self.memory_input.update(cx, |s, cx| s.clean(window, cx));
        self.memory_category.update(cx, |s, cx| s.clean(window, cx));
        self.error_banner = None;
        cx.notify();
    }

    fn submit_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.project_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(messages(self.lang).project_required.into());
            cx.notify();
            return;
        }
        let description = self.project_desc.read(cx).value().trim().to_string();
        self.commands
            .unbounded_send(WorkerCommand::CreateProject { name, description })
            .ok();
        self.project_name.update(cx, |s, cx| s.clean(window, cx));
        self.project_desc.update(cx, |s, cx| s.clean(window, cx));
        self.show_project_form = false;
        self.error_banner = None;
        cx.notify();
    }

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

    fn nav_items_for_plane(
        &self,
        tr: &'static Messages,
    ) -> Vec<(
        SidebarView,
        Option<AgentTab>,
        &'static str,
        &'static str,
        IconName,
    )> {
        match self.nav_plane {
            NavPlane::Data => vec![(
                SidebarView::Search,
                None,
                "Search",
                tr.nav_search,
                IconName::Search,
            )],
            NavPlane::Agents => Vec::new(),
            NavPlane::Control => vec![
                (
                    SidebarView::Agent,
                    Some(AgentTab::Skills),
                    "Skills",
                    tr.nav_skills_library,
                    IconName::BookOpen,
                ),
                (
                    SidebarView::Agent,
                    Some(AgentTab::Knowledge),
                    "Knowledge",
                    tr.nav_knowledge_base,
                    IconName::HardDrive,
                ),
                (
                    SidebarView::Agent,
                    Some(AgentTab::Mcp),
                    "Mcp",
                    tr.nav_mcp_settings,
                    IconName::SquareTerminal,
                ),
                (
                    SidebarView::Tasks,
                    None,
                    "Tasks",
                    tr.nav_tasks,
                    IconName::Calendar,
                ),
                (
                    SidebarView::Stats,
                    None,
                    "Stats",
                    tr.nav_stats,
                    IconName::ChartPie,
                ),
                (
                    SidebarView::Settings,
                    None,
                    "Settings",
                    tr.nav_settings,
                    IconName::Settings,
                ),
                (
                    SidebarView::Account,
                    None,
                    "Account",
                    tr.nav_account,
                    IconName::User,
                ),
            ],
            NavPlane::Projects => Vec::new(),
            NavPlane::Infrastructure => Vec::new(),
        }
    }

    fn dropdown_width(&self, key: &'static str) -> Rc<Cell<Pixels>> {
        self.dropdown_widths
            .get(key)
            .cloned()
            .unwrap_or_else(|| Rc::new(Cell::new(px(0.))))
    }

    fn render_start_chat_button(
        &self,
        id: &'static str,
        primary: bool,
        full_width: bool,
        show_label: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tr = messages(self.lang);
        let app = cx.entity();
        let agents = self.agents.clone();
        let current_id = self.active_agent_id.clone();
        let mut button = Button::new(id).small().icon(IconName::Plus);
        button = if primary {
            button.primary()
        } else {
            button.outline()
        };
        button = if full_width { button.w_full() } else { button };
        button = if show_label {
            button.label(tr.new_chat)
        } else {
            button.tooltip(tr.new_chat).accessibility_label(tr.new_chat)
        };
        let trigger_width = self.dropdown_width(id);
        let width_prepaint = trigger_width.clone();
        let dropdown = button.dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
            let width = trigger_width.get();
            let menu = if show_label && width > px(0.) {
                menu.min_w(width).max_w(width)
            } else {
                menu.min_w(px(200.))
            };
            if agents.is_empty() {
                return menu.item(PopupMenuItem::new(tr.start_chat_no_agent).disabled(true));
            }
            agents.iter().fold(menu, |menu, agent| {
                let agent = agent.clone();
                let app = app.clone();
                let checked = current_id.as_deref() == Some(agent.id.as_str());
                let icon = if agent.is_proxy() {
                    IconName::Network
                } else {
                    IconName::Bot
                };
                let label = display_agent_name(&agent, tr);
                menu.item(
                    PopupMenuItem::new(label)
                        .icon(Icon::new(icon).xsmall())
                        .checked(checked)
                        .on_click(move |_, _, cx| {
                            app.update(cx, |this, cx| {
                                this.start_chat_with_agent(agent.clone(), cx);
                            });
                        }),
                )
            })
        });
        div()
            .when(full_width, |this| this.w_full())
            .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
            .child(dropdown)
            .into_any_element()
    }

    fn render_plane_dropdown(
        &self,
        id: &'static str,
        icon_only: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tr = messages(self.lang);
        let theme = cx.theme().clone();
        let current = self.nav_plane;
        let (icon, label) = match current {
            NavPlane::Data => (IconName::Inbox, tr.plane_data),
            NavPlane::Agents => (IconName::Bot, tr.plane_agents),
            NavPlane::Control => (IconName::Cpu, tr.plane_control),
            NavPlane::Projects => (IconName::Folder, tr.plane_projects),
            NavPlane::Infrastructure => (IconName::HardDrive, tr.plane_infrastructure),
        };
        let app = cx.entity();
        let trigger_width = self.dropdown_width("plane-switcher");
        let width_prepaint = trigger_width.clone();
        let mut trigger = Button::new(id).ghost().xsmall().icon(icon);
        trigger = trigger.when(!icon_only, |this| this.label(label).dropdown_caret(true));
        trigger = trigger.accessibility_label(tr.plane_switch);
        let trigger = div()
            .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
            .child(trigger);
        HoverCard::new(SharedString::from(format!("plane-hover:{id}")))
            .anchor(Anchor::TopRight)
            .open_delay(Duration::from_millis(0))
            .close_delay(Duration::from_millis(150))
            .appearance(false)
            .trigger(trigger)
            .content(move |_, _, _| {
                let width = trigger_width.get();
                let width = if width > px(0.) { width } else { px(96.) };
                let mut menu = v_flex()
                    .id("plane-menu-content")
                    .test_support()
                    .w(width)
                    .p_0p5()
                    .gap_0p5()
                    .rounded(theme.radius)
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border);
                let options = [
                    (NavPlane::Data, "plane-option-data", tr.plane_data),
                    (NavPlane::Agents, "plane-option-agents", tr.plane_agents),
                    (NavPlane::Control, "plane-option-control", tr.plane_control),
                    (
                        NavPlane::Projects,
                        "plane-option-projects",
                        tr.plane_projects,
                    ),
                    (
                        NavPlane::Infrastructure,
                        "plane-option-infrastructure",
                        tr.plane_infrastructure,
                    ),
                ];
                for (plane, item_id, item_label) in options {
                    let selected = current == plane;
                    let item_app = app.clone();
                    menu = menu.child(
                        h_flex()
                            .id(item_id)
                            .test_support()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme.radius)
                            .when(selected, |this| this.bg(theme.list_active))
                            .hover(|this| this.bg(theme.list_hover))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                item_app.update(cx, |this, cx| {
                                    this.switch_plane(plane, cx);
                                });
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .text_ellipsis()
                                    .child(item_label),
                            )
                            .when(selected, |this| {
                                this.child(
                                    Icon::new(IconName::Check)
                                        .xsmall()
                                        .text_color(theme.primary),
                                )
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn render_project_browser(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let projects = self.projects.clone();
        let active = self.active_project_id.clone();
        let mut list = v_flex()
            .id("project-browser-list")
            .flex_1()
            .min_h_0()
            .gap_1()
            .px_2()
            .overflow_y_scrollbar();
        if projects.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.no_projects),
            );
        }
        for project in projects {
            let selected = active.as_deref() == Some(project.id.as_str());
            let pid = project.id.clone();
            let trashed = project.trashed_at.is_some();
            let status_label = if trashed {
                tr.project_trashed.to_string()
            } else if project.status == "archived" {
                tr.project_archived.to_string()
            } else {
                tr.project_active.to_string()
            };
            let status_color = if trashed {
                theme.danger
            } else if project.status == "archived" {
                theme.warning
            } else {
                theme.success
            };
            let row_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.transparent
            };
            let row_fg = if selected {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let hover_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.list_hover
            };
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!(
                        "sidebar-project-{}",
                        project.id
                    )))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(SharedString::from(project.name.clone()))
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(row_bg)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.active_project_id = Some(pid.clone());
                        this.show_project_form = false;
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::Folder).small().text_color(if selected {
                        row_fg
                    } else {
                        theme.primary
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if selected {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(row_fg)
                                    .text_ellipsis()
                                    .child(project.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if selected {
                                        row_fg.opacity(0.75)
                                    } else {
                                        status_color
                                    })
                                    .text_ellipsis()
                                    .child(format!(
                                        "{} · {}",
                                        status_label,
                                        short_time(&project.updated_at)
                                    )),
                            ),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_2()
            .pt_1()
            .child(
                div().px_3().child(
                    Button::new("new-project")
                        .primary()
                        .w_full()
                        .icon(IconName::Plus)
                        .label(tr.new_project)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.show_project_form = !this.show_project_form;
                            cx.notify();
                        })),
                ),
            )
            .child(list)
            .into_any_element()
    }

    fn render_agent_browser(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let agents = self.agents.clone();
        let selected = self.selected_agent_id.clone();
        let mut list = v_flex()
            .id("agent-browser-list")
            .flex_1()
            .min_h_0()
            .gap_1()
            .px_2()
            .overflow_y_scrollbar();
        if agents.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.agents_empty),
            );
        }
        for agent in agents {
            let is_selected = selected.as_deref() == Some(agent.id.as_str());
            let is_proxy = agent.is_proxy();
            let accent = if is_proxy {
                theme.warning
            } else {
                theme.primary
            };
            let icon = if is_proxy {
                IconName::Network
            } else {
                IconName::Bot
            };
            let kind_label = if is_proxy {
                tr.agent_proxy_label
            } else {
                tr.agent_managed_label
            };
            let aid = agent.id.clone();
            let row_bg = if is_selected {
                theme.sidebar_accent
            } else {
                theme.transparent
            };
            let row_fg = if is_selected {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let hover_bg = if is_selected {
                theme.sidebar_accent
            } else {
                theme.list_hover
            };
            let subtitle = format!("{} · {}", kind_label, short_time(&agent.updated_at));
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("sidebar-agent-{}", agent.id)))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(SharedString::from(display_agent_name(&agent, tr)))
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(row_bg)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.selected_agent_id = Some(aid.clone());
                        this.show_agent_form = false;
                        this.memory_query_text.clear();
                        this.refresh_scope_resources(cx);
                    }))
                    .child(Icon::new(icon).small().text_color(if is_selected {
                        row_fg
                    } else {
                        accent
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .text_sm()
                                            .font_weight(if is_selected {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(row_fg)
                                            .text_ellipsis()
                                            .child(display_agent_name(&agent, tr)),
                                    )
                                    .when(agent.is_builtin, |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .px_1()
                                                .rounded_full()
                                                .bg(theme.primary.opacity(0.15))
                                                .text_color(theme.primary)
                                                .child(tr.default_badge),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if is_selected {
                                        row_fg.opacity(0.75)
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .text_ellipsis()
                                    .child(subtitle),
                            ),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_2()
            .pt_1()
            .child(
                div().px_3().child(
                    Button::new("new-agent-sidebar")
                        .primary()
                        .w_full()
                        .icon(IconName::Plus)
                        .label(tr.agent_new)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_agent_create("managed", window, cx);
                        })),
                ),
            )
            .child(list)
            .into_any_element()
    }

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.sidebar_open {
            return self.render_sidebar_rail(cx);
        }
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let nav_items = self.nav_items_for_plane(tr);

        let mut nav = v_flex().gap_1().px_2();
        for (view, tab, key, label, icon) in nav_items {
            if view == SidebarView::Search
                && self.nav_plane == NavPlane::Data
                && self.sidebar_search_open
            {
                nav = nav.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .h(px(34.))
                        .px_3()
                        .rounded(theme.radius)
                        .bg(theme.sidebar_accent)
                        .child(
                            div()
                                .w(px(20.))
                                .h(px(20.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(px(16.))
                                        .text_color(theme.sidebar_accent_foreground),
                                ),
                        )
                        .child({
                            let show_placeholder = !self.thread_search_focused
                                && self.thread_search.read(cx).value().is_empty();
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Input::new(&self.thread_search)
                                        .id("thread-search-input")
                                        .small()
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .text_color(theme.sidebar_accent_foreground),
                                )
                                .when(show_placeholder, |this| {
                                    this.child(
                                        div()
                                            .id("thread-search-placeholder")
                                            .test_support()
                                            .absolute()
                                            .top(px(0.))
                                            .bottom(px(0.))
                                            .left(px(0.))
                                            .right(px(0.))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    let focus = this
                                                        .thread_search
                                                        .read(cx)
                                                        .focus_handle(cx);
                                                    focus.focus(window, cx);
                                                    this.thread_search_focused = true;
                                                    cx.notify();
                                                },
                                            ))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(
                                                        theme
                                                            .sidebar_accent_foreground
                                                            .opacity(0.35),
                                                    )
                                                    .child(tr.search_chats),
                                            ),
                                    )
                                })
                        })
                        .child(
                            Button::new("close-sidebar-search")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .tooltip(tr.close_search)
                                .accessibility_label(tr.close_search)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_sidebar_search(window, cx);
                                })),
                        ),
                );
                continue;
            }
            let selected = if view == SidebarView::Search && self.nav_plane == NavPlane::Data {
                self.sidebar_search_open
            } else {
                match tab {
                    Some(tab) => self.sidebar_view == SidebarView::Agent && self.agent_tab == tab,
                    None => self.sidebar_view == view,
                }
            };
            let item_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.transparent
            };
            let item_fg = if selected {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let hover_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.list_hover
            };
            nav = nav.child(
                h_flex()
                    .id(SharedString::from(format!("nav-{key}")))
                    .role(Role::Button)
                    .aria_label(SharedString::from(label))
                    .test_support()
                    .w_full()
                    .items_center()
                    .justify_start()
                    .gap_2()
                    .h(px(34.))
                    .px_3()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .bg(item_bg)
                    .text_color(item_fg)
                    .font_weight(if selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .hover(move |this| this.bg(hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if view == SidebarView::Search && this.nav_plane == NavPlane::Data {
                            this.toggle_sidebar_search(window, cx);
                        } else if let Some(tab) = tab {
                            this.open_agent_tab(tab, cx);
                        } else {
                            this.open_sidebar_view(view, cx);
                        }
                    }))
                    // Fixed-width icon slot keeps every icon centered on the same
                    // vertical axis and every label starting at the same x.
                    .child(
                        div()
                            .id(SharedString::from(format!("nav-icon-{key}")))
                            .test_support()
                            .w(px(20.))
                            .h(px(20.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(16.)).text_color(item_fg)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("nav-text-{key}")))
                            .test_support()
                            .text_sm()
                            .font_weight(if selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(item_fg)
                            .child(label),
                    ),
            );
        }

        let mut sidebar = v_flex()
            .w(px(272.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .text_color(theme.sidebar_foreground);

        let plane_dropdown = self.render_plane_dropdown("plane-switcher", false, cx);
        // Brand header
        sidebar = sidebar.child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .pt_4()
                .pb_3()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .size(px(30.))
                                .rounded(theme.radius_lg)
                                .bg(theme.primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Bot)
                                        .small()
                                        .text_color(theme.primary_foreground),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_0()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .child("mortenx"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(tr.app_tagline),
                                ),
                        ),
                )
                .child(
                    h_flex().items_center().gap_1().child(plane_dropdown).child(
                        Button::new("toggle-sidebar")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelLeftClose)
                            .tooltip(tr.collapse_sidebar)
                            .accessibility_label(tr.collapse_sidebar)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.sidebar_open = false;
                                cx.notify();
                            })),
                    ),
                ),
        );

        if self.nav_plane == NavPlane::Projects {
            sidebar = sidebar.child(self.render_project_browser(cx));
        } else if self.nav_plane == NavPlane::Agents {
            sidebar = sidebar.child(self.render_agent_browser(cx));
        } else {
            sidebar = sidebar.child(nav).child(div().my_2());

            if self.is_chat_view() {
                sidebar = sidebar.child(
                    div()
                        .px_3()
                        .pb_2()
                        .child(self.render_start_chat_button("new-chat", true, true, true, cx)),
                );
                let query = self.thread_search_query.trim().to_lowercase();
                let threads: Vec<ThreadSummary> = self
                    .threads
                    .iter()
                    .filter(|t| {
                        let title = display_thread_title(&t.title, tr).to_lowercase();
                        query.is_empty() || title.contains(&query)
                    })
                    .cloned()
                    .collect();
                let active_id = self.active_thread_id.clone();
                let running_id = if self.is_running {
                    self.active_thread_id.clone()
                } else {
                    None
                };

                let mut list = v_flex()
                    .id("thread-list")
                    .gap_1()
                    .px_2()
                    .overflow_y_scrollbar();
                if threads.is_empty() {
                    list = list.child(
                        div()
                            .px_3()
                            .py_4()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if query.is_empty() {
                                tr.no_conversations
                            } else {
                                tr.no_matching_conversations
                            }),
                    );
                }
                for thread in threads {
                    let selected = active_id.as_deref() == Some(thread.id.as_str());
                    let is_running_thread = running_id.as_deref() == Some(thread.id.as_str());
                    let row_bg = if selected {
                        theme.sidebar_accent
                    } else {
                        theme.transparent
                    };
                    let row_fg = if selected {
                        theme.sidebar_accent_foreground
                    } else {
                        theme.sidebar_foreground
                    };
                    let row_hover = theme.list_hover;
                    let tid = thread.id.clone();
                    let tid_del = thread.id.clone();
                    let tid_move = thread.id.clone();
                    let menu_open = self.thread_project_menu.as_deref() == Some(thread.id.as_str());
                    let project_label = thread
                        .project_id
                        .as_ref()
                        .and_then(|pid| self.projects.iter().find(|p| &p.id == pid))
                        .map(|p| p.name.clone());
                    let updated = short_time(&thread.updated_at);
                    let subtitle = if is_running_thread {
                        tf(tr.working_elapsed, &[&updated])
                    } else {
                        updated
                    };
                    let subtitle = match project_label {
                        Some(name) => format!("{subtitle} · {name}"),
                        None => subtitle,
                    };
                    let row_group = SharedString::from(format!("thread-group-{}", thread.id));
                    list =
                        list.child(
                            h_flex()
                                .id(SharedString::from(format!("thread-row-{}", thread.id)))
                                .group(row_group.clone())
                                .w_full()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_2()
                                .rounded(theme.radius)
                                .border_1()
                                .border_color(if selected {
                                    theme.list_active_border
                                } else {
                                    theme.transparent
                                })
                                .bg(row_bg)
                                .text_color(row_fg)
                                .hover(move |this| this.bg(row_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    this.select_thread(tid.clone(), cx);
                                }))
                                .child(
                                    div().flex_1().min_w_0().overflow_hidden().child(
                                        v_flex()
                                            .gap_0()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(if selected {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_ellipsis()
                                                    .child(display_thread_title(&thread.title, tr)),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(if selected {
                                                        row_fg.opacity(0.75)
                                                    } else {
                                                        theme.muted_foreground
                                                    })
                                                    .text_ellipsis()
                                                    .child(subtitle),
                                            ),
                                    ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_0()
                                        .flex_shrink_0()
                                        .when(selected, |this| this.visible())
                                        .when(!selected, |this| {
                                            this.invisible()
                                                .group_hover(row_group, |style| style.visible())
                                        })
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "move-{}",
                                                thread.id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .min_w(px(26.))
                                            .min_h(px(26.))
                                            .icon(IconName::Folder)
                                            .tooltip(tr.move_to_project)
                                            .accessibility_label(tr.move_to_project)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                cx.stop_propagation();
                                                if this.thread_project_menu.as_deref()
                                                    == Some(tid_move.as_str())
                                                {
                                                    this.thread_project_menu = None;
                                                } else {
                                                    this.thread_project_menu =
                                                        Some(tid_move.clone());
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "del-{}",
                                                thread.id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .min_w(px(26.))
                                            .min_h(px(26.))
                                            .icon(IconName::Delete)
                                            .tooltip(tr.delete_chat)
                                            .accessibility_label(tr.delete_chat)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                cx.stop_propagation();
                                                this.delete_thread(tid_del.clone(), cx);
                                            })),
                                        ),
                                ),
                        );
                    if menu_open {
                        let current_project = thread.project_id.clone();
                        let mut menu = v_flex()
                            .gap_1()
                            .mx_2()
                            .mb_2()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border);
                        menu = menu.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.move_to_project),
                        );
                        // Move out of any project.
                        let out_tid = thread.id.clone();
                        let is_none = current_project.is_none();
                        menu = menu.child(
                            Button::new(SharedString::from(format!(
                                "move-thread-none-{}",
                                thread.id
                            )))
                            .ghost()
                            .xsmall()
                            .w_full()
                            .label(if is_none {
                                format!("{} · {}", tr.no_project, tr.project_current_badge)
                            } else {
                                tr.no_project.to_string()
                            })
                            .on_click(cx.listener(
                                move |this, _, _window, cx| {
                                    this.commands
                                        .unbounded_send(WorkerCommand::AssignThreadToProject {
                                            thread_id: out_tid.clone(),
                                            project_id: None,
                                        })
                                        .ok();
                                    this.thread_project_menu = None;
                                    cx.notify();
                                },
                            )),
                        );
                        let projects: Vec<ProjectItem> = self
                            .projects
                            .iter()
                            .filter(|p| p.trashed_at.is_none())
                            .cloned()
                            .collect();
                        if projects.is_empty() {
                            menu = menu.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.no_projects),
                            );
                        }
                        for project in projects {
                            let pid = project.id.clone();
                            let target_tid = thread.id.clone();
                            let is_current =
                                current_project.as_deref() == Some(project.id.as_str());
                            let label = if is_current {
                                format!("{} · {}", project.name, tr.project_current_badge)
                            } else {
                                project.name.clone()
                            };
                            menu =
                                menu.child(
                                    Button::new(SharedString::from(format!(
                                        "move-thread-{}-{}",
                                        thread.id, project.id
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .w_full()
                                    .label(label)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::AssignThreadToProject {
                                                thread_id: target_tid.clone(),
                                                project_id: Some(pid.clone()),
                                            })
                                            .ok();
                                        this.thread_project_menu = None;
                                        cx.notify();
                                    })),
                                );
                        }
                        list = list.child(menu);
                    }
                }
                sidebar = sidebar.child(div().flex_1().min_h_0().child(list));
            } else {
                sidebar = sidebar.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(match self.sidebar_view {
                            SidebarView::Search => tr.sidebar_desc_search,
                            SidebarView::Tasks => tr.sidebar_desc_tasks,
                            SidebarView::Stats => tr.sidebar_desc_stats,
                            SidebarView::Agent => tr.sidebar_desc_agent,
                            SidebarView::Projects => tr.sidebar_desc_projects,
                            SidebarView::Settings => tr.sidebar_desc_settings,
                            SidebarView::Infrastructure => tr.infra_empty_detail,
                            SidebarView::Account => tr.account_subtitle,
                        }),
                );
                sidebar = sidebar.child(div().flex_1());
            }
        }

        // Footer: theme toggle + status
        sidebar =
            sidebar.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(theme.muted)
                            .child(div().size(px(7.)).rounded_full().bg(if self.is_running {
                                theme.warning
                            } else {
                                theme.success
                            }))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                if self.is_running {
                                    tr.agent_running
                                } else {
                                    tr.ready
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("language-toggle")
                                    .ghost()
                                    .xsmall()
                                    .min_w(px(28.))
                                    .min_h(px(28.))
                                    .icon(IconName::Globe)
                                    .label(self.lang.short_label())
                                    .tooltip(tr.switch_language)
                                    .accessibility_label(tr.switch_language)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_language(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("theme-toggle")
                                    .ghost()
                                    .xsmall()
                                    .min_w(px(28.))
                                    .min_h(px(28.))
                                    .icon(if self.dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .tooltip(if self.dark {
                                        tr.switch_to_light
                                    } else {
                                        tr.switch_to_dark
                                    })
                                    .accessibility_label(if self.dark {
                                        tr.switch_to_light
                                    } else {
                                        tr.switch_to_dark
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(window, cx)
                                    })),
                            ),
                    ),
            );
        sidebar.into_any_element()
    }

    fn render_sidebar_rail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let nav_items = self.nav_items_for_plane(tr);
        let plane_dropdown = self.render_plane_dropdown("plane-switcher", true, cx);

        let mut rail = v_flex()
            .w(px(68.))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .py_3()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .text_color(theme.sidebar_foreground)
            .child(
                div()
                    .size(px(32.))
                    .rounded(theme.radius_lg)
                    .bg(theme.primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Bot)
                            .small()
                            .text_color(theme.primary_foreground),
                    ),
            )
            .child(plane_dropdown)
            .child(
                Button::new("toggle-sidebar")
                    .ghost()
                    .small()
                    .icon(IconName::PanelLeftOpen)
                    .tooltip(tr.expand_sidebar)
                    .accessibility_label(tr.expand_sidebar)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.sidebar_open = true;
                        cx.notify();
                    })),
            );

        for (view, tab, key, label, icon) in nav_items {
            let selected = if view == SidebarView::Search && self.nav_plane == NavPlane::Data {
                self.sidebar_search_open
            } else {
                match tab {
                    Some(tab) => self.sidebar_view == SidebarView::Agent && self.agent_tab == tab,
                    None => self.sidebar_view == view,
                }
            };
            rail = rail.child(
                Button::new(SharedString::from(format!("nav-{key}")))
                    .ghost()
                    .small()
                    .toggled(selected)
                    .icon(icon)
                    .tooltip(label)
                    .accessibility_label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if view == SidebarView::Search && this.nav_plane == NavPlane::Data {
                            this.toggle_sidebar_search(window, cx);
                        } else if let Some(tab) = tab {
                            this.open_agent_tab(tab, cx);
                        } else {
                            this.open_sidebar_view(view, cx);
                        }
                    })),
            );
        }

        rail = rail
            .child(
                Button::new("new-chat")
                    .primary()
                    .small()
                    .icon(IconName::Plus)
                    .tooltip(tr.new_chat)
                    .accessibility_label(tr.new_chat)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.sidebar_open = true;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("language-toggle")
                    .ghost()
                    .small()
                    .icon(IconName::Globe)
                    .tooltip(tr.switch_language)
                    .accessibility_label(tr.switch_language)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_language(window, cx))),
            )
            .child(
                Button::new("theme-toggle")
                    .ghost()
                    .small()
                    .icon(if self.dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if self.dark {
                        tr.switch_to_light
                    } else {
                        tr.switch_to_dark
                    })
                    .accessibility_label(if self.dark {
                        tr.switch_to_light
                    } else {
                        tr.switch_to_dark
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx))),
            );

        rail.into_any_element()
    }

    fn render_message(&self, msg: UiMessage, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let collapsible = match msg.role.as_str() {
            "assistant" => !msg.tool_calls.is_empty(),
            "tool" => true,
            _ => false,
        };
        let expanded = self.expanded_chat_messages.contains(&msg.id);
        if collapsible && !expanded {
            let toggle_id = msg.id.clone();
            let (title_text, preview_text, icon, icon_color, title_color, border) =
                if msg.role == "assistant" {
                    let names = msg
                        .tool_calls
                        .iter()
                        .map(|c| c.name.clone())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let tool_summary = tf(
                        tr.chat_tool_calls_summary,
                        &[&msg.tool_calls.len().to_string(), &names],
                    );
                    let preview = if msg.content.trim().is_empty() {
                        String::new()
                    } else {
                        single_line_preview(&msg.content)
                    };
                    (
                        tool_summary,
                        preview,
                        IconName::Bot,
                        theme.primary,
                        theme.foreground,
                        theme.border,
                    )
                } else {
                    let name = msg.tool_name.clone().unwrap_or_else(|| "tool".into());
                    let title = if msg.is_error {
                        tf(tr.tool_error, &[&name])
                    } else {
                        tf(tr.tool_result, &[&name])
                    };
                    let preview = if msg.content.trim().is_empty() {
                        String::new()
                    } else {
                        single_line_preview(&msg.content)
                    };
                    let color = if msg.is_error {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    };
                    let border = if msg.is_error {
                        theme.danger
                    } else {
                        theme.border
                    };
                    (
                        title,
                        preview,
                        if msg.is_error {
                            IconName::CircleAlert
                        } else {
                            IconName::SquareTerminal
                        },
                        color,
                        color,
                        border,
                    )
                };
            let avatar = if msg.role == "assistant" {
                div()
                    .size(px(28.))
                    .rounded_full()
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Bot).small().text_color(theme.primary))
            } else {
                div().size(px(28.)).flex_shrink_0()
            };
            return h_flex()
                .w_full()
                .items_start()
                .gap_3()
                .child(avatar)
                .child(
                    v_flex()
                        .id(SharedString::from(format!("msg-{}", msg.id)))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded(theme.radius)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(border)
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.expanded_chat_messages.insert(toggle_id.clone());
                            cx.notify();
                        }))
                        .child(
                            h_flex().items_center().justify_between().gap_2().child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(Icon::new(icon).xsmall().text_color(icon_color))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(title_color)
                                            .text_ellipsis()
                                            .child(title_text),
                                    ),
                            ),
                        )
                        .when(!preview_text.is_empty(), |this| {
                            this.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(preview_text),
                            )
                        }),
                )
                .into_any_element();
        }
        let id = SharedString::from(format!("md-{}", msg.id));
        match msg.role.as_str() {
            "user" => h_flex()
                .id(SharedString::from(format!("msg-{}", msg.id)))
                .test_support()
                .w_full()
                .justify_end()
                .child(
                    div()
                        .max_w(px(720.))
                        .bg(theme.primary)
                        .text_color(theme.primary_foreground)
                        .rounded(theme.radius_lg)
                        .px_4()
                        .py_3()
                        .child(
                            TextView::markdown(
                                SharedString::from(format!("md-{}", msg.id)),
                                msg.content.clone(),
                            )
                            .text_color(theme.primary_foreground),
                        ),
                )
                .into_any_element(),
            "assistant" => {
                let mut content = v_flex().flex_1().min_w_0().gap_2();
                for call in &msg.tool_calls {
                    let args_short = truncate_chars(&call.arguments.replace('\n', " "), 160);
                    content = content.child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .px_3()
                            .py_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                Icon::new(IconName::SquareTerminal)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                v_flex()
                                    .gap_0()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(tf(tr.tool_call, &[&call.name])),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.muted_foreground)
                                            .text_ellipsis()
                                            .child(args_short),
                                    ),
                            ),
                    );
                }
                if !msg.content.trim().is_empty() {
                    content = content.child(
                        div().w_full().min_w_0().text_color(theme.foreground).child(
                            TextView::markdown(id.to_string(), msg.content.clone())
                                .text_color(theme.foreground),
                        ),
                    );
                } else if msg.tool_calls.is_empty() {
                    content = content.child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(tr.empty_response),
                    );
                }
                let toggle_id = msg.id.clone();
                h_flex()
                    .id(SharedString::from(format!("msg-{}", msg.id)))
                    .test_support()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .when(collapsible, |this| {
                        this.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, _window, cx| {
                                this.expanded_chat_messages.remove(&toggle_id);
                                cx.notify();
                            },
                        ))
                    })
                    .child(
                        div()
                            .size(px(28.))
                            .rounded_full()
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(IconName::Bot).small().text_color(theme.primary)),
                    )
                    .child(content)
                    .into_any_element()
            }
            "tool" => {
                let name = msg.tool_name.clone().unwrap_or_else(|| "tool".into());
                let content = truncate_chars(&msg.content, 4000);
                let border = if msg.is_error {
                    theme.danger
                } else {
                    theme.border
                };
                let title_color = if msg.is_error {
                    theme.danger
                } else {
                    theme.muted_foreground
                };
                let toggle_id = msg.id.clone();
                let card = v_flex()
                    .id(SharedString::from(format!("msg-card-{}", msg.id)))
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(border)
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.expanded_chat_messages.remove(&toggle_id);
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(if msg.is_error {
                                    IconName::CircleAlert
                                } else {
                                    IconName::SquareTerminal
                                })
                                .xsmall()
                                .text_color(title_color),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(title_color)
                                    .child(if msg.is_error {
                                        tf(tr.tool_error, &[&name])
                                    } else {
                                        tf(tr.tool_result, &[&name])
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.foreground)
                            .child(content),
                    );
                h_flex()
                    .id(SharedString::from(format!("msg-{}", msg.id)))
                    .test_support()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .child(div().w(px(28.)).flex_shrink_0())
                    .child(card)
                    .into_any_element()
            }
            _ => h_flex()
                .id(SharedString::from(format!("msg-{}", msg.id)))
                .test_support()
                .w_full()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("[{}] {}", msg.role, msg.content)),
                )
                .into_any_element(),
        }
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let suggestions = [tr.suggestion_1, tr.suggestion_2, tr.suggestion_3];
        let mut cards = v_flex().gap_2().w_full().max_w(px(560.));
        for (idx, text) in suggestions.iter().enumerate() {
            let text_owned = text.to_string();
            cards = cards.child(
                h_flex()
                    .id(SharedString::from(format!("suggestion-{idx}")))
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .cursor_pointer()
                    .hover(|this| {
                        this.bg(theme.list_hover)
                            .border_color(theme.primary.opacity(0.45))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let text = text_owned.clone();
                        this.composer
                            .update(cx, |state, cx| state.set_value(text, window, cx));
                        cx.notify();
                    }))
                    .child(div().text_sm().text_color(theme.foreground).child(*text))
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .xsmall()
                            .text_color(theme.muted_foreground),
                    ),
            );
        }
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .px_6()
            .child(
                div()
                    .size(px(56.))
                    .rounded_full()
                    .bg(theme.primary.opacity(0.12))
                    .border_1()
                    .border_color(theme.primary.opacity(0.35))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Bot).large().text_color(theme.primary)),
            )
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.foreground)
                            .child(tr.welcome_title),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(tr.welcome_subtitle),
                    ),
            )
            .child(cards)
            .into_any_element()
    }

    fn render_chat_composer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut composer_box = v_flex()
            .gap_0()
            .rounded(theme.radius_lg)
            .bg(theme.input_background())
            .border_1()
            .border_color(theme.input)
            .px_3()
            .pt_3()
            .pb_2();
        if let Some(err) = &self.run_error {
            composer_box = composer_box.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .pb_2()
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).small())
                    .child(div().text_xs().child(err.clone())),
            );
        }
        if let Some(err) = &self.error_banner {
            composer_box = composer_box.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .pb_2()
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).small())
                    .child(div().text_xs().child(err.clone())),
            );
        }
        if let Some(notice) = &self.notice_banner {
            composer_box = composer_box.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .pb_2()
                    .text_color(theme.success)
                    .child(Icon::new(IconName::CircleCheck).small())
                    .child(div().text_xs().child(notice.clone())),
            );
        }
        composer_box = composer_box
            .child(
                Textarea::new(&self.composer)
                    .accessibility_id("composer")
                    .appearance(false)
                    .bordered(false)
                    .w_full()
                    .text_color(theme.foreground),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .mt_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.45))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.composer_hint),
                            )
                            .when_some(self.usage, |this, usage| {
                                this.child(
                                    div().text_xs().text_color(theme.muted_foreground).child(tf(
                                        tr.tokens_usage,
                                        &[
                                            &usage.input_tokens.to_string(),
                                            &usage.output_tokens.to_string(),
                                        ],
                                    )),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .when(self.is_running, |this| {
                                if self.is_paused {
                                    this.child(
                                        Button::new("resume-run")
                                            .outline()
                                            .small()
                                            .icon(IconName::Play)
                                            .label(tr.resume_run)
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                this.resume_run(cx)
                                            })),
                                    )
                                } else {
                                    this.child(
                                        Button::new("pause-run")
                                            .outline()
                                            .small()
                                            .icon(IconName::Pause)
                                            .label(tr.pause_run)
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                this.pause_run(cx)
                                            })),
                                    )
                                }
                            })
                            .child(if self.is_running {
                                Button::new("stop-run")
                                    .danger()
                                    .small()
                                    .label(tr.stop)
                                    .on_click(
                                        cx.listener(|this, _, _window, cx| this.cancel_run(cx)),
                                    )
                                    .into_any_element()
                            } else {
                                Button::new("send-message")
                                    .primary()
                                    .small()
                                    .icon(IconName::ArrowUp)
                                    .label(tr.send)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.send_message(window, cx)
                                    }))
                                    .into_any_element()
                            }),
                    ),
            );

        h_flex()
            .flex_shrink_0()
            .justify_center()
            .px_6()
            .pt_3()
            .pb_4()
            .border_t_1()
            .border_color(theme.border)
            .child(div().w_full().max_w(px(940.)).child(composer_box))
            .into_any_element()
    }

    fn render_chat_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let model = self.selected_model().cloned();
        let status = if self.is_running {
            let elapsed = self
                .run_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0)
                .to_string();
            tf(
                tr.running_elapsed,
                &[self.status_text(&self.run_status), &elapsed],
            )
        } else {
            self.status_text(&self.run_status).to_string()
        };
        let status_color = if self.run_error.is_some() {
            theme.danger
        } else if self.is_running {
            theme.warning
        } else if self.run_status == "success" {
            theme.success
        } else {
            theme.muted_foreground
        };
        let model_label = match &model {
            Some(m) => format!("{}  ·  {}", m.display_name, m.model),
            None => tr.model.into(),
        };
        let thread_actions = {
            let app = cx.entity();
            let trigger_width = self.dropdown_width("thread-actions");
            let width_prepaint = trigger_width.clone();
            let dropdown = Button::new("thread-actions")
                .ghost()
                .small()
                .icon(IconName::EllipsisVertical)
                .label(tr.thread_actions)
                .tooltip(tr.thread_actions)
                .accessibility_label(tr.thread_actions)
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                    let rename_app = app.clone();
                    let fork_app = app.clone();
                    let export_app = app.clone();
                    let width = trigger_width.get();
                    let menu = if width > px(0.) {
                        menu.min_w(width).max_w(width)
                    } else {
                        menu.min_w(px(160.))
                    };
                    menu.item(
                        PopupMenuItem::element(move |_, cx| {
                            let fg = cx.theme().foreground;
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Replace).xsmall().text_color(fg))
                                .child(div().text_sm().child(tr.rename_chat))
                        })
                        .accessibility_label(tr.rename_chat)
                        .on_click(move |_, window, cx| {
                            rename_app.update(cx, |this, cx| {
                                this.open_thread_dialog(ThreadDialog::Rename, window, cx)
                            });
                        }),
                    )
                    .item(
                        PopupMenuItem::element(move |_, cx| {
                            let fg = cx.theme().foreground;
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Network).xsmall().text_color(fg))
                                .child(div().text_sm().child(tr.fork_chat))
                        })
                        .accessibility_label(tr.fork_chat)
                        .on_click(move |_, window, cx| {
                            fork_app.update(cx, |this, cx| {
                                this.open_thread_dialog(ThreadDialog::Fork, window, cx)
                            });
                        }),
                    )
                    .item(
                        PopupMenuItem::element(move |_, cx| {
                            let fg = cx.theme().foreground;
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::ExternalLink).xsmall().text_color(fg))
                                .child(div().text_sm().child(tr.export_chat))
                        })
                        .accessibility_label(tr.export_chat)
                        .on_click(move |_, window, cx| {
                            export_app.update(cx, |this, cx| {
                                this.open_thread_dialog(ThreadDialog::Export, window, cx)
                            });
                        }),
                    )
                });
            div()
                .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
                .child(dropdown)
                .into_any_element()
        };
        let model_switcher = {
            let app = cx.entity();
            let models = self.models.clone();
            let selected_idx = self.selected_model_idx;
            let trigger_width = self.dropdown_width("model-switcher");
            let width_prepaint = trigger_width.clone();
            let dropdown = Button::new("model-switcher")
                .ghost()
                .small()
                .label(model_label)
                .dropdown_caret(true)
                .tooltip(tr.model_switcher_tooltip)
                .accessibility_label(tr.model)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let width = trigger_width.get();
                    let menu = menu.scrollable(true);
                    let menu = if width > px(0.) {
                        menu.min_w(width).max_w(width)
                    } else {
                        menu.min_w(px(300.))
                    };
                    if models.is_empty() {
                        return menu.item(PopupMenuItem::new(tr.model).disabled(true));
                    }
                    models.iter().enumerate().fold(menu, |menu, (idx, m)| {
                        let display = m.display_name.clone();
                        let wire = m.model.clone();
                        let label = format!("{display}  ·  {wire}");
                        let app = app.clone();
                        menu.item(
                            PopupMenuItem::element(move |_, cx| {
                                let muted = cx.theme().muted_foreground;
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .child(div().text_sm().child(display.clone()))
                                    .child(div().text_xs().text_color(muted).child(wire.clone()))
                            })
                            .accessibility_label(label)
                            .checked(idx == selected_idx)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |this, cx| {
                                    this.selected_model_idx = idx;
                                    cx.notify();
                                });
                            }),
                        )
                    })
                });
            div()
                .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
                .child(dropdown)
                .into_any_element()
        };
        let header = h_flex()
            .h(px(52.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px_5()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .text_ellipsis()
                            .child(display_thread_title(&self.active_thread_title, tr)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(theme.muted)
                            .flex_shrink_0()
                            .child(div().size(px(6.)).rounded_full().bg(status_color))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(status),
                            ),
                    )
                    .child(thread_actions),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(model_switcher)
                    .child(div().h(px(18.)).w_px().bg(theme.border).flex_shrink_0())
                    .child(
                        Button::new("toggle-right-panel")
                            .ghost()
                            .small()
                            .icon(if self.right_panel_open {
                                IconName::PanelRightClose
                            } else {
                                IconName::PanelRightOpen
                            })
                            .tooltip(if self.right_panel_open {
                                tr.hide_panel
                            } else {
                                tr.show_panel
                            })
                            .accessibility_label(if self.right_panel_open {
                                tr.hide_panel
                            } else {
                                tr.show_panel
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_panel_open = !this.right_panel_open;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element();
        header
    }

    fn render_chat(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.render_chat_header(cx);
        // Messages / welcome
        let messages_area = if self.messages.is_empty() {
            div()
                .id("welcome-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.message_scroll)
                .child(self.render_welcome(cx))
        } else {
            let message_elements: Vec<AnyElement> = self
                .messages
                .clone()
                .into_iter()
                .map(|m| self.render_message(m, cx))
                .collect();
            div()
                .id("messages-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.message_scroll)
                .child(
                    h_flex().w_full().justify_center().px_6().py_5().child(
                        v_flex()
                            .w_full()
                            .max_w(px(940.))
                            .gap_5()
                            .children(message_elements)
                            .when(self.is_running, |this| {
                                this.child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap_3()
                                        .px_2()
                                        .child(
                                            div()
                                                .size(px(28.))
                                                .rounded_full()
                                                .bg(theme.secondary)
                                                .border_1()
                                                .border_color(theme.border)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    Icon::new(IconName::Loader)
                                                        .small()
                                                        .text_color(theme.primary),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child(tr.working_indicator),
                                        ),
                                )
                            }),
                    ),
                )
        };

        let composer_area = self.render_chat_composer(cx);

        let dialog_panel = if self.thread_dialog.is_some() {
            Some(self.render_thread_dialog(cx))
        } else {
            None
        };
        let approvals_panel = self.render_pending_approvals(cx);

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .when_some(dialog_panel, |this, panel| this.child(panel))
            .child(messages_area)
            .when_some(approvals_panel, |this, panel| this.child(panel))
            .child(composer_area)
            .into_any_element()
    }

    fn agent_resource_row(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        count: String,
        tab: AgentTab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .id(id)
            .test_support()
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .py_2()
            .rounded(theme.radius)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(|this| this.bg(theme.list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.open_agent_tab(tab, cx);
            }))
            .child(Icon::new(icon).small().text_color(theme.primary))
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .text_color(theme.foreground)
                    .child(label),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(count),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .xsmall()
                    .text_color(theme.muted_foreground),
            )
            .into_any_element()
    }

    fn render_subagents_panel_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);

        let mut content = v_flex().gap_3().p_3();
        if self.subagents.is_empty() {
            content = content.child(self.empty_state(
                IconName::Bot,
                tr.subagents_empty,
                tr.subagents_empty_detail,
                cx,
            ));
        }
        for sub in self.subagents.clone() {
            let running = sub.status == "running";
            let status_text = if running {
                tr.subagent_running
            } else if sub.status == "success" {
                tr.subagent_done
            } else {
                tr.subagent_failed
            };
            let color = if running {
                theme.warning
            } else if sub.status == "success" {
                theme.success
            } else {
                theme.danger
            };
            let mut card = v_flex()
                .id(SharedString::from(format!("subagent-{}", sub.id)))
                .gap_1()
                .p_3()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(if sub.description.trim().is_empty() {
                                    sub.task.chars().take(60).collect::<String>()
                                } else {
                                    sub.description.clone()
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(color.opacity(0.15))
                                .text_color(color)
                                .child(status_text.to_string()),
                        ),
                );
            if !sub.task.trim().is_empty() {
                card = card.child(
                    v_flex()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.subagent_task),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(sub.task.clone()),
                        ),
                );
            }
            if let Some(report) = &sub.report {
                if !report.trim().is_empty() {
                    card = card.child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.subagent_report),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .child(report.clone()),
                            ),
                    );
                }
            }
            if let Some(err) = &sub.error {
                card = card.child(div().text_xs().text_color(theme.danger).child(err.clone()));
            }
            if sub.reclaimed {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tr.subagent_reclaimed),
                );
            }
            content = content.child(card);
        }
        div()
            .id("subagents-panel-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(content)
            .into_any_element()
    }

    fn render_right_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let active_subagents = self
            .subagents
            .iter()
            .filter(|s| s.status == "running")
            .count();
        let header = h_flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("tab-activity")
                            .small()
                            .when(self.right_tab == RightTab::Activity, |b| b.primary())
                            .when(self.right_tab != RightTab::Activity, |b| b.ghost())
                            .label(tr.activity)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Activity;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-files")
                            .small()
                            .when(self.right_tab == RightTab::Files, |b| b.primary())
                            .when(self.right_tab != RightTab::Files, |b| b.ghost())
                            .label(tf(tr.files_count, &[&self.artifacts.len().to_string()]))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Files;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-context")
                            .small()
                            .when(self.right_tab == RightTab::Context, |b| b.primary())
                            .when(self.right_tab != RightTab::Context, |b| b.ghost())
                            .label(tr.context_tab)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Context;
                                if let Some(thread_id) = this.active_thread_id.clone() {
                                    this.commands
                                        .unbounded_send(WorkerCommand::SelectThread { thread_id })
                                        .ok();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-subagents")
                            .small()
                            .when(self.right_tab == RightTab::Subagents, |b| b.primary())
                            .when(self.right_tab != RightTab::Subagents, |b| b.ghost())
                            .label(format!("{} ({active_subagents})", tr.subagent_tab))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Subagents;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-agent")
                            .small()
                            .when(self.right_tab == RightTab::Agent, |b| b.primary())
                            .when(self.right_tab != RightTab::Agent, |b| b.ghost())
                            .label(tr.agent_panel_tab)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Agent;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Button::new("refresh-artifacts")
                    .ghost()
                    .xsmall()
                    .min_w(px(28.))
                    .min_h(px(28.))
                    .icon(IconName::RefreshCw)
                    .tooltip(match self.right_tab {
                        RightTab::Agent => tr.refresh_agent,
                        RightTab::Context => tr.refresh_context,
                        RightTab::Subagents => tr.subagent_tab,
                        _ => tr.refresh_files,
                    })
                    .accessibility_label(match self.right_tab {
                        RightTab::Agent => tr.refresh_agent,
                        RightTab::Context => tr.refresh_context,
                        RightTab::Subagents => tr.subagent_tab,
                        _ => tr.refresh_files,
                    })
                    .on_click(cx.listener(|this, _, _window, cx| match this.right_tab {
                        RightTab::Agent => {
                            let scope = this.agent_scope_id();
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshSkills {
                                    agent_id: scope.clone(),
                                })
                                .ok();
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshMemory { agent_id: scope })
                                .ok();
                            cx.notify();
                        }
                        RightTab::Context | RightTab::Subagents => {
                            if let Some(thread_id) = this.active_thread_id.clone() {
                                this.commands
                                    .unbounded_send(WorkerCommand::SelectThread { thread_id })
                                    .ok();
                            }
                            cx.notify();
                        }
                        _ => this.refresh_current_thread(cx),
                    })),
            );

        let body: AnyElement = match self.right_tab {
            RightTab::Activity => {
                let mut content = v_flex().gap_3().p_3();
                // Status card
                let model = self
                    .selected_model()
                    .map(|m| format!("{} ({})", m.display_name, m.model))
                    .unwrap_or_default();
                content = content.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.muted_foreground)
                                        .child(tr.current_run),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_1()
                                        .rounded_full()
                                        .bg(theme.muted)
                                        .text_color(theme.foreground)
                                        .child(self.status_text(&self.run_status)),
                                ),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.foreground)
                                .child(model.clone()),
                        )
                        .when_some(self.usage, |this, usage| {
                            this.child(
                                h_flex()
                                    .gap_4()
                                    .child(
                                        v_flex()
                                            .gap_0()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(tr.input),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(theme.foreground)
                                                    .child(format!("{}", usage.input_tokens)),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .gap_0()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(tr.output),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(theme.foreground)
                                                    .child(format!("{}", usage.output_tokens)),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .gap_0()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(tr.total),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.primary)
                                                    .child(format!("{}", usage.total_tokens)),
                                            ),
                                    ),
                            )
                        }),
                );
                if !self.todos.is_empty() {
                    let mut todo_box = v_flex()
                        .gap_2()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted_foreground)
                                .child(tr.plan),
                        );
                    for todo in &self.todos {
                        let mark = match todo.status.as_str() {
                            "completed" => "✓",
                            "in_progress" => "◐",
                            "cancelled" => "✕",
                            _ => "○",
                        };
                        let color = if todo.status == "completed" {
                            theme.success
                        } else if todo.status == "in_progress" {
                            theme.primary
                        } else {
                            theme.muted_foreground
                        };
                        todo_box = todo_box.child(
                            h_flex()
                                .items_start()
                                .gap_2()
                                .child(div().text_sm().text_color(color).child(mark))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_sm()
                                        .text_color(if todo.status == "completed" {
                                            theme.muted_foreground
                                        } else {
                                            theme.foreground
                                        })
                                        .child(todo.content.clone()),
                                ),
                        );
                    }
                    content = content.child(todo_box);
                }
                content = content.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(tf(tr.timeline_count, &[&self.activity.len().to_string()])),
                );
                if self.activity.is_empty() {
                    let root_display = self.root_display.clone();
                    let empty_model = model.clone();
                    content = content.child(
                        v_flex()
                            .gap_3()
                            .p_3()
                            .rounded(theme.radius_lg)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Icon::new(IconName::ChartPie)
                                            .small()
                                            .text_color(theme.primary),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(tr.run_activity_empty),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(tr.project_root),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.foreground)
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(root_display),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(tr.model),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .child(empty_model),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(self.render_start_chat_button(
                                        "panel-new-chat",
                                        false,
                                        false,
                                        true,
                                        cx,
                                    ))
                                    .child(
                                        Button::new("panel-open-settings")
                                            .ghost()
                                            .small()
                                            .icon(IconName::Settings)
                                            .label(tr.nav_settings)
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                this.open_sidebar_view(SidebarView::Settings, cx);
                                            })),
                                    ),
                            ),
                    );
                }
                for entry in self.activity.iter().rev() {
                    let color = if entry.is_error {
                        theme.danger
                    } else {
                        theme.primary
                    };
                    let (title, detail) = localize_activity(tr, entry);
                    let mut card = v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(theme.radius)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(if entry.is_error {
                            theme.danger.opacity(0.5)
                        } else {
                            theme.border
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(div().size(px(6.)).rounded_full().bg(color))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if entry.is_error {
                                            theme.danger
                                        } else {
                                            theme.foreground
                                        })
                                        .child(title),
                                ),
                        );
                    if !detail.is_empty() {
                        card = card.child(
                            div()
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(truncate_chars(&detail, 400)),
                        );
                    }
                    content = content.child(card);
                }
                div()
                    .id("activity-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
            RightTab::Files => {
                let mut content = v_flex().gap_2().p_3();
                if self.artifacts.is_empty() {
                    content = content.child(
                        v_flex()
                            .p_4()
                            .items_center()
                            .gap_2()
                            .rounded(theme.radius_lg)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                Icon::new(IconName::Folder)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.no_files),
                            ),
                    );
                }
                for artifact in self.artifacts.clone() {
                    let path = artifact.path.clone();
                    let selected = self
                        .artifact_preview
                        .as_ref()
                        .map(|(p, _)| p == &artifact.path)
                        .unwrap_or(false);
                    content = content.child(
                        h_flex()
                            .id(SharedString::from(format!("artifact-{}", artifact.path)))
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_2()
                            .rounded(theme.radius)
                            .bg(if selected {
                                theme.list_active
                            } else {
                                theme.colors.list
                            })
                            .border_1()
                            .border_color(if selected {
                                theme.list_active_border
                            } else {
                                theme.border
                            })
                            .cursor_pointer()
                            .hover(|this| this.bg(theme.list_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.open_artifact(path.clone(), cx);
                            }))
                            .child(
                                Icon::new(IconName::FileText)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .text_ellipsis()
                                            .child(artifact.path.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format_size(artifact.size)),
                                    ),
                            ),
                    );
                }
                if let Some((path, preview)) = self.artifact_preview.clone() {
                    content = content.child(
                        v_flex()
                            .gap_2()
                            .p_2()
                            .rounded(theme.radius_lg)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                h_flex().items_center().justify_between().child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .text_ellipsis()
                                        .child(path),
                                ),
                            )
                            .child(
                                div()
                                    .id("artifact-preview-scroll")
                                    .max_h(px(380.))
                                    .overflow_y_scrollbar()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.foreground)
                                            .child(preview),
                                    ),
                            ),
                    );
                }
                div()
                    .id("files-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
            RightTab::Context => {
                let mut content = v_flex().gap_3().p_3();
                let total_bytes: usize = self.context_messages.iter().map(|m| m.bytes).sum();
                let total_tokens: usize = self.context_messages.iter().map(|m| m.tokens).sum();
                let role_color = |role: &str| match role {
                    "system" => theme.warning,
                    "assistant" => theme.success,
                    "user" => theme.primary,
                    _ => theme.info,
                };
                let summary_text = tf(
                    tr.context_summary,
                    &[
                        &self.context_messages.len().to_string(),
                        &format_size(total_bytes as u64),
                    ],
                );
                let mut summary_card = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child(tr.context_total),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(summary_text),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_end()
                            .gap_2()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.foreground)
                                    .child(format!("~{total_tokens}")),
                            )
                            .child(
                                div()
                                    .pb_0p5()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("tokens"),
                            ),
                    );
                let max_tokens = self.config.summarization.max_context_tokens;
                if max_tokens > 0 {
                    let ratio = (total_tokens as f32 / max_tokens as f32).clamp(0., 1.);
                    let bar_color = if ratio >= 0.9 {
                        theme.danger
                    } else if ratio >= 0.7 {
                        theme.warning
                    } else {
                        theme.primary
                    };
                    summary_card = summary_card
                        .child(
                            div()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .bg(theme.muted)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(bar_color)
                                        .w(relative(ratio)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tf(tr.context_limit, &[&max_tokens.to_string()])),
                        );
                }
                content = content.child(summary_card);

                let mut role_cards: Vec<AnyElement> = Vec::new();
                for role in ["system", "assistant", "user", "tool"] {
                    let role_msgs = self.context_messages.iter().filter(|m| m.role == role);
                    let count = role_msgs.clone().count();
                    let tokens: usize = role_msgs.clone().map(|m| m.tokens).sum();
                    let bytes: usize = role_msgs.clone().map(|m| m.bytes).sum();
                    let color = role_color(role);
                    role_cards.push(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(color)
                                            .child(role),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(count.to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(format!("~{tokens} tokens")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format_size(bytes as u64)),
                            )
                            .into_any_element(),
                    );
                }
                let mut cards = role_cards.into_iter();
                let row1: Vec<AnyElement> = cards.by_ref().take(2).collect();
                let row2: Vec<AnyElement> = cards.collect();
                content = content.child(
                    v_flex()
                        .gap_2()
                        .child(h_flex().gap_2().children(row1))
                        .child(h_flex().gap_2().children(row2)),
                );

                if self.context_messages.is_empty() {
                    content = content.child(self.empty_state(
                        IconName::FileText,
                        tr.context_empty,
                        tr.context_empty_detail,
                        cx,
                    ));
                } else {
                    let mut ordered: Vec<(usize, &ContextMessage)> =
                        self.context_messages.iter().enumerate().collect();
                    ordered.sort_by(|(ia, a), (ib, b)| {
                        let ta = a.created_at.as_deref().unwrap_or("");
                        let tb = b.created_at.as_deref().unwrap_or("");
                        tb.cmp(ta).then_with(|| ib.cmp(ia))
                    });
                    for (_, msg) in ordered {
                        let color = role_color(&msg.role);
                        let is_long = context_preview_needs_expand(&msg.content);
                        let expanded = is_long && self.expanded_context_messages.contains(&msg.id);
                        let content_element = if msg.content.trim().is_empty() {
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(tr.context_empty_content)
                        } else if is_long && !expanded {
                            let single_line = msg.content.replace(['\n', '\r'], " ");
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(single_line)
                        } else {
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(msg.content.clone())
                        };
                        let size_label = tf(
                            tr.context_msg_size,
                            &[&msg.tokens.to_string(), &format_size(msg.bytes as u64)],
                        );
                        let mut head = h_flex().items_center().gap_1().child(
                            div()
                                .text_xs()
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme.radius)
                                .bg(color.opacity(0.12))
                                .text_color(color)
                                .child(msg.role.clone()),
                        );
                        if msg.hidden {
                            head = head.child(
                                div()
                                    .text_xs()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(theme.radius)
                                    .bg(theme.muted)
                                    .text_color(theme.muted_foreground)
                                    .child(tr.context_hidden),
                            );
                        }
                        if let Some(ts) = &msg.created_at {
                            if !ts.is_empty() {
                                head = head.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(short_time(ts)),
                                );
                            }
                        }
                        let mut card = v_flex()
                            .id(SharedString::from(format!("context-msg-{}", msg.id)))
                            .test_support()
                            .gap_1()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .child(head)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(size_label),
                            )
                            .child(content_element);
                        if is_long {
                            let toggle_id = msg.id.clone();
                            card = card
                                .cursor_pointer()
                                .hover(|this| this.bg(theme.list_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    if !this.expanded_context_messages.remove(&toggle_id) {
                                        this.expanded_context_messages.insert(toggle_id.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(div().text_xs().text_color(theme.primary).child(
                                            if expanded {
                                                tr.context_collapse
                                            } else {
                                                tr.context_expand
                                            },
                                        ))
                                        .child(
                                            Icon::new(if expanded {
                                                IconName::ChevronUp
                                            } else {
                                                IconName::ChevronDown
                                            })
                                            .xsmall()
                                            .text_color(theme.primary),
                                        ),
                                );
                        }
                        content = content.child(card);
                    }
                }

                div()
                    .id("context-scroll")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
            RightTab::Subagents => self.render_subagents_panel_body(cx),
            RightTab::Agent => {
                let mut content = v_flex().gap_3().p_3();
                let model_label = self
                    .selected_model()
                    .map(|m| format!("{} ({})", m.display_name, m.model))
                    .unwrap_or_default();
                let agent_info = tf(
                    tr.agent_info,
                    &[
                        &self.config.agent.name,
                        &self.config.agent.max_turns.to_string(),
                    ],
                );
                content = content.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .size(px(30.))
                                        .rounded(theme.radius)
                                        .bg(theme.primary.opacity(0.12))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::new(IconName::Bot)
                                                .small()
                                                .text_color(theme.primary),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(tr.agent),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(agent_info),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(model_label),
                                ),
                        ),
                );

                let enabled_mcp = self.mcp_servers.iter().filter(|s| s.enabled).count();
                let total_mcp = self.mcp_servers.len();
                let mut resources = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(tr.agent_resources),
                    );
                resources = resources
                    .child(self.agent_resource_row(
                        "panel-agent-agents",
                        IconName::Bot,
                        tr.agent_tab_agents,
                        self.agents.len().to_string(),
                        AgentTab::Agents,
                        cx,
                    ))
                    .child(self.agent_resource_row(
                        "panel-agent-skills",
                        IconName::BookOpen,
                        tr.nav_skills,
                        self.skills.len().to_string(),
                        AgentTab::Skills,
                        cx,
                    ))
                    .child(self.agent_resource_row(
                        "panel-agent-memory",
                        IconName::MemoryStick,
                        tr.nav_memory,
                        self.memories.len().to_string(),
                        AgentTab::Memory,
                        cx,
                    ))
                    .child(self.agent_resource_row(
                        "panel-agent-mcp",
                        IconName::SquareTerminal,
                        "MCP",
                        format!("{enabled_mcp}/{total_mcp}"),
                        AgentTab::Mcp,
                        cx,
                    ));
                content = content.child(resources);

                div()
                    .id("agent-panel-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
        };

        v_flex()
            .w(px(336.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn page_header(
        &self,
        title: &str,
        subtitle: &str,
        icon: IconName,
        action: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .h(px(56.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_3()
            .px_6()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(Icon::new(icon).small().text_color(theme.primary))
                    .child(
                        v_flex()
                            .gap_0()
                            .min_w_0()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(title.to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .text_ellipsis()
                                    .child(subtitle.to_string()),
                            ),
                    ),
            )
            .child(action)
            .into_any_element()
    }

    fn empty_state(
        &self,
        icon: IconName,
        title: &str,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        v_flex()
            .items_center()
            .justify_center()
            .gap_2()
            .py_12()
            .child(Icon::new(icon).large().text_color(theme.muted_foreground))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .child(title.to_string()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(detail.to_string()),
            )
            .into_any_element()
    }

    fn render_infrastructure_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.infra_title,
            tr.infra_subtitle,
            IconName::HardDrive,
            div().into_any_element(),
            cx,
        );
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("infra-empty")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.empty_state(
                        IconName::HardDrive,
                        tr.infra_empty,
                        tr.infra_empty_detail,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_agent_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let active = self.agent_tab;

        let tabs = h_flex()
            .items_center()
            .gap_1()
            .p_0p5()
            .rounded(theme.radius)
            .bg(theme.muted)
            .child(
                Button::new("agent-tab-agents")
                    .small()
                    .when(active == AgentTab::Agents, |b| b.primary())
                    .when(active != AgentTab::Agents, |b| b.ghost())
                    .icon(IconName::Bot)
                    .label(tr.agent_tab_agents)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Agents, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-skills")
                    .small()
                    .when(active == AgentTab::Skills, |b| b.primary())
                    .when(active != AgentTab::Skills, |b| b.ghost())
                    .icon(IconName::BookOpen)
                    .label(tr.nav_skills)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Skills, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-knowledge")
                    .small()
                    .when(active == AgentTab::Knowledge, |b| b.primary())
                    .when(active != AgentTab::Knowledge, |b| b.ghost())
                    .icon(IconName::HardDrive)
                    .label(tr.nav_knowledge_base)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.open_agent_tab(AgentTab::Knowledge, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-memory")
                    .small()
                    .when(active == AgentTab::Memory, |b| b.primary())
                    .when(active != AgentTab::Memory, |b| b.ghost())
                    .icon(IconName::MemoryStick)
                    .label(tr.nav_memory)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Memory, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-mcp")
                    .small()
                    .when(active == AgentTab::Mcp, |b| b.primary())
                    .when(active != AgentTab::Mcp, |b| b.ghost())
                    .icon(IconName::SquareTerminal)
                    .label("MCP")
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Mcp, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-sessions")
                    .small()
                    .when(active == AgentTab::Sessions, |b| b.primary())
                    .when(active != AgentTab::Sessions, |b| b.ghost())
                    .icon(IconName::Inbox)
                    .label(tr.agent_tab_sessions)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Sessions, cx);
                    })),
            );

        let header = self.page_header(
            tr.agent_title,
            tr.agent_subtitle,
            IconName::Bot,
            tabs.into_any_element(),
            cx,
        );

        if active == AgentTab::Sessions {
            if self.nav_plane == NavPlane::Agents {
                let body = self.render_agent_sessions_body(cx);
                return v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(header)
                    .child(
                        div()
                            .id("agent-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(h_flex().w_full().justify_center().child(
                                v_flex().w_full().max_w(px(1040.)).gap_4().p_6().child(body),
                            )),
                    )
                    .into_any_element();
            }
            return self.render_chat(cx);
        }

        let mut actions = h_flex().items_center().gap_2();
        let has_actions = match active {
            AgentTab::Agents => {
                actions = actions
                    .child(
                        Button::new("discover-acp")
                            .outline()
                            .small()
                            .icon(IconName::Search)
                            .label(tr.discover_acp)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.discover_acp_agents(cx);
                            })),
                    )
                    .child(
                        Button::new("refresh-agents")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr.agent_refresh)
                            .accessibility_label(tr.agent_refresh)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.commands
                                    .unbounded_send(WorkerCommand::RefreshAgents)
                                    .ok();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-agent")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.agent_new)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_agent_create("managed", window, cx);
                            })),
                    );
                true
            }
            AgentTab::Skills => {
                actions = actions
                    .child(
                        Button::new("refresh-skills")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr.refresh_skills)
                            .accessibility_label(tr.refresh_skills)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                let agent_id = this.agent_scope_id();
                                this.commands
                                    .unbounded_send(WorkerCommand::RefreshSkills { agent_id })
                                    .ok();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-skill")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.new_skill)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_skill_create(window, cx)
                            })),
                    );
                true
            }
            AgentTab::Knowledge => {
                actions = actions
                    .child(
                        Button::new("refresh-knowledge-bases")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr.knowledge_title)
                            .accessibility_label(tr.knowledge_title)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.commands
                                    .unbounded_send(WorkerCommand::RefreshKnowledgeBases)
                                    .ok();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-knowledge-base")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.new_knowledge_base)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_knowledge_form = !this.show_knowledge_form;
                                if this.show_knowledge_form {
                                    this.kb_name_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    this.kb_desc_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                }
                                cx.notify();
                            })),
                    );
                true
            }
            AgentTab::Memory => {
                actions = actions.child(
                    Button::new("refresh-memory")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_memories)
                        .accessibility_label(tr.refresh_memories)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.memory_query_text.clear();
                            let agent_id = this.agent_scope_id();
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshMemory { agent_id })
                                .ok();
                            cx.notify();
                        })),
                );
                true
            }
            AgentTab::Mcp => {
                actions = actions.child(
                    Button::new("refresh-mcp")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_mcp)
                        .accessibility_label(tr.refresh_mcp)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            let agent_id = this.agent_scope_id();
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshMcp { agent_id })
                                .ok();
                            cx.notify();
                        })),
                );
                true
            }
            AgentTab::Sessions => unreachable!(),
        };

        let body = match active {
            AgentTab::Agents => self.render_agents_body(cx),
            AgentTab::Skills => self.render_skills_body(cx),
            AgentTab::Knowledge => self.render_knowledge_body(cx),
            AgentTab::Memory => self.render_memory_body(cx),
            AgentTab::Mcp => self.render_mcp_body(cx),
            AgentTab::Sessions => unreachable!(),
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("agent-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        h_flex().w_full().justify_center().child(
                            v_flex()
                                .w_full()
                                .max_w(px(1040.))
                                .gap_3()
                                .p_6()
                                .when(has_actions, |this| {
                                    this.child(h_flex().w_full().justify_end().child(actions))
                                })
                                .child(body),
                        ),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn agent_type_option(
        &self,
        id: &'static str,
        kind: &'static str,
        label: &'static str,
        desc: &'static str,
        selected: bool,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let icon = if kind == "proxy" {
            IconName::Network
        } else {
            IconName::Bot
        };
        h_flex()
            .id(id)
            .test_support()
            .flex_1()
            .min_w_0()
            .items_start()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(if selected {
                color.opacity(0.12)
            } else {
                theme.colors.list
            })
            .border_1()
            .border_color(if selected { color } else { theme.border })
            .cursor_pointer()
            .hover(|this| this.bg(theme.list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.agent_form_kind = kind.to_string();
                this.error_banner = None;
                cx.notify();
            }))
            .child(
                div()
                    .size(px(30.))
                    .rounded(theme.radius)
                    .bg(color.opacity(0.15))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(icon).small().text_color(color)),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(desc),
                    ),
            )
            .into_any_element()
    }

    fn render_agent_sessions_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let selected = self
            .selected_agent_id
            .as_ref()
            .and_then(|id| self.agents.iter().find(|a| &a.id == id).cloned());
        let Some(agent) = selected else {
            return self.empty_state(
                IconName::Inbox,
                tr.agent_select_hint,
                tr.agent_sessions_hint,
                cx,
            );
        };
        let is_builtin = agent.is_builtin;
        let threads: Vec<ThreadSummary> = self
            .threads
            .iter()
            .filter(|t| match t.agent_id.as_deref() {
                Some(id) => id == agent.id.as_str(),
                None => is_builtin,
            })
            .cloned()
            .collect();
        let mut body = v_flex().w_full().gap_3();
        let agent_for_new = agent.clone();
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    v_flex()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(display_agent_name(&agent, tr)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.agent_sessions_hint),
                        ),
                )
                .child(
                    Button::new("agent-sessions-new")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label(tr.new_chat)
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.start_chat_with_agent(agent_for_new.clone(), cx);
                        })),
                ),
        );
        if threads.is_empty() {
            body = body.child(self.empty_state(
                IconName::Inbox,
                tr.no_conversations,
                tr.agent_sessions_hint,
                cx,
            ));
            return body.into_any_element();
        }
        for thread in threads {
            let tid = thread.id.clone();
            body = body.child(
                h_flex()
                    .id(SharedString::from(format!("agent-session-{}", thread.id)))
                    .test_support()
                    .role(Role::Button)
                    .w_full()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2p5()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.select_thread(tid.clone(), cx);
                    }))
                    .child(Icon::new(IconName::Inbox).small().text_color(theme.primary))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.foreground)
                                    .text_ellipsis()
                                    .child(display_thread_title(&thread.title, tr)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(short_time(&thread.updated_at)),
                            ),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .small()
                            .text_color(theme.muted_foreground),
                    ),
            );
        }
        body.into_any_element()
    }

    fn render_agent_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);

        let is_proxy = self.agent_form_kind == "proxy";
        let editing = self.editing_agent_id.is_some();
        let accent = if is_proxy {
            theme.warning
        } else {
            theme.primary
        };
        let icon = if is_proxy {
            IconName::Network
        } else {
            IconName::Bot
        };
        let kind_label = if is_proxy {
            tr.agent_proxy_label
        } else {
            tr.agent_managed_label
        };
        let kind_desc = if is_proxy {
            tr.agent_proxy_desc
        } else {
            tr.agent_managed_desc
        };
        let mut form = v_flex()
            .id(if is_proxy {
                "agent-form-proxy"
            } else {
                "agent-form-managed"
            })
            .test_support()
            .w_full()
            .gap_3()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(accent.opacity(0.05))
            .border_1()
            .border_color(accent)
            .shadow_xs()
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(34.))
                                    .rounded(theme.radius)
                                    .bg(accent.opacity(0.15))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(Icon::new(icon).small().text_color(accent)),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.foreground)
                                                    .child(if editing {
                                                        tr.agent_form_edit
                                                    } else {
                                                        tr.agent_form_new
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(accent.opacity(0.15))
                                                    .text_color(accent)
                                                    .child(kind_label),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(kind_desc),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("cancel-agent-form")
                            .ghost()
                            .small()
                            .label(tr.cancel)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_agent_form(window, cx);
                            })),
                    ),
            );

        if !editing {
            form = form.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr.agent_type),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(self.agent_type_option(
                                "agent-type-managed",
                                "managed",
                                tr.agent_managed_label,
                                tr.agent_managed_desc,
                                !is_proxy,
                                theme.primary,
                                cx,
                            ))
                            .child(self.agent_type_option(
                                "agent-type-proxy",
                                "proxy",
                                tr.agent_proxy_label,
                                tr.agent_proxy_desc,
                                is_proxy,
                                theme.warning,
                                cx,
                            )),
                    ),
            );
        }

        form = form
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr.agent_name),
                    )
                    .child(
                        Input::new(&self.agent_name_input)
                            .id("agent-name-input")
                            .small(),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr.agent_description),
                    )
                    .child(
                        Input::new(&self.agent_desc_input)
                            .id("agent-description-input")
                            .small(),
                    ),
            );

        if is_proxy {
            form = form
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.agent_endpoint),
                        )
                        .child(
                            Input::new(&self.agent_endpoint_input)
                                .id("agent-endpoint-input")
                                .small(),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(tr.agent_remote_agent),
                                )
                                .child(
                                    Input::new(&self.agent_remote_agent_input)
                                        .id("agent-remote-agent-input")
                                        .small(),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(tr.agent_api_key),
                                )
                                .child(
                                    Input::new(&self.agent_api_key_input)
                                        .id("agent-api-key-input")
                                        .small(),
                                ),
                        ),
                );
        } else {
            form = form
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(tr.model),
                                )
                                .child(
                                    Input::new(&self.agent_model_input)
                                        .id("agent-model-input")
                                        .small(),
                                ),
                        )
                        .child(
                            v_flex()
                                .w(px(160.))
                                .flex_shrink_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(tr.agent_max_turns),
                                )
                                .child(
                                    Input::new(&self.agent_max_turns_input)
                                        .id("agent-max-turns-input")
                                        .small(),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.agent_system_prompt),
                        )
                        .child(
                            Textarea::new(&self.agent_system_prompt_input)
                                .accessibility_id("agent-system-prompt-input")
                                .appearance(true)
                                .bordered(true)
                                .w_full(),
                        ),
                );
        }

        let mut skill_picker = v_flex()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.agent_skills),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.agent_select_skills_hint),
            );
        if self.skills.is_empty() {
            skill_picker = skill_picker.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.no_skills),
            );
        } else {
            let mut row = h_flex().flex_wrap().gap_2();
            for skill in self.skills.clone() {
                let selected = self.agent_selected_skills.contains(&skill.name);
                let name_for_click = skill.name.clone();
                row = row.child(
                    Button::new(SharedString::from(format!("agent-skill-{}", skill.name)))
                        .xsmall()
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.outline())
                        .label(skill.name.clone())
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if !this.agent_selected_skills.insert(name_for_click.clone()) {
                                this.agent_selected_skills.remove(&name_for_click);
                            }
                            cx.notify();
                        })),
                );
            }
            skill_picker = skill_picker.child(row);
        }
        form = form.child(skill_picker);

        let mut kb_picker = v_flex()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.agent_knowledge_bases),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.agent_select_kb_hint),
            );
        if self.knowledge_bases.is_empty() {
            kb_picker = kb_picker.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.no_knowledge_bases),
            );
        } else {
            let mut row = h_flex().flex_wrap().gap_2();
            for kb in self.knowledge_bases.clone() {
                let selected = self.agent_selected_knowledge.contains(&kb.id);
                let id_for_click = kb.id.clone();
                row = row.child(
                    Button::new(SharedString::from(format!("agent-kb-{}", kb.id)))
                        .xsmall()
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.outline())
                        .label(kb.name.clone())
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if !this.agent_selected_knowledge.insert(id_for_click.clone()) {
                                this.agent_selected_knowledge.remove(&id_for_click);
                            }
                            cx.notify();
                        })),
                );
            }
            kb_picker = kb_picker.child(row);
        }
        form = form.child(kb_picker);

        form = form.child(
            h_flex().justify_end().child(
                Button::new("submit-agent")
                    .primary()
                    .small()
                    .icon(IconName::Check)
                    .label(if editing { tr.save } else { tr.create })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.submit_agent_form(window, cx)),
                    ),
            ),
        );
        form.into_any_element()
    }

    fn render_agents_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }

        if self.discovering_acp || !self.acp_candidates.is_empty() {
            let mut section = v_flex()
                .gap_2()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(IconName::Network)
                                .small()
                                .text_color(theme.primary),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(tr.acp_candidates),
                        ),
                );
            if self.discovering_acp {
                section = section.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("…"),
                );
            } else if self.acp_candidates.is_empty() {
                section = section.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tr.no_acp_candidates),
                );
            }
            for candidate in self.acp_candidates.clone() {
                let add_candidate = candidate.clone();
                let status_color = if candidate.available {
                    theme.success
                } else {
                    theme.muted_foreground
                };
                let mut row = h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_2()
                    .rounded(theme.radius)
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.foreground)
                                            .child(candidate.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(status_color.opacity(0.12))
                                            .text_color(status_color)
                                            .child(
                                                if candidate.available {
                                                    tr.acp_available
                                                } else {
                                                    tr.acp_unavailable
                                                }
                                                .to_string(),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(if candidate.executable.trim().is_empty() {
                                        candidate.command.clone()
                                    } else {
                                        candidate.executable.clone()
                                    }),
                            )
                            .when(!candidate.agent_info.trim().is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(candidate.agent_info.clone()),
                                )
                            })
                            .when_some(candidate.error.clone(), |this, err| {
                                this.child(div().text_xs().text_color(theme.danger).child(err))
                            }),
                    );
                if candidate.available {
                    row = row.child(
                        Button::new(SharedString::from(format!("add-acp-{}", candidate.name)))
                            .primary()
                            .xsmall()
                            .label(tr.add_acp_proxy)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.add_acp_candidate(add_candidate.clone(), cx);
                            })),
                    );
                }
                section = section.child(row);
            }
            body = body.child(section);
        }

        if self.show_agent_form {
            body = body.child(self.render_agent_form(cx));
        }

        if !self.show_agent_form && self.agents.is_empty() {
            body = body.child(self.empty_state(
                IconName::Bot,
                tr.agents_empty,
                tr.agents_empty_detail,
                cx,
            ));
        } else if !self.show_agent_form {
            let selected_agent = self
                .selected_agent_id
                .as_ref()
                .and_then(|id| self.agents.iter().find(|a| &a.id == id).cloned())
                .or_else(|| {
                    self.agents
                        .iter()
                        .find(|a| a.is_builtin)
                        .or_else(|| self.agents.first())
                        .cloned()
                });
            if selected_agent.is_none() {
                body = body.child(self.empty_state(
                    IconName::Bot,
                    tr.agent_select_hint,
                    tr.agent_select_hint,
                    cx,
                ));
            }
            for agent in selected_agent.into_iter() {
                let is_proxy = agent.is_proxy();
                let accent = if is_proxy {
                    theme.warning
                } else {
                    theme.primary
                };
                let icon = if is_proxy {
                    IconName::Network
                } else {
                    IconName::Bot
                };
                let kind_label = if is_proxy {
                    tr.agent_proxy_label
                } else {
                    tr.agent_managed_label
                };
                let delete_id = agent.id.clone();
                let agent_for_edit = agent.clone();
                let mut card = v_flex()
                    .id(SharedString::from(format!("agent-row-{}", agent.id)))
                    .test_support()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(34.))
                                    .rounded(theme.radius)
                                    .bg(accent.opacity(0.12))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(Icon::new(icon).small().text_color(accent)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.foreground)
                                                    .text_ellipsis()
                                                    .child(display_agent_name(&agent, tr)),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(accent.opacity(0.12))
                                                    .text_color(accent)
                                                    .child(kind_label),
                                            )
                                            .when(agent.is_builtin, |this| {
                                                this.child(
                                                    div()
                                                        .text_xs()
                                                        .px_2()
                                                        .py_0p5()
                                                        .rounded_full()
                                                        .bg(theme.primary.opacity(0.15))
                                                        .text_color(theme.primary)
                                                        .child(tr.default_badge),
                                                )
                                            }),
                                    )
                                    .child({
                                        let updated =
                                            tf(tr.updated_at, &[&short_time(&agent.updated_at)]);
                                        let description = display_agent_desc(&agent, tr);
                                        let description = description.trim();
                                        div().text_xs().text_color(theme.muted_foreground).child(
                                            if description.is_empty() {
                                                updated
                                            } else {
                                                format!("{description} · {updated}")
                                            },
                                        )
                                    }),
                            )
                            .when(!agent.is_builtin, |this| {
                                this.child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "edit-agent-{}",
                                                agent.id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Replace)
                                            .tooltip(tr.agent_edit)
                                            .accessibility_label(tr.agent_edit)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.open_agent_edit(
                                                    agent_for_edit.clone(),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "delete-agent-{}",
                                                agent.id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Delete)
                                            .tooltip(tr.agent_delete)
                                            .accessibility_label(tr.agent_delete)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.delete_agent(delete_id.clone(), cx);
                                            })),
                                        ),
                                )
                            }),
                    );
                let detail_line = if is_proxy {
                    let endpoint = if agent.endpoint.trim().is_empty() {
                        "-".to_string()
                    } else {
                        agent.endpoint.clone()
                    };
                    let remote = if agent.remote_agent.trim().is_empty() {
                        "-".to_string()
                    } else {
                        agent.remote_agent.clone()
                    };
                    let key_state = if agent.api_key.trim().is_empty() {
                        tr.not_set
                    } else {
                        tr.configured
                    };
                    format!(
                        "{}: {} · {}: {} · {}: {}",
                        tr.agent_endpoint,
                        endpoint,
                        tr.agent_remote_agent,
                        remote,
                        tr.agent_api_key,
                        key_state
                    )
                } else {
                    let model = if agent.model.trim().is_empty() {
                        "-".to_string()
                    } else {
                        agent.model.clone()
                    };
                    format!(
                        "{}: {} · {}: {}",
                        tr.model, model, tr.agent_max_turns, agent.max_turns
                    )
                };
                card = card.child(
                    div()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.muted_foreground)
                        .child(detail_line),
                );
                body = body.child(card);
            }
        }
        body.into_any_element()
    }

    fn render_mcp_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let servers = self.mcp_servers.clone();
        let scoped = self.nav_plane == NavPlane::Agents && self.selected_agent_id.is_some();
        let mut body = v_flex().w_full().gap_3();
        if servers.is_empty() {
            body = body.child(self.empty_state(
                IconName::SquareTerminal,
                tr.no_mcp_servers,
                if scoped {
                    tr.agent_no_mcp_detail
                } else {
                    tr.no_mcp_servers_detail
                },
                cx,
            ));
        } else {
            for server in servers {
                let mut env_keys = server.env.clone();
                env_keys.sort();
                let command_line = if server.args.is_empty() {
                    server.command.clone()
                } else {
                    format!("{} {}", server.command, server.args.join(" "))
                };
                let status_color = if server.enabled {
                    theme.success
                } else {
                    theme.muted_foreground
                };
                let mut card = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        Icon::new(IconName::SquareTerminal)
                                            .small()
                                            .text_color(theme.primary),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(server.name.clone()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(theme.muted)
                                            .text_color(theme.muted_foreground)
                                            .child("stdio"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(theme.muted)
                                            .text_color(status_color)
                                            .child(if server.enabled {
                                                tr.enabled
                                            } else {
                                                tr.disabled
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr.mcp_command),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.foreground)
                            .child(command_line),
                    );
                if !env_keys.is_empty() {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{}: {}", tr.mcp_env, env_keys.join(", "))),
                    );
                }
                body = body.child(card);
            }
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.mcp_note),
            );
        }
        body.into_any_element()
    }

    fn render_skills_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        if self.show_skill_form {
            let editing = self.editing_skill_name.is_some();
            let field = |label: &'static str, input: Entity<InputState>| {
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                    .child(Input::new(&input).small())
                    .into_any_element()
            };
            let form =
                v_flex()
                    .gap_3()
                    .p_4()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(if editing {
                                tr.skill_edit
                            } else {
                                tr.create_skill
                            }),
                    )
                    .child(field(tr.agent_name, self.skill_name.clone()))
                    .child(field(tr.agent_description, self.skill_desc.clone()))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(
                                div().flex_1().min_w_0().child(field(
                                    tr.skill_license,
                                    self.skill_license_input.clone(),
                                )),
                            )
                            .child(div().flex_1().min_w_0().child(field(
                                tr.skill_compatibility,
                                self.skill_compat_input.clone(),
                            ))),
                    )
                    .child(field(
                        tr.skill_allowed_tools,
                        self.skill_allowed_tools_input.clone(),
                    ))
                    .child(
                        Textarea::new(&self.skill_body)
                            .appearance(true)
                            .bordered(true)
                            .w_full(),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("cancel-skill")
                                    .ghost()
                                    .small()
                                    .label(tr.cancel)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.show_skill_form = false;
                                        this.editing_skill_name = None;
                                        this.clear_skill_form_inputs(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("create-skill")
                                    .primary()
                                    .small()
                                    .label(if editing { tr.save } else { tr.create })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_skill(window, cx)
                                    })),
                            ),
                    );
            body = body.child(form);
        }

        let scoped = self.nav_plane == NavPlane::Agents && self.selected_agent_id.is_some();
        if self.skills.is_empty() {
            body = body.child(self.empty_state(
                IconName::BookOpen,
                tr.no_skills,
                if scoped {
                    tr.agent_no_skills_detail
                } else {
                    tr.no_skills_detail
                },
                cx,
            ));
        } else {
            for skill in self.skills.clone() {
                let selected = self
                    .selected_skill
                    .as_ref()
                    .map(|s| s.name == skill.name)
                    .unwrap_or(false);
                let skill_for_select = skill.clone();
                let name_for_delete = skill.name.clone();
                let allowed = if skill.allowed_tools.is_empty() {
                    tr.all_tools.to_string()
                } else {
                    skill.allowed_tools.join(", ")
                };
                let row = h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(if selected {
                        theme.list_active
                    } else {
                        theme.colors.list
                    })
                    .border_1()
                    .border_color(if selected {
                        theme.list_active_border
                    } else {
                        theme.border
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("skill-row-{}", skill.name)))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.selected_skill = Some(skill_for_select.clone());
                                cx.notify();
                            }))
                            .child(
                                v_flex()
                                    .gap_1()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.foreground)
                                                    .child(skill.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(theme.muted)
                                                    .text_color(theme.muted_foreground)
                                                    .child(format!("/{}", skill.name)),
                                            ),
                                    )
                                    .child(
                                        div().text_xs().text_color(theme.muted_foreground).child(
                                            if skill.description.is_empty() {
                                                tr.no_description.into()
                                            } else {
                                                skill.description.clone()
                                            },
                                        ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(tf(tr.allowed_tools, &[&allowed])),
                                    ),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("edit-skill-{}", skill.name)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Replace)
                            .tooltip(tr.skill_edit)
                            .on_click(cx.listener({
                                let skill = skill.clone();
                                move |this, _, window, cx| {
                                    this.open_skill_edit(skill.clone(), window, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("delete-skill-{}", skill.name)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .tooltip(tr.delete_skill)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                let agent_id = this.agent_scope_id();
                                this.commands
                                    .unbounded_send(WorkerCommand::DeleteSkill {
                                        agent_id,
                                        name: name_for_delete.clone(),
                                    })
                                    .ok();
                                if this
                                    .selected_skill
                                    .as_ref()
                                    .map(|s| s.name == name_for_delete)
                                    .unwrap_or(false)
                                {
                                    this.selected_skill = None;
                                }
                                cx.notify();
                            })),
                    );
                body = body.child(row);
            }
        }

        if let Some(skill) = self.selected_skill.clone() {
            body = body.child(
                v_flex()
                    .gap_2()
                    .p_4()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(tf(tr.skill_detail_title, &[&skill.name])),
                            )
                            .child(
                                Button::new("close-skill-detail")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.selected_skill = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(skill.description.clone()),
                    )
                    .when(!skill.license.trim().is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{}: {}", tr.skill_license, skill.license)),
                        )
                    })
                    .when(!skill.compatibility.trim().is_empty(), |this| {
                        this.child(div().text_xs().text_color(theme.muted_foreground).child(
                            format!("{}: {}", tr.skill_compatibility, skill.compatibility),
                        ))
                    })
                    .when(
                        !skill.metadata.trim().is_empty() && skill.metadata.trim() != "{}",
                        |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{}: {}", tr.skill_metadata, skill.metadata)),
                            )
                        },
                    )
                    .child(
                        div()
                            .id("skill-body-scroll")
                            .max_h(px(360.))
                            .overflow_y_scrollbar()
                            .p_3()
                            .rounded(theme.radius)
                            .bg(theme.background)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(skill.body.clone()),
                            ),
                    ),
            );
        }

        body.into_any_element()
    }

    fn render_knowledge_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        v_flex()
            .gap_3()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(tr.create_knowledge_base),
            )
            .child(Input::new(&self.kb_name_input).id("kb-name-input").small())
            .child(
                Input::new(&self.kb_desc_input)
                    .id("kb-description-input")
                    .small(),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-kb")
                            .ghost()
                            .small()
                            .label(tr.cancel)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.show_knowledge_form = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("create-kb")
                            .primary()
                            .small()
                            .label(tr.create)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_knowledge_base(window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_knowledge_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut left = v_flex().w(px(260.)).flex_shrink_0().gap_2();
        if self.knowledge_bases.is_empty() {
            left = left.child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.foreground)
                            .child(tr.no_knowledge_bases),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr.no_knowledge_bases_detail),
                    ),
            );
        }
        for kb in self.knowledge_bases.clone() {
            let selected = self.active_knowledge_id.as_deref() == Some(kb.id.as_str());
            let id_for_select = kb.id.clone();
            let id_for_delete = kb.id.clone();
            let count = tf(tr.kb_files_count, &[&kb.file_count.to_string()]);
            let mut info = v_flex().flex_1().min_w_0().gap_0p5().child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .text_ellipsis()
                    .child(kb.name.clone()),
            );
            if !kb.description.trim().is_empty() {
                info = info.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .text_ellipsis()
                        .child(kb.description.clone()),
                );
            }
            info = info.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(count),
            );
            left = left.child(
                h_flex()
                    .id(SharedString::from(format!("kb-row-{}", kb.id)))
                    .test_support()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(if selected {
                        theme.list_active
                    } else {
                        theme.colors.list
                    })
                    .border_1()
                    .border_color(if selected {
                        theme.list_active_border
                    } else {
                        theme.border
                    })
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.select_knowledge_base(id_for_select.clone(), cx);
                    }))
                    .child(info)
                    .child(
                        Button::new(SharedString::from(format!("delete-kb-{}", kb.id)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .tooltip(tr.delete_knowledge_base)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.delete_knowledge_base(id_for_delete.clone(), cx)
                            })),
                    ),
            );
        }
        left.into_any_element()
    }

    fn render_knowledge_add_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut form = v_flex()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(tr.kb_add_file),
            )
            .child(
                Input::new(&self.kb_file_path_input)
                    .id("kb-file-path-input")
                    .small(),
            )
            .child(
                Textarea::new(&self.kb_file_content)
                    .accessibility_id("kb-file-content-input")
                    .appearance(true)
                    .bordered(true)
                    .w_full(),
            );
        form = form.child(
            h_flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("kb-import-file")
                        .outline()
                        .small()
                        .label(tr.kb_import_file)
                        .on_click(cx.listener(|this, _, _window, cx| this.pick_knowledge_file(cx))),
                )
                .child(
                    Button::new("kb-add-file")
                        .primary()
                        .small()
                        .label(tr.kb_add_file)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_knowledge_file(window, cx)
                        })),
                ),
        );
        form.into_any_element()
    }

    fn render_knowledge_tree(
        &mut self,
        kb: &KnowledgeBaseItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut tree = v_flex()
            .gap_1()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(tf(tr.kb_files_count, &[&kb.file_count.to_string()])),
            );
        if self.knowledge_files.is_empty() {
            tree = tree.child(
                div()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.kb_empty_files),
            );
        }
        for (idx, file) in self.knowledge_files.clone().into_iter().enumerate() {
            let depth = file.path.matches('/').count();
            let indent = 12. + depth as f32 * 16.;
            let name = file
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&file.path)
                .to_string();
            let path_for_delete = file.path.clone();
            let mut row = h_flex()
                .id(SharedString::from(format!("kb-file-{}", idx)))
                .test_support()
                .w_full()
                .items_center()
                .gap_2()
                .pl(px(indent))
                .py_1()
                .rounded(theme.radius)
                .hover(|this| this.bg(theme.list_hover))
                .child(
                    Icon::new(if file.is_dir {
                        IconName::Folder
                    } else {
                        IconName::FileText
                    })
                    .small()
                    .text_color(if file.is_dir {
                        theme.primary
                    } else {
                        theme.muted_foreground
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme.foreground)
                        .text_ellipsis()
                        .child(name),
                );
            if !file.is_dir {
                let path_for_open = file.path.clone();
                row = row.cursor_pointer().on_click(cx.listener(
                    move |this, _: &ClickEvent, _window, cx| {
                        this.open_knowledge_file(path_for_open.clone(), cx)
                    },
                ));
            }
            row = row.child(
                Button::new(SharedString::from(format!("delete-kb-file-{idx}")))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Delete)
                    .tooltip(tr.delete_knowledge_base)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.delete_knowledge_file(path_for_delete.clone(), cx)
                    })),
            );
            tree = tree.child(row);
        }
        tree.into_any_element()
    }

    fn render_knowledge_detail(
        &mut self,
        kb: KnowledgeBaseItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut right = v_flex().flex_1().min_w_0().gap_3();
        let mut header = v_flex()
            .gap_1()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(kb.name.clone()),
            );
        if !kb.description.trim().is_empty() {
            header = header.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(kb.description.clone()),
            );
        }
        right = right.child(header);
        right = right.child(self.render_knowledge_add_form(cx));
        right = right.child(self.render_knowledge_tree(&kb, cx));
        if let Some((path, content)) = self.knowledge_preview.clone() {
            right = right.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(format!("{}: {}", tr.kb_preview, path)),
                    )
                    .child(
                        div()
                            .id("kb-preview-scroll")
                            .max_h(px(320.))
                            .overflow_y_scrollbar()
                            .p_3()
                            .rounded(theme.radius)
                            .bg(theme.background)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(content),
                            ),
                    ),
            );
        }
        right.into_any_element()
    }

    fn render_knowledge_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if self.show_knowledge_form {
            body = body.child(self.render_knowledge_form(cx));
        }
        let left = self.render_knowledge_list(cx);
        let right = if let Some(kb) = self
            .active_knowledge_id
            .as_ref()
            .and_then(|id| self.knowledge_bases.iter().find(|kb| &kb.id == id).cloned())
        {
            self.render_knowledge_detail(kb, cx)
        } else {
            self.empty_state(
                IconName::HardDrive,
                tr.knowledge_title,
                tr.kb_select_hint,
                cx,
            )
        };
        body.child(
            h_flex()
                .w_full()
                .gap_4()
                .items_start()
                .child(left)
                .child(right),
        )
        .into_any_element()
    }

    fn render_memory_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        let add_form = v_flex()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(tr.add_memory),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().child(Input::new(&self.memory_input).small()))
                    .child(
                        div()
                            .w(px(150.))
                            .child(Input::new(&self.memory_category).small()),
                    )
                    .child(
                        Button::new("add-memory")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.add)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_memory(window, cx)),
                            ),
                    ),
            );
        body = body.child(add_form);
        body = body.child(
            h_flex().items_center().gap_2().child(
                div().flex_1().child(
                    Input::new(&self.memory_query)
                        .small()
                        .cleanable(true)
                        .prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(theme.muted_foreground),
                        ),
                ),
            ),
        );

        let scoped = self.nav_plane == NavPlane::Agents && self.selected_agent_id.is_some();
        if self.memories.is_empty() {
            body = body.child(self.empty_state(
                IconName::MemoryStick,
                tr.no_memories,
                if scoped {
                    tr.agent_no_memories_detail
                } else {
                    tr.no_memories_detail
                },
                cx,
            ));
        } else {
            for memory in self.memories.clone() {
                let id = memory.id.clone();
                body = body.child(
                    h_flex()
                        .items_start()
                        .gap_3()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                        .child(
                            Icon::new(IconName::MemoryStick)
                                .small()
                                .text_color(theme.primary),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme.foreground)
                                        .child(memory.content.clone()),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .when_some(memory.category.clone(), |this, cat| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(theme.muted)
                                                    .text_color(theme.muted_foreground)
                                                    .child(cat),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(short_time(&memory.created_at)),
                                        ),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!("delete-memory-{id}")))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Delete)
                                .tooltip(tr.delete_memory)
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    let agent_id = this.agent_scope_id();
                                    this.commands
                                        .unbounded_send(WorkerCommand::DeleteMemory {
                                            agent_id,
                                            id: id.clone(),
                                        })
                                        .ok();
                                    cx.notify();
                                })),
                        ),
                );
            }
        }

        body.into_any_element()
    }

    fn render_project_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut form = v_flex()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(tr.new_project),
                    ),
            );
        if !self.projects.is_empty() {
            form = form.child(
                h_flex().justify_end().child(
                    Button::new("cancel-project")
                        .ghost()
                        .small()
                        .label(tr.cancel)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.show_project_form = false;
                            cx.notify();
                        })),
                ),
            );
        }
        form.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div().w(px(220.)).child(
                        Input::new(&self.project_name)
                            .id("project-name-input")
                            .small(),
                    ),
                )
                .child(
                    div().flex_1().child(
                        Input::new(&self.project_desc)
                            .id("project-description-input")
                            .small(),
                    ),
                )
                .child(
                    Button::new("create-project")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label(tr.create)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.submit_project(window, cx)),
                        ),
                ),
        )
        .into_any_element()
    }

    fn render_project_overview(
        &mut self,
        project: ProjectItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let pid = project.id.clone();
        let trashed = project.trashed_at.is_some();
        let archived = project.status == "archived";
        let status_label = if trashed {
            tr.project_trashed.to_string()
        } else if archived {
            tr.project_archived.to_string()
        } else {
            tr.project_active.to_string()
        };
        let status_color = if trashed {
            theme.danger
        } else if archived {
            theme.warning
        } else {
            theme.success
        };
        v_flex()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                Icon::new(IconName::Folder)
                                    .small()
                                    .text_color(theme.primary),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .text_ellipsis()
                                    .child(project.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .text_color(status_color)
                                    .child(status_label),
                            ),
                    )
                    .child({
                        let id_archive = pid.clone();
                        let id_trash = pid.clone();
                        let id_restore = pid.clone();
                        h_flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .when(!trashed, |this| {
                                this.child(
                                    Button::new(SharedString::from(format!(
                                        "archive-{id_archive}"
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .label(if archived { tr.unarchive } else { tr.archive })
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::ArchiveProject {
                                                id: id_archive.clone(),
                                                archive: !archived,
                                            })
                                            .ok();
                                        cx.notify();
                                    })),
                                )
                            })
                            .when(!trashed, |this| {
                                this.child(
                                    Button::new(SharedString::from(format!("trash-{id_trash}")))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Delete)
                                        .tooltip(tr.move_to_trash)
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.commands
                                                .unbounded_send(WorkerCommand::TrashProject {
                                                    id: id_trash.clone(),
                                                })
                                                .ok();
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(trashed, |this| {
                                this.child(
                                    Button::new(SharedString::from(format!(
                                        "restore-{id_restore}"
                                    )))
                                    .outline()
                                    .xsmall()
                                    .icon(IconName::RotateCw)
                                    .label(tr.restore)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::RestoreProject {
                                                id: id_restore.clone(),
                                            })
                                            .ok();
                                        cx.notify();
                                    })),
                                )
                            })
                    }),
            )
            .child(div().text_xs().text_color(theme.muted_foreground).child(
                if project.description.trim().is_empty() {
                    tr.no_description.into()
                } else {
                    project.description.clone()
                },
            ))
            .when(!project.instructions.trim().is_empty(), |this| {
                this.child(
                    v_flex()
                        .gap_1()
                        .p_3()
                        .rounded(theme.radius)
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.project_instructions),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(project.instructions.clone()),
                        ),
                )
            })
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tf(tr.updated_at, &[&short_time(&project.updated_at)])),
            )
            .into_any_element()
    }

    fn render_project_shared(&mut self, pid: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let pid_pick = pid.clone();
        let mut shared = v_flex()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(tr.project_shared_files),
                    )
                    .child(
                        Button::new(SharedString::from(format!("project-upload-{}", pid)))
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.project_upload)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.commands
                                    .unbounded_send(WorkerCommand::PickProjectFile {
                                        project_id: pid_pick.clone(),
                                    })
                                    .ok();
                                cx.notify();
                            })),
                    ),
            );
        let uploads = self.project_uploads.get(&pid).cloned().unwrap_or_default();
        if uploads.is_empty() {
            shared = shared.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.project_no_shared_files),
            );
        } else {
            for upload in uploads {
                let pid_del = pid.clone();
                let uid = upload.id.clone();
                let upload_id_key = upload.id.clone();
                shared = shared.child(
                    h_flex()
                        .id(SharedString::from(format!(
                            "project-upload-row-{}",
                            upload.id
                        )))
                        .test_support()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_2()
                        .rounded(theme.radius)
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            Icon::new(IconName::FileText)
                                .small()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .text_ellipsis()
                                .child(upload.path.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format_size(upload.size.max(0) as u64)),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "project-upload-del-{}-{}",
                                pid, upload_id_key
                            )))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .tooltip(tr.delete_memory)
                            .on_click(cx.listener(
                                move |this, _, _window, cx| {
                                    this.commands
                                        .unbounded_send(WorkerCommand::DeleteProjectUpload {
                                            project_id: pid_del.clone(),
                                            upload_id: uid.clone(),
                                        })
                                        .ok();
                                    cx.notify();
                                },
                            )),
                        ),
                );
            }
        }
        shared.into_any_element()
    }

    fn render_project_agents(
        &mut self,
        project: ProjectItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let pid = project.id.clone();
        let project_agent_ids = project.agent_ids.clone();
        let project_agents: Vec<AgentItem> = self
            .agents
            .iter()
            .filter(|a| project_agent_ids.contains(&a.id))
            .cloned()
            .collect();
        let available_agents: Vec<AgentItem> = self
            .agents
            .iter()
            .filter(|a| !project_agent_ids.contains(&a.id))
            .cloned()
            .collect();
        let pid_for_add = pid.clone();
        let app = cx.entity();
        let add_width = self.dropdown_width("project-agent-add");
        let width_prepaint = add_width.clone();
        let add_dropdown = Button::new(SharedString::from(format!("project-agent-add-{}", pid)))
            .outline()
            .small()
            .icon(IconName::Plus)
            .label(tr.project_add_agent)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let width = add_width.get();
                let menu = if width > px(0.) {
                    menu.min_w(width).max_w(width)
                } else {
                    menu.min_w(px(180.))
                };
                if available_agents.is_empty() {
                    return menu
                        .item(PopupMenuItem::new(tr.project_all_agents_added).disabled(true));
                }
                available_agents.iter().fold(menu, |menu, agent| {
                    let agent = agent.clone();
                    let app = app.clone();
                    let pid = pid_for_add.clone();
                    let icon = if agent.is_proxy() {
                        IconName::Network
                    } else {
                        IconName::Bot
                    };
                    let label = display_agent_name(&agent, tr);
                    menu.item(
                        PopupMenuItem::new(label)
                            .icon(Icon::new(icon).xsmall())
                            .on_click(move |_, _, cx| {
                                let aid = agent.id.clone();
                                app.update(cx, |this, cx| {
                                    this.commands
                                        .unbounded_send(WorkerCommand::AddProjectAgent {
                                            project_id: pid.clone(),
                                            agent_id: aid.clone(),
                                        })
                                        .ok();
                                    cx.notify();
                                });
                            }),
                    )
                })
            });
        let add_control = div()
            .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
            .child(add_dropdown)
            .into_any_element();
        let mut agents_card = v_flex()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(tr.project_agents),
                    )
                    .child(add_control),
            );
        if project_agents.is_empty() {
            agents_card = agents_card.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.project_no_agents),
            );
        } else {
            for agent in project_agents {
                let pid_remove = pid.clone();
                let aid_remove = agent.id.clone();
                let is_proxy = agent.is_proxy();
                let accent = if is_proxy {
                    theme.warning
                } else {
                    theme.primary
                };
                let icon = if is_proxy {
                    IconName::Network
                } else {
                    IconName::Bot
                };
                let kind_label = if is_proxy {
                    tr.agent_proxy_label
                } else {
                    tr.agent_managed_label
                };
                let desc = display_agent_desc(&agent, tr);
                agents_card = agents_card.child(
                    h_flex()
                        .id(SharedString::from(format!(
                            "project-agent-row-{}-{}",
                            pid, agent.id
                        )))
                        .test_support()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_2()
                        .rounded(theme.radius)
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .child(Icon::new(icon).small().text_color(accent))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.foreground)
                                                .text_ellipsis()
                                                .child(display_agent_name(&agent, tr)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(accent.opacity(0.12))
                                                .text_color(accent)
                                                .child(kind_label),
                                        )
                                        .when(agent.is_builtin, |this| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(theme.primary.opacity(0.15))
                                                    .text_color(theme.primary)
                                                    .child(tr.default_badge),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .text_ellipsis()
                                        .child(desc),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "project-agent-remove-{}-{}",
                                pid, agent.id
                            )))
                            .ghost()
                            .xsmall()
                            .label(tr.project_remove_agent)
                            .on_click(cx.listener(
                                move |this, _, _window, cx| {
                                    this.commands
                                        .unbounded_send(WorkerCommand::RemoveProjectAgent {
                                            project_id: pid_remove.clone(),
                                            agent_id: aid_remove.clone(),
                                        })
                                        .ok();
                                    cx.notify();
                                },
                            )),
                        ),
                );
            }
        }
        agents_card.into_any_element()
    }

    fn render_project_threads(&mut self, pid: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut threads_card = v_flex()
            .gap_2()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(tr.project_threads),
            );
        let threads: Vec<ThreadSummary> = self
            .threads
            .iter()
            .filter(|t| t.project_id.as_deref() == Some(pid.as_str()))
            .cloned()
            .collect();
        if threads.is_empty() {
            threads_card = threads_card.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.no_conversations),
            );
        } else {
            for t in threads {
                let tid = t.id.clone();
                let title = display_thread_title(&t.title, tr).to_string();
                threads_card = threads_card.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_2()
                        .rounded(theme.radius)
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .child(div().flex_1().min_w_0().text_sm().child(title))
                        .child(
                            Button::new(SharedString::from(format!(
                                "project-thread-{}-{}",
                                pid, t.id
                            )))
                            .ghost()
                            .xsmall()
                            .label(tr.project_remove_thread)
                            .on_click(cx.listener(
                                move |this, _, _window, cx| {
                                    this.commands
                                        .unbounded_send(WorkerCommand::AssignThreadToProject {
                                            thread_id: tid.clone(),
                                            project_id: None,
                                        })
                                        .ok();
                                    cx.notify();
                                },
                            )),
                        ),
                );
            }
        }
        threads_card.into_any_element()
    }

    fn render_projects_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.projects_title,
            tr.projects_subtitle,
            IconName::Folder,
            h_flex()
                .gap_2()
                .child(
                    Button::new("refresh-projects")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_projects)
                        .accessibility_label(tr.refresh_projects)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshProjects)
                                .ok();
                            cx.notify();
                        })),
                )
                .into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        let show_form = self.show_project_form || self.projects.is_empty();
        if show_form {
            body = body.child(self.render_project_form(cx));
        }
        if !show_form {
            let selected_project = self
                .active_project_id
                .as_ref()
                .and_then(|id| self.projects.iter().find(|p| &p.id == id).cloned());
            if let Some(project) = selected_project {
                let pid = project.id.clone();
                body = body.child(self.render_project_overview(project.clone(), cx));
                body = body.child(self.render_project_shared(pid.clone(), cx));
                body = body.child(self.render_project_agents(project, cx));
                body = body.child(self.render_project_threads(pid, cx));
            } else if !self.projects.is_empty() {
                body = body.child(self.empty_state(
                    IconName::Folder,
                    tr.project_select_hint,
                    tr.projects_subtitle,
                    cx,
                ));
            }
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("projects-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    fn settings_row(&self, label: &str, value: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap_4()
            .py_1p5()
            .child(
                div()
                    .w(px(220.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.foreground)
                    .child(value),
            )
            .into_any_element()
    }

    fn settings_card(
        &self,
        title: &str,
        children: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        v_flex()
            .w_full()
            .gap_1()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .pb_1()
                    .child(title.to_string()),
            )
            .children(children)
            .into_any_element()
    }

    fn render_settings_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.settings_title,
            tr.settings_subtitle,
            IconName::Settings,
            div().into_any_element(),
            cx,
        );

        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();

        // Models
        let mut model_rows = Vec::new();
        for model in &self.config.models {
            let is_default = self.config.default_model.as_deref() == Some(model.name.as_str());
            let name = model.name.clone();
            let display = model.display_name.clone().unwrap_or_else(|| name.clone());
            let provider = model.provider.clone();
            let wire = model.model.clone();
            let base = model
                .base_url
                .clone()
                .unwrap_or_else(|| tr.provider_default.into());
            let cap_bool = |b: bool| if b { tr.yes } else { tr.no };
            let caps = tf(
                tr.model_caps,
                &[
                    cap_bool(model.supports_tools),
                    cap_bool(model.supports_vision),
                    cap_bool(model.thinking),
                    if model.api_key.as_deref().unwrap_or("").is_empty() {
                        tr.not_set
                    } else {
                        tr.configured
                    },
                ],
            );
            model_rows.push(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(theme.radius)
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(display),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .text_color(theme.muted_foreground)
                                    .child(tf(tr.model_badge, &[&name])),
                            )
                            .when(is_default, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.primary.opacity(0.15))
                                        .text_color(theme.primary)
                                        .child(tr.default_badge),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tf(tr.provider_upstream, &[&provider, &wire])),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.muted_foreground)
                            .child(tf(tr.base_url, &[&base])),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(caps),
                    )
                    .into_any_element(),
            );
        }
        if model_rows.is_empty() {
            model_rows.push(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tr.no_models)
                    .into_any_element(),
            );
        }
        body = body.child(self.settings_card(tr.models, model_rows, cx));
        body = body.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(tr.models_note),
        );

        let bool_str = |b: bool| if b { tr.yes } else { tr.no };
        let shell_value = if self.config.tools.shell_enabled {
            tf(
                tr.shell_enabled,
                &[&self.config.tools.shell_timeout_secs.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let sandbox_value = tf(
            tr.sandbox_value,
            &[
                &self.config.sandbox.root,
                bool_str(self.config.sandbox.allow_symlinks),
            ],
        );
        let memory_value = if self.config.memory.enabled {
            tf(
                tr.memory_value,
                &[
                    &self.config.memory.path,
                    &self.config.memory.max_entries.to_string(),
                ],
            )
        } else {
            tr.disabled.to_string()
        };
        let subagents_value = if self.config.subagents.enabled {
            tf(
                tr.subagents_value,
                &[&self.config.subagents.max_concurrent.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let summarization_value = if self.config.summarization.enabled {
            tf(
                tr.summarization_value,
                &[&self.config.summarization.max_context_tokens.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let token_budget_value = if self.config.token_budget.enabled {
            tf(
                tr.token_budget_value,
                &[&self.config.token_budget.max_tokens.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let rows = vec![
            self.settings_row(tr.project_root, self.root_display.clone(), cx),
            self.settings_row(tr.database, self.db_path.clone(), cx),
            self.settings_row(tr.storage_backend, self.config.storage.backend.clone(), cx),
            self.settings_row(
                tr.default_model,
                self.config.default_model_name().unwrap_or("-").to_string(),
                cx,
            ),
            self.settings_row(
                tr.agent,
                tf(
                    tr.agent_info,
                    &[
                        &self.config.agent.name,
                        &self.config.agent.max_turns.to_string(),
                    ],
                ),
                cx,
            ),
            self.settings_row(
                tr.plan_mode,
                bool_str(self.config.agent.plan_mode).to_string(),
                cx,
            ),
            self.settings_row(tr.shell_tool, shell_value, cx),
            self.settings_row(
                tr.approval_mode,
                match self.config.tools.approval_mode {
                    mortenx_core::config::ApprovalMode::Auto => tr.approval_auto,
                    mortenx_core::config::ApprovalMode::Always => tr.approval_always,
                    mortenx_core::config::ApprovalMode::Never => tr.approval_never,
                }
                .to_string(),
                cx,
            ),
            self.settings_row(tr.sandbox, sandbox_value, cx),
            self.settings_row(tr.memory, memory_value, cx),
            self.settings_row(
                tr.skills,
                tf(tr.skills_dirs, &[&self.config.skills.dirs.join(", ")]),
                cx,
            ),
            self.settings_row(tr.subagents, subagents_value, cx),
            self.settings_row(tr.summarization, summarization_value, cx),
            self.settings_row(tr.token_budget, token_budget_value, cx),
            self.settings_row(tr.language, self.lang.label().to_string(), cx),
            self.settings_row(
                tr.theme,
                if self.dark {
                    tr.theme_dark.to_string()
                } else {
                    tr.theme_light.to_string()
                },
                cx,
            ),
            self.settings_row(tr.upstream_note, tr.upstream_note_value.to_string(), cx),
        ];
        body = body.child(self.settings_card(tr.runtime, rows, cx));

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    fn render_pending_approvals(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.pending_approvals.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let approvals = self.pending_approvals.clone();
        let mut panel = v_flex()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.warning.opacity(0.08))
            .border_1()
            .border_color(theme.warning)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::CircleAlert)
                                    .small()
                                    .text_color(theme.warning),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(tf(tr.approval_queue, &[&approvals.len().to_string()])),
                            ),
                    )
                    .child(
                        Button::new("approve-all")
                            .primary()
                            .small()
                            .icon(IconName::Check)
                            .label(tr.approve_all)
                            .on_click(
                                cx.listener(|this, _, _window, cx| this.approve_all_approvals(cx)),
                            ),
                    ),
            );
        for approval in approvals {
            let approve_id = approval.approval_id.clone();
            let deny_id = approval.approval_id.clone();
            panel =
                panel.child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(theme.radius)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    v_flex()
                                        .gap_0p5()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.foreground)
                                                .child(tf(tr.approval_tool, &[&approval.tool])),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(theme.mono_font_family.clone())
                                                .text_color(theme.muted_foreground)
                                                .child(approval.arguments.clone()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "approve-{}",
                                                approval.approval_id
                                            )))
                                            .primary()
                                            .xsmall()
                                            .label(tr.approve)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.resolve_approval(approve_id.clone(), true, cx)
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "deny-{}",
                                                approval.approval_id
                                            )))
                                            .outline()
                                            .xsmall()
                                            .label(tr.deny)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.resolve_approval(deny_id.clone(), false, cx)
                                            })),
                                        ),
                                ),
                        ),
                );
        }
        Some(
            h_flex()
                .flex_shrink_0()
                .justify_center()
                .px_6()
                .pt_3()
                .child(div().w_full().max_w(px(940.)).child(panel))
                .into_any_element(),
        )
    }

    fn render_account_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.account_title,
            tr.account_subtitle,
            IconName::User,
            div().into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(760.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if let Some(user) = self.current_user.clone() {
            body = body.child(
                v_flex()
                    .gap_3()
                    .p_5()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(44.))
                                    .rounded_full()
                                    .bg(theme.primary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::User)
                                            .text_color(theme.primary_foreground),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(user.display_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("@{} · {}", user.username, user.email)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tf(tr.auth_logged_in_as, &[&user.username])),
                    )
                    .child(
                        h_flex().justify_end().child(
                            Button::new("logout")
                                .outline()
                                .small()
                                .label(tr.auth_logout)
                                .on_click(cx.listener(|this, _, _window, cx| this.logout(cx))),
                        ),
                    ),
            );
        } else {
            let is_register = self.auth_mode == AuthMode::Register;
            let mut form = v_flex()
                .gap_3()
                .p_5()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("auth-tab-login")
                                .small()
                                .when(!is_register, |b| b.primary())
                                .when(is_register, |b| b.ghost())
                                .label(tr.auth_login)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.auth_mode = AuthMode::Login;
                                    this.error_banner = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("auth-tab-register")
                                .small()
                                .when(is_register, |b| b.primary())
                                .when(!is_register, |b| b.ghost())
                                .label(tr.auth_register)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.auth_mode = AuthMode::Register;
                                    this.error_banner = None;
                                    cx.notify();
                                })),
                        ),
                );
            if is_register {
                form = form
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.auth_username),
                            )
                            .child(
                                Input::new(&self.auth_identifier_input)
                                    .id("auth-username-input")
                                    .small(),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.auth_email),
                            )
                            .child(
                                Input::new(&self.auth_email_input)
                                    .id("auth-email-input")
                                    .small(),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.auth_password),
                            )
                            .child(
                                Input::new(&self.auth_password_input)
                                    .id("auth-password-input")
                                    .small(),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.auth_display_name),
                            )
                            .child(
                                Input::new(&self.auth_display_name_input)
                                    .id("auth-display-name-input")
                                    .small(),
                            ),
                    );
            } else {
                form = form
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.auth_username),
                            )
                            .child(
                                Input::new(&self.auth_identifier_input)
                                    .id("auth-identifier-input")
                                    .small(),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr.auth_password),
                            )
                            .child(
                                Input::new(&self.auth_password_input)
                                    .id("auth-password-input")
                                    .small(),
                            ),
                    );
            }
            form = form.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        Button::new("auth-switch-mode")
                            .ghost()
                            .xsmall()
                            .label(if is_register {
                                tr.auth_switch_login
                            } else {
                                tr.auth_switch_register
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.auth_mode = if this.auth_mode == AuthMode::Register {
                                    AuthMode::Login
                                } else {
                                    AuthMode::Register
                                };
                                this.error_banner = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("auth-submit")
                            .primary()
                            .small()
                            .label(if is_register {
                                tr.auth_register_action
                            } else {
                                tr.auth_login_action
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_auth(window, cx)),
                            ),
                    ),
            );
            body = body.child(form);
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("account-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    fn render_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        if let Some(err) = &self.error_banner {
            return Some(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.danger.opacity(0.08))
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).small())
                    .child(div().text_xs().child(err.clone()))
                    .into_any_element(),
            );
        }
        if let Some(notice) = &self.notice_banner {
            return Some(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.success.opacity(0.08))
                    .text_color(theme.success)
                    .child(Icon::new(IconName::CircleCheck).small())
                    .child(div().text_xs().child(notice.clone()))
                    .into_any_element(),
            );
        }
        None
    }

    fn render_thread_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let Some(dialog) = self.thread_dialog else {
            return div().into_any_element();
        };
        let title = match dialog {
            ThreadDialog::Rename => tr.rename_title,
            ThreadDialog::Fork => tr.fork_title,
            ThreadDialog::Export => tr.export_title,
        };
        let mut panel = v_flex()
            .flex_shrink_0()
            .gap_2()
            .px_5()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.colors.list)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(title.to_string()),
            );
        if let Some(banner) = self.render_banner(cx) {
            panel = panel.child(banner);
        }
        match dialog {
            ThreadDialog::Rename => {
                panel = panel.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.rename_input).small()))
                        .child(
                            Button::new("cancel-rename")
                                .ghost()
                                .small()
                                .label(tr.cancel)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_thread_dialog(cx)),
                                ),
                        )
                        .child(
                            Button::new("save-rename")
                                .primary()
                                .small()
                                .label(tr.save)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_rename(window, cx)
                                })),
                        ),
                );
            }
            ThreadDialog::Fork => {
                panel = panel.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.fork_title_input).small()),
                        )
                        .child(
                            div().w(px(180.)).child(
                                Input::new(&self.fork_max_input).small().prefix(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(tr.fork_max_messages),
                                ),
                            ),
                        )
                        .child(
                            Button::new("cancel-fork")
                                .ghost()
                                .small()
                                .label(tr.cancel)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_thread_dialog(cx)),
                                ),
                        )
                        .child(
                            Button::new("confirm-fork")
                                .primary()
                                .small()
                                .label(tr.create)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.submit_fork(window, cx)),
                                ),
                        ),
                );
            }
            ThreadDialog::Export => {
                let is_json = self.export_format == "json";
                panel = panel.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.export_format.to_string()),
                        )
                        .child(
                            Button::new("export-format-markdown")
                                .small()
                                .when(!is_json, |b| b.primary())
                                .when(is_json, |b| b.outline())
                                .label(tr.export_markdown)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.export_format != "markdown" {
                                        this.toggle_export_format(window, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("export-format-json")
                                .small()
                                .when(is_json, |b| b.primary())
                                .when(!is_json, |b| b.outline())
                                .label(tr.export_json)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.export_format != "json" {
                                        this.toggle_export_format(window, cx);
                                    }
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.export_path.to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.export_path_input).small()),
                        )
                        .child(
                            Button::new("cancel-export")
                                .ghost()
                                .small()
                                .label(tr.cancel)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_thread_dialog(cx)),
                                ),
                        )
                        .child(
                            Button::new("confirm-export")
                                .primary()
                                .small()
                                .label(tr.export_chat)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_export(window, cx)
                                })),
                        ),
                );
            }
        }
        panel.into_any_element()
    }

    fn render_search_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.search_title,
            tr.search_subtitle,
            IconName::Search,
            div().into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        body = body.child(
            v_flex()
                .gap_2()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .child(
                    Input::new(&self.global_search)
                        .id("global-search-input")
                        .accessibility_id("global-search-input")
                        .cleanable(true)
                        .prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(theme.muted_foreground),
                        ),
                ),
        );
        let query = self.global_search_query.trim().to_string();
        if query.is_empty() {
            body = body.child(self.empty_state(
                IconName::Search,
                tr.search_empty,
                tr.search_empty_detail,
                cx,
            ));
        } else {
            let count = self.search_results.len();
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(tf(tr.search_result_count, &[&count.to_string(), &query])),
            );
            if self.search_results.is_empty() {
                body = body.child(self.empty_state(
                    IconName::Search,
                    tr.no_matching_conversations,
                    tr.search_empty_detail,
                    cx,
                ));
            }
            for result in self.search_results.clone() {
                let tid = result.thread_id.clone();
                let mut chips = h_flex().items_center().gap_1();
                for hit in &result.matched_in {
                    let label = match hit.as_str() {
                        "title" => tr.search_matched_title,
                        "message" => tr.search_matched_message,
                        other => other,
                    };
                    chips = chips.child(
                        div()
                            .text_xs()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(theme.muted)
                            .text_color(theme.muted_foreground)
                            .child(label.to_string()),
                    );
                }
                body = body.child(
                    v_flex()
                        .id(SharedString::from(format!(
                            "search-result-{}",
                            result.thread_id
                        )))
                        .w_full()
                        .gap_1()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.select_thread(tid.clone(), cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(display_thread_title(&result.title, tr)),
                                )
                                .child(
                                    h_flex().items_center().gap_2().child(chips).child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(short_time(&result.updated_at)),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(result.snippet.clone()),
                        ),
                );
            }
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("search-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    fn render_stats_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.stats_title,
            tr.stats_subtitle,
            IconName::ChartPie,
            h_flex()
                .gap_2()
                .child(
                    Button::new("refresh-stats")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_stats)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshStats)
                                .ok();
                            cx.notify();
                        })),
                )
                .into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if let Some(stats) = self.stats.clone() {
            let cards: Vec<(String, String, String)> = vec![
                (
                    tr.stat_threads.to_string(),
                    stats.threads.to_string(),
                    String::new(),
                ),
                (
                    tr.stat_runs.to_string(),
                    stats.runs_total.to_string(),
                    format!("{}: {}", tr.stat_active_runs, stats.runs_active),
                ),
                (
                    tr.stat_tokens.to_string(),
                    stats.total_tokens.to_string(),
                    tf(
                        tr.tokens_usage,
                        &[
                            &stats.input_tokens.to_string(),
                            &stats.output_tokens.to_string(),
                        ],
                    ),
                ),
                (
                    tr.stat_events.to_string(),
                    stats.events.to_string(),
                    String::new(),
                ),
                (
                    tr.stat_checkpoints.to_string(),
                    stats.checkpoints.to_string(),
                    String::new(),
                ),
                (
                    tr.stat_projects.to_string(),
                    stats.projects_active.to_string(),
                    format!(
                        "{}: {} · {}: {}",
                        tr.project_archived,
                        stats.projects_archived,
                        tr.project_trashed,
                        stats.projects_trashed
                    ),
                ),
                (
                    tr.stat_tasks.to_string(),
                    stats.tasks_total.to_string(),
                    format!("{}: {}", tr.task_enabled, stats.tasks_enabled),
                ),
            ];
            let mut grid = h_flex().w_full().flex_wrap().gap_3();
            for (label, value, detail) in cards {
                let mut card = v_flex()
                    .flex_1()
                    .min_w(px(190.))
                    .gap_1()
                    .p_4()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(value),
                    );
                if !detail.is_empty() {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(detail),
                    );
                }
                grid = grid.child(card);
            }
            body = body.child(grid);

            let mut status_rows: Vec<AnyElement> = Vec::new();
            for (status, count) in &stats.runs_by_status {
                status_rows.push(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .py_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(status_text(tr, status).to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.foreground)
                                .child(count.to_string()),
                        )
                        .into_any_element(),
                );
            }
            let mut status_card = v_flex()
                .w_full()
                .gap_1()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(tr.stat_by_status.to_string()),
                );
            if status_rows.is_empty() {
                status_card = status_card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("-"),
                );
            } else {
                status_card = status_card.children(status_rows);
            }
            body = body.child(status_card);

            let mut models_card = v_flex()
                .w_full()
                .gap_1()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .pb_1()
                        .child(tr.stat_models.to_string()),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .pb_1()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.stat_model.to_string()),
                        )
                        .child(
                            div()
                                .w(px(70.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.stat_runs_col.to_string()),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.stat_input_col.to_string()),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.stat_output_col.to_string()),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr.stat_total_col.to_string()),
                        ),
                );
            if stats.models.is_empty() {
                models_card = models_card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tr.stat_no_models.to_string()),
                );
            }
            for model in &stats.models {
                models_card = models_card.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(model.model_name.clone()),
                        )
                        .child(
                            div()
                                .w(px(70.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(model.runs.to_string()),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(model.input_tokens.to_string()),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(model.output_tokens.to_string()),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(model.total_tokens.to_string()),
                        ),
                );
            }
            body = body.child(models_card);
        } else {
            body = body.child(
                div()
                    .py_8()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("…"),
            );
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("stats-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    fn render_tasks_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.tasks_title,
            tr.tasks_subtitle,
            IconName::Calendar,
            h_flex()
                .gap_2()
                .child(
                    Button::new("refresh-tasks")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_tasks)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshTasks)
                                .ok();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("new-task")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label(tr.new_task)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.show_task_form = !this.show_task_form;
                            cx.notify();
                        })),
                )
                .into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if self.show_task_form {
            body = body.child(
                v_flex()
                    .gap_3()
                    .p_4()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(tr.create_task.to_string()),
                    )
                    .child(Input::new(&self.task_name).small())
                    .child(Input::new(&self.task_schedule).small())
                    .child(Input::new(&self.task_model).small())
                    .child(
                        Textarea::new(&self.task_prompt)
                            .appearance(true)
                            .bordered(true)
                            .w_full(),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("cancel-task")
                                    .ghost()
                                    .small()
                                    .label(tr.cancel)
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.show_task_form = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("create-task")
                                    .primary()
                                    .small()
                                    .label(tr.create_task)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_task(window, cx)
                                    })),
                            ),
                    ),
            );
        }
        if self.tasks.is_empty() {
            body = body.child(self.empty_state(
                IconName::Calendar,
                tr.no_tasks,
                tr.no_tasks_detail,
                cx,
            ));
        }
        for task in self.tasks.clone() {
            let trigger_id = task.id.clone();
            let toggle_id = task.id.clone();
            let delete_id = task.id.clone();
            let toggle_enabled = !task.enabled;
            let status_badge = if task.enabled {
                tr.task_enabled
            } else {
                tr.task_paused
            };
            let badge_color = if task.enabled {
                theme.success
            } else {
                theme.muted_foreground
            };
            let next_run = task
                .next_run_at
                .clone()
                .unwrap_or_else(|| tr.task_never.into());
            let last_run = match (&task.last_run_at, &task.last_status) {
                (Some(at), Some(status)) => tf(tr.task_last_run, &[at, status_text(tr, status)]),
                (Some(at), None) => tf(tr.task_last_run, &[at, "-"]),
                _ => tf(tr.task_last_run, &[tr.task_never, "-"]),
            };
            let mut card = v_flex()
                .w_full()
                .gap_2()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(task.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.muted)
                                        .text_color(badge_color)
                                        .child(status_badge.to_string()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.muted)
                                        .text_color(theme.muted_foreground)
                                        .child(task.schedule.clone()),
                                ),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "trigger-task-{}",
                                        task.id
                                    )))
                                    .outline()
                                    .small()
                                    .icon(IconName::Play)
                                    .label(tr.task_trigger)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::TriggerTask {
                                                id: trigger_id.clone(),
                                            })
                                            .ok();
                                        this.error_banner = None;
                                        this.notice_banner = None;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "toggle-task-{}",
                                        task.id
                                    )))
                                    .ghost()
                                    .small()
                                    .label(if toggle_enabled {
                                        tr.task_enable
                                    } else {
                                        tr.task_disable
                                    })
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::ToggleTask {
                                                id: toggle_id.clone(),
                                                enabled: toggle_enabled,
                                            })
                                            .ok();
                                        this.error_banner = None;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "delete-task-{}",
                                        task.id
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Delete)
                                    .tooltip(tr.task_delete)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::DeleteTask {
                                                id: delete_id.clone(),
                                            })
                                            .ok();
                                        this.error_banner = None;
                                        cx.notify();
                                    })),
                                ),
                        ),
                );
            if !task.prompt.trim().is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(task.prompt.clone()),
                );
            }
            let mut meta = format!("{} · {}", tf(tr.task_next_run, &[&next_run]), last_run);
            if let Some(model) = &task.model_name {
                meta.push_str(&format!(" · {}: {}", tr.model, model));
            }
            if let Some(tid) = &task.thread_id {
                meta.push_str(&format!(" · thread: {tid}"));
            }
            card = card.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(meta),
            );
            body = body.child(card);
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("tasks-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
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
        self.render_root(cx)
    }
}

fn is_default_title(title: &str) -> bool {
    title == "New Conversation" || title == "新对话"
}

fn display_agent_name(agent: &AgentItem, tr: &Messages) -> String {
    if agent.is_builtin {
        tr.builtin_agent_name.to_string()
    } else {
        agent.name.clone()
    }
}

fn display_agent_desc(agent: &AgentItem, tr: &Messages) -> String {
    if agent.is_builtin {
        tr.builtin_agent_desc.to_string()
    } else {
        agent.description.clone()
    }
}

fn display_thread_title(title: &str, tr: &Messages) -> String {
    if title.trim().is_empty() || is_default_title(title) {
        tr.new_conversation.to_string()
    } else {
        title.to_string()
    }
}

fn status_text(tr: &Messages, status: &str) -> &'static str {
    match status {
        "idle" => tr.status_idle,
        "pending" => tr.status_pending,
        "starting" => tr.status_starting,
        "running" => tr.status_running,
        "cancelling" => tr.status_cancelling,
        "paused" => tr.run_paused,
        "success" => tr.status_success,
        "error" => tr.status_error,
        "cancelled" => tr.status_cancelled,
        "interrupted" => tr.status_interrupted,
        _ => tr.status_idle,
    }
}

fn localize_activity(tr: &Messages, entry: &ActivityEntry) -> (String, String) {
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

fn single_line_preview(content: &str) -> String {
    content.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn context_preview_needs_expand(content: &str) -> bool {
    if content.contains('\n') || content.contains('\r') {
        return true;
    }
    let units: f32 = content
        .chars()
        .map(|ch| if ch.is_ascii() { 0.5 } else { 1.0 })
        .sum();
    units > CONTEXT_MESSAGE_COLLAPSED_UNITS
}

fn truncate_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max).collect();
        format!("{truncated}…")
    }
}

fn short_time(ts: &str) -> String {
    let t = ts.replace('T', " ");
    t.chars().take(16).collect()
}

fn format_size(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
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

#[cfg(test)]
mod tests {
    use super::{apply_theme, MortenxApp, NavPlane};
    use crate::bridge::{Bridge, WorkerCommand, WorkerEvent};
    use crate::types::default_desktop_config;
    use gpui_kit::base::Root;
    use gpui_kit::component::ThemeMode;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        px, size, AnyWindowHandle, App, AppContext as _, Context, Entity, Pixels, Render, Size,
        TestAppContext, Window, WindowHandle,
    };

    fn open_window<V: Render>(
        cx: &mut TestAppContext,
        size: Option<Size<Pixels>>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> (WindowHandle<Root>, Entity<V>) {
        let mut content = None;
        let build = |window: &mut Window, cx: &mut Context<Root>| {
            let view = build(window, cx);
            content = Some(view.clone());
            Root::new(view, window, cx)
        };
        let window = match size {
            Some(size) => cx.open_window(size, build),
            None => cx.add_window(build),
        };
        (window, content.expect("window builder ran"))
    }

    #[gpui_kit::test]
    fn app_renders_navigates_and_streams_ui(cx: &mut TestAppContext) {
        use crate::types::{
            models_from_config, ProjectItem, ProjectUploadItem, ThreadSummary, UiMessage,
            UiToolCall, UsageInfo,
        };
        use futures::channel::mpsc;

        cx.update(gpui_kit::init);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".mortenx")).unwrap();
        std::fs::write(
            dir.path().join(".mortenx/preferences.json"),
            r#"{"language":"zh-CN"}"#,
        )
        .unwrap();
        let cfg = default_desktop_config();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::unbounded::<crate::bridge::WorkerEvent>();
        let bridge = Bridge {
            commands: cmd_tx,
            events: evt_rx,
        };
        let cfg_for_app = cfg.clone();
        let root = dir.path().to_path_buf();
        let (handle, app) = open_window(cx, Some(size(px(1280.), px(820.))), move |window, cx| {
            cx.new(|cx| MortenxApp::new(cfg_for_app.clone(), root.clone(), bridge, window, cx))
        });

        // Feed initial worker events on the test thread (deterministic scheduler).
        for event in [
            WorkerEvent::Ready {
                models: models_from_config(&cfg),
                default_model: Some("mock".into()),
                root: dir.path().display().to_string(),
                db_path: dir.path().join(".mortenx/mortenx.db").display().to_string(),
            },
            WorkerEvent::Threads { threads: vec![] },
            WorkerEvent::Skills {
                agent_id: None,
                skills: vec![],
            },
            WorkerEvent::Memory {
                agent_id: None,
                items: vec![],
                query: None,
            },
            WorkerEvent::McpServers {
                agent_id: None,
                servers: vec![],
            },
            WorkerEvent::Agents {
                agents: vec![crate::types::AgentItem {
                    id: mortenx_runtime::BUILTIN_AGENT_ID.into(),
                    name: "Default Agent".into(),
                    description: "Built-in default agent used for new chats".into(),
                    kind: "managed".into(),
                    model: String::new(),
                    system_prompt: String::new(),
                    max_turns: 50,
                    endpoint: String::new(),
                    remote_agent: String::new(),
                    api_key: String::new(),
                    protocol: String::new(),
                    command: String::new(),
                    args: Vec::new(),
                    skills: Vec::new(),
                    knowledge_bases: Vec::new(),
                    is_builtin: true,
                    created_at: "2026-01-01T00:00:00Z".into(),
                    updated_at: "2026-01-01T00:00:00Z".into(),
                }],
            },
            WorkerEvent::Projects { projects: vec![] },
        ] {
            evt_tx.unbounded_send(event).unwrap();
        }
        cx.run_until_parked();
        let models_loaded = cx.update(|cx| !app.read(cx).models.is_empty());
        assert!(models_loaded);
        assert_eq!(
            cx.update(|cx| app.read(cx).active_agent_id.clone()),
            Some(mortenx_runtime::BUILTIN_AGENT_ID.to_string())
        );

        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("new-chat").is_some());
            assert!(window.try_find("send-message").is_some());
            assert!(window.try_find("panel-new-chat").is_some());

            // Localization: starts in Chinese, toggles to English and back.
            assert_eq!(window.find("nav-Search").label(), Some("搜索"));
            window.click("language-toggle", cx);
            window.render_frame(cx);
            assert_eq!(window.find("nav-Search").label(), Some("Search"));
            let root = app.read(cx).root.clone();
            let prefs = std::fs::read_to_string(root.join(".mortenx/preferences.json")).unwrap();
            assert!(prefs.contains("en-US"));
            window.click("language-toggle", cx);
            window.render_frame(cx);
            assert_eq!(window.find("nav-Search").label(), Some("搜索"));

            // Default plane is Chat; plane switcher is a dropdown in the brand header.
            assert!(window.try_find("plane-switcher").is_some());
            assert!(window.try_find("plane-data").is_none());
            assert!(window.try_find("plane-control").is_none());
            assert!(window.try_find("plane-infrastructure").is_none());
            assert!(window.try_find("nav-Search").is_some());
            assert!(window.try_find("nav-Sessions").is_none());
            assert!(window.try_find("nav-Tasks").is_none());
            assert!(window.try_find("nav-Stats").is_none());
            assert!(window.try_find("nav-Agents").is_none());

            let nav_keys = ["Search"];
            let icon_x: Vec<Pixels> = nav_keys
                .iter()
                .map(|l| {
                    let id = format!("nav-icon-{l}");
                    window.find(id).bounds().origin.x
                })
                .collect();
            let text_x: Vec<Pixels> = nav_keys
                .iter()
                .map(|l| {
                    let id = format!("nav-text-{l}");
                    window.find(id).bounds().origin.x
                })
                .collect();
            assert!(
                icon_x.windows(2).all(|w| w[0] == w[1]),
                "icon x mismatch: {icon_x:?}"
            );
            assert!(
                text_x.windows(2).all(|w| w[0] == w[1]),
                "label x mismatch: {text_x:?}"
            );
            assert!(
                text_x[0] > icon_x[0],
                "labels must sit to the right of icons"
            );
            let nav_left = window.find("nav-Search").bounds().origin.x;
            assert!(
                icon_x[0] > nav_left,
                "icons must be left-aligned inside padded nav row"
            );

            // Connections plane is intentionally empty; Data/Management switch views.
            app.update(cx, |this, cx| {
                this.switch_plane(NavPlane::Infrastructure, cx)
            });
            window.render_frame(cx);
            assert!(window.try_find("infra-empty").is_some());
            assert!(window.try_find("nav-Search").is_none());
            assert!(window.try_find("nav-Agents").is_none());

            app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
            window.render_frame(cx);
            assert!(window.try_find("new-chat").is_some());
            assert!(window.try_find("send-message").is_some());
            assert!(window.try_find("nav-Search").is_some());

            app.update(cx, |this, cx| this.switch_plane(NavPlane::Control, cx));
            window.render_frame(cx);
            assert!(window.try_find("nav-Agents").is_none());
            assert!(window.try_find("nav-Skills").is_some());
            assert!(window.try_find("nav-Knowledge").is_some());
            assert!(window.try_find("nav-Memory").is_none());
            assert!(window.try_find("nav-Mcp").is_some());
            assert!(window.try_find("nav-Tasks").is_some());
            assert!(window.try_find("nav-Stats").is_some());
            assert!(window.try_find("nav-Projects").is_none());
            assert!(window.try_find("nav-Settings").is_some());
            assert!(window.try_find("nav-Search").is_none());

            // Dedicated Agents plane lists agents in the sidebar and opens the selected agent detail.
            app.update(cx, |this, cx| this.switch_plane(NavPlane::Agents, cx));
            window.render_frame(cx);
            assert!(window.try_find("tab-agent").is_none());
            assert!(window.try_find("new-agent").is_some());
            assert!(window.try_find("new-agent-sidebar").is_some());
            assert!(window
                .try_find(format!(
                    "sidebar-agent-{}",
                    mortenx_runtime::BUILTIN_AGENT_ID
                ))
                .is_some());
            assert!(window.try_find("refresh-agents").is_some());
            assert!(window.try_find("agent-tab-agents").is_some());
            assert!(window.try_find("agent-tab-skills").is_some());
            assert!(window.try_find("agent-tab-knowledge").is_some());
            assert!(window.try_find("agent-tab-memory").is_some());
            assert!(window.try_find("agent-tab-mcp").is_some());
            assert!(window.try_find("agent-tab-sessions").is_some());
            assert!(window
                .try_find(format!("agent-row-{}", mortenx_runtime::BUILTIN_AGENT_ID))
                .is_some());
            assert!(window
                .try_find(format!(
                    "delete-agent-{}",
                    mortenx_runtime::BUILTIN_AGENT_ID
                ))
                .is_none());

            // Managed and Proxy creation forms use different fields/styles.
            window.click("new-agent", cx);
            window.render_frame(cx);
            assert!(window.try_find("agent-form-managed").is_some());
            assert!(window.try_find("agent-model-input").is_some());
            assert!(window.try_find("agent-max-turns-input").is_some());
            assert!(window.try_find("agent-endpoint-input").is_none());
            window.click("agent-type-proxy", cx);
            window.render_frame(cx);
            assert!(window.try_find("agent-form-proxy").is_some());
            assert!(window.try_find("agent-endpoint-input").is_some());
            assert!(window.try_find("agent-api-key-input").is_some());
            assert!(window.try_find("agent-model-input").is_none());
            window.click("cancel-agent-form", cx);
            window.render_frame(cx);
            assert!(window.try_find("agent-form-proxy").is_none());

            window.click("agent-tab-skills", cx);
            window.render_frame(cx);
            assert!(window.try_find("new-skill").is_some());
            assert!(window.try_find("refresh-skills").is_some());
            assert!(window.try_find("agent-tab-knowledge").is_some());
            assert!(window.try_find("agent-tab-memory").is_some());
            assert!(window.try_find("agent-tab-mcp").is_some());
            assert!(window.try_find("agent-tab-sessions").is_some());

            window.click("agent-tab-knowledge", cx);
            window.render_frame(cx);
            assert!(window.try_find("new-knowledge-base").is_some());
            assert!(window.try_find("refresh-knowledge-bases").is_some());
            assert!(window.try_find("new-skill").is_none());

            window.click("agent-tab-memory", cx);
            window.render_frame(cx);
            assert!(window.try_find("add-memory").is_some());
            assert!(window.try_find("refresh-memory").is_some());
            assert!(window.try_find("new-skill").is_none());

            window.click("agent-tab-mcp", cx);
            window.render_frame(cx);
            assert!(window.try_find("new-skill").is_none());
            assert!(window.try_find("send-message").is_none());

            window.click("agent-tab-skills", cx);
            window.render_frame(cx);
            assert!(window.try_find("new-skill").is_some());

            app.update(cx, |this, cx| this.switch_plane(NavPlane::Projects, cx));
            window.render_frame(cx);
            assert!(window.try_find("new-project").is_some());
            assert!(window.try_find("create-project").is_some());
            assert!(window.try_find("nav-Settings").is_none());
            app.update(cx, |this, cx| this.switch_plane(NavPlane::Control, cx));
            window.render_frame(cx);
            window.click("nav-Settings", cx);
            window.render_frame(cx);
            assert!(window.try_find("settings-theme").is_none());
            assert!(window.try_find("settings-language").is_none());
            window.click("nav-Tasks", cx);
            window.render_frame(cx);
            assert!(window.try_find("refresh-tasks").is_some());
            assert!(window.try_find("new-task").is_some());
            window.click("nav-Stats", cx);
            window.render_frame(cx);
            assert!(window.try_find("refresh-stats").is_some());
            app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
            window.render_frame(cx);
            window.click("nav-Search", cx);
            window.render_frame(cx);
            assert!(window.try_find("thread-search-input").is_some());
            assert!(window.try_find("thread-search-placeholder").is_some());
            assert!(window.try_find("global-search-input").is_none());
            assert!(window.try_find("send-message").is_some());
            window.click("thread-search-placeholder", cx);
            window.render_frame(cx);
            assert!(window.try_find("thread-search-placeholder").is_none());
            window.click("close-sidebar-search", cx);
            window.render_frame(cx);
            assert!(window.try_find("thread-search-input").is_none());

            app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
            window.render_frame(cx);
            assert!(window.try_find("new-chat").is_some());
            assert!(window.try_find("send-message").is_some());
            window.click("tab-agent", cx);
            window.render_frame(cx);
            assert!(window.try_find("panel-agent-agents").is_some());
            assert!(window.try_find("panel-agent-skills").is_some());
            assert!(window.try_find("panel-agent-memory").is_some());
            assert!(window.try_find("panel-agent-mcp").is_some());

            // Sidebar can be folded into an icon rail and expanded again.
            window.click("toggle-sidebar", cx);
            window.render_frame(cx);
            assert!(window.try_find("nav-icon-Search").is_none());
            assert!(window.try_find("toggle-sidebar").is_some());
            window.click("toggle-sidebar", cx);
            window.render_frame(cx);
            assert!(window.try_find("nav-icon-Search").is_some());
        })
        .unwrap();
        // Fill composer programmatically then click Send; the UI emits a worker command.
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            app.update(cx, |app, cx| {
                app.active_agent_id = Some("agent_test".into());
                app.active_agent_name = Some("Test Agent".into());
                app.composer
                    .update(cx, |state, cx| state.set_value("hello ui", window, cx));
            });
            window.render_frame(cx);
            window.click("send-message", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let text = loop {
            let command = cmd_rx
                .try_recv()
                .expect("send-message should emit WorkerCommand");
            match command {
                WorkerCommand::SendMessage { text, model, .. } => {
                    assert_eq!(model.as_deref(), Some("mock"));
                    break text;
                }
                _ => continue,
            }
        };
        assert_eq!(text, "hello ui");

        // Simulate the worker stream events for the new thread.
        let thread = ThreadSummary {
            id: "thread_ui_test".into(),
            title: "hello ui".into(),
            project_id: None,
            agent_id: None,
            updated_at: "2026-01-01T00:00:00.000Z".into(),
            created_at: "2026-01-01T00:00:00.000Z".into(),
        };
        let user_msg = UiMessage::user("hello ui");
        let mut intermediate = UiMessage::user("[mock] calling read_file");
        intermediate.id = "assistant_step".into();
        intermediate.role = "assistant".into();
        intermediate.tool_calls = vec![UiToolCall {
            id: "call_1".into(),
            name: "read_file".into(),
            arguments: "{\"path\":\"a.txt\"}".into(),
        }];
        let mut tool_msg = UiMessage::user("file content result\nsecond line");
        tool_msg.id = "tool_step".into();
        tool_msg.role = "tool".into();
        tool_msg.tool_name = Some("read_file".into());
        let mut assistant = UiMessage::user("[mock] hello ui");
        assistant.id = "assistant_final".into();
        assistant.role = "assistant".into();
        let usage = UsageInfo {
            input_tokens: 12,
            output_tokens: 8,
            total_tokens: 20,
        };
        for event in [
            WorkerEvent::ThreadCreated {
                thread: thread.clone(),
            },
            WorkerEvent::ThreadSelected {
                thread: thread.clone(),
                messages: vec![],
                artifacts: vec![],
            },
            WorkerEvent::Context {
                thread_id: thread.id.clone(),
                messages: vec![
                    crate::types::ContextMessage {
                        id: "ctx_sys".into(),
                        role: "system".into(),
                        content: "system prompt".into(),
                        created_at: Some("2026-01-01T00:00:00Z".into()),
                        hidden: false,
                        bytes: 13,
                        tokens: 8,
                    },
                    crate::types::ContextMessage {
                        id: "ctx_long".into(),
                        role: "tool".into(),
                        content: "x".repeat(420),
                        created_at: Some("2026-01-01T00:03:00Z".into()),
                        hidden: false,
                        bytes: 420,
                        tokens: 109,
                    },
                    crate::types::ContextMessage {
                        id: "ctx_old".into(),
                        role: "user".into(),
                        content: "hello ui".into(),
                        created_at: Some("2026-01-01T00:01:00Z".into()),
                        hidden: false,
                        bytes: 8,
                        tokens: 6,
                    },
                    crate::types::ContextMessage {
                        id: "ctx_new".into(),
                        role: "assistant".into(),
                        content: "[mock] hello ui".into(),
                        created_at: Some("2026-01-01T00:02:00Z".into()),
                        hidden: false,
                        bytes: 16,
                        tokens: 10,
                    },
                    crate::types::ContextMessage {
                        id: "ctx_tool".into(),
                        role: "tool".into(),
                        content: "tool result".into(),
                        created_at: Some("2026-01-01T00:01:30Z".into()),
                        hidden: false,
                        bytes: 11,
                        tokens: 7,
                    },
                ],
            },
            WorkerEvent::Transcript {
                thread_id: thread.id.clone(),
                messages: vec![user_msg.clone()],
            },
            WorkerEvent::RunStarted {
                thread_id: thread.id.clone(),
                run_id: "run_ui_test".into(),
                model: "mock-1".into(),
            },
            WorkerEvent::Transcript {
                thread_id: thread.id.clone(),
                messages: vec![
                    user_msg.clone(),
                    intermediate.clone(),
                    tool_msg.clone(),
                    assistant.clone(),
                ],
            },
            WorkerEvent::Title {
                thread_id: thread.id.clone(),
                title: "hello ui".into(),
            },
            WorkerEvent::Usage {
                thread_id: thread.id.clone(),
                run_id: "run_ui_test".into(),
                usage,
            },
            WorkerEvent::RunFinished {
                thread_id: thread.id.clone(),
                run_id: "run_ui_test".into(),
                status: "success".into(),
                error: None,
                stop_reason: None,
                title: Some("hello ui".into()),
                usage: Some(usage),
            },
        ] {
            evt_tx.unbounded_send(event).unwrap();
        }
        cx.run_until_parked();
        cx.run_until_parked();

        let state = cx.update(|cx| {
            let app = app.read(cx);
            (
                app.messages.len(),
                app.active_thread_id.clone(),
                app.active_thread_title.clone(),
                app.usage.is_some(),
                app.activity.len(),
                app.is_running,
            )
        });
        assert!(state.0 >= 2, "messages: {}", state.0);
        assert_eq!(state.1.as_deref(), Some("thread_ui_test"));
        assert_eq!(state.2, "hello ui");
        assert!(state.3);
        assert!(state.4 > 0);
        assert!(!state.5);
        // Re-render after completion to assert the final chat UI stays healthy.
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("send-message").is_some());
            assert!(window.try_find("tab-files").is_some());
            assert!(window.try_find("tab-context").is_some());
            assert!(window.try_find("toggle-right-panel").is_some());

            // Historical intermediate assistant/tool messages collapse by default;
            // user question and final answer stay expanded.
            assert!(window.try_find("msg-assistant_final").is_some());
            assert!(window.try_find("msg-assistant_step").is_some());
            assert!(window.try_find("msg-tool_step").is_some());
            assert!(!app
                .read(cx)
                .expanded_chat_messages
                .contains("assistant_step"));
            assert!(!app.read(cx).expanded_chat_messages.contains("tool_step"));

            let collapsed_tool_height = window.find("msg-tool_step").bounds().size.height;
            window.click("msg-tool_step", cx);
            window.render_frame(cx);
            assert!(app.read(cx).expanded_chat_messages.contains("tool_step"));
            let expanded_tool_height = window.find("msg-tool_step").bounds().size.height;
            assert!(expanded_tool_height > collapsed_tool_height);
            window.click("msg-tool_step", cx);
            window.render_frame(cx);
            assert!(!app.read(cx).expanded_chat_messages.contains("tool_step"));

            let collapsed_step_height = window.find("msg-assistant_step").bounds().size.height;
            window.click("msg-assistant_step", cx);
            window.render_frame(cx);
            assert!(app
                .read(cx)
                .expanded_chat_messages
                .contains("assistant_step"));
            let expanded_step_height = window.find("msg-assistant_step").bounds().size.height;
            assert!(expanded_step_height > collapsed_step_height);
            window.click("msg-assistant_step", cx);
            window.render_frame(cx);
            assert!(!app
                .read(cx)
                .expanded_chat_messages
                .contains("assistant_step"));
            // Context tab shows all role categories and messages newest-first.
            window.click("tab-context", cx);
            window.render_frame(cx);
            assert!(window.try_find("context-msg-ctx_sys").is_some());
            assert!(window.try_find("context-msg-ctx_old").is_some());
            assert!(window.try_find("context-msg-ctx_new").is_some());
            assert!(window.try_find("context-msg-ctx_tool").is_some());
            assert!(window.try_find("context-msg-ctx_long").is_some());
            let y_long = window.find("context-msg-ctx_long").bounds().origin.y;
            let y_new = window.find("context-msg-ctx_new").bounds().origin.y;
            let y_tool = window.find("context-msg-ctx_tool").bounds().origin.y;
            let y_old = window.find("context-msg-ctx_old").bounds().origin.y;
            assert!(y_long < y_new, "newest message should be first");
            assert!(y_new < y_tool, "messages should be time-descending");
            assert!(y_tool < y_old, "messages should be time-descending");

            // Long context messages are collapsed by default and toggle on click.
            let collapsed_height = window.find("context-msg-ctx_long").bounds().size.height;
            let expanded_before = app.read(cx).expanded_context_messages.contains("ctx_long");
            assert!(!expanded_before);
            window.click("context-msg-ctx_long", cx);
            window.render_frame(cx);
            let expanded_after = app.read(cx).expanded_context_messages.contains("ctx_long");
            assert!(expanded_after);
            let expanded_height = window.find("context-msg-ctx_long").bounds().size.height;
            assert!(
                expanded_height > collapsed_height,
                "expanded message should be taller"
            );
            window.click("context-msg-ctx_long", cx);
            window.render_frame(cx);
            let collapsed_again = app.read(cx).expanded_context_messages.contains("ctx_long");
            assert!(!collapsed_again);
            // Thread actions are folded into a dropdown menu.
            assert!(window.try_find("thread-actions").is_some());
            assert!(window.try_find("rename-thread").is_none());
            assert!(window.try_find("fork-thread").is_none());
            assert!(window.try_find("export-thread").is_none());

            // Rename (menu item 0)
            window.click("thread-actions", cx);
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("popup-menu").is_some());
            window.click(0usize, cx);
            window.render_frame(cx);
            assert!(window.try_find("save-rename").is_some());
            window.click("cancel-rename", cx);
            window.render_frame(cx);
            assert!(window.try_find("save-rename").is_none());
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            // Fork (menu item 1)
            window.click("thread-actions", cx);
            window.render_frame(cx);
            window.render_frame(cx);
            window.click(1usize, cx);
            window.render_frame(cx);
            assert!(window.try_find("confirm-fork").is_some());
            window.click("cancel-fork", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            // Export (menu item 2)
            window.click("thread-actions", cx);
            window.render_frame(cx);
            window.render_frame(cx);
            window.click(2usize, cx);
            window.render_frame(cx);
            assert!(window.try_find("confirm-export").is_some());
            window.click("cancel-export", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();

        // Move-thread menu: the small folder button after the thread tab expands
        // a project list; choosing a project emits the move command.
        let project = ProjectItem {
            id: "proj_ui_test".into(),
            name: "UI Project".into(),
            description: String::new(),
            instructions: String::new(),
            status: "active".into(),
            trashed_at: None,
            updated_at: "2026-01-01T00:00:00.000Z".into(),
            agent_ids: vec![mortenx_runtime::BUILTIN_AGENT_ID.into()],
        };
        evt_tx
            .unbounded_send(WorkerEvent::Projects {
                projects: vec![project],
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("move-thread_ui_test").is_some());
            window.click("move-thread_ui_test", cx);
            window.render_frame(cx);
            assert!(window.try_find("move-thread-none-thread_ui_test").is_some());
            assert!(window
                .try_find("move-thread-thread_ui_test-proj_ui_test")
                .is_some());
            window.click("move-thread-thread_ui_test-proj_ui_test", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        let moved = loop {
            match cmd_rx.try_recv() {
                Ok(WorkerCommand::AssignThreadToProject {
                    thread_id,
                    project_id,
                }) => break (thread_id, project_id),
                Ok(_) => continue,
                Err(_) => panic!("move menu should emit AssignThreadToProject"),
            }
        };
        assert_eq!(moved.0, "thread_ui_test");
        assert_eq!(moved.1.as_deref(), Some("proj_ui_test"));

        // Project view: left browser lists projects; clicking shows shared
        // files and project agents in the middle detail area.
        evt_tx
            .unbounded_send(WorkerEvent::ProjectUploads {
                project_id: "proj_ui_test".into(),
                uploads: vec![ProjectUploadItem {
                    id: "up_ui_test".into(),
                    project_id: "proj_ui_test".into(),
                    name: "readme.md".into(),
                    path: "shared/readme.md".into(),
                    size: 12,
                    created_at: "2026-01-01T00:00:00Z".into(),
                }],
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            app.update(cx, |this, cx| this.switch_plane(NavPlane::Projects, cx));
            window.render_frame(cx);
            assert!(window.try_find("sidebar-project-proj_ui_test").is_some());
            window.click("sidebar-project-proj_ui_test", cx);
            window.render_frame(cx);
            assert!(window.try_find("project-upload-row-up_ui_test").is_some());
            assert!(window.try_find("project-upload-proj_ui_test").is_some());
            assert!(window
                .try_find(format!(
                    "project-agent-row-proj_ui_test-{}",
                    mortenx_runtime::BUILTIN_AGENT_ID
                ))
                .is_some());
            assert!(window.try_find("project-agent-add-proj_ui_test").is_some());
            window.click("new-project", cx);
            window.render_frame(cx);
            assert!(window.try_find("create-project").is_some());
            assert!(window.try_find("project-upload-proj_ui_test").is_none());
            window.click("cancel-project", cx);
            window.render_frame(cx);
            assert!(window.try_find("project-upload-proj_ui_test").is_some());
            app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();

        // Clicking delete must not bubble to the row and queue SelectThread
        // for the deleted thread (which would surface a "not found" error).
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            window.click("del-thread_ui_test", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        let mut saw_delete = false;
        let mut saw_select = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCommand::DeleteThread { .. } => saw_delete = true,
                WorkerCommand::SelectThread { .. } => saw_select = true,
                _ => {}
            }
        }
        assert!(saw_delete, "delete button should emit DeleteThread");
        assert!(
            !saw_select,
            "delete click must not also select the deleted thread"
        );
    }

    #[gpui_kit::test]
    fn plane_dropdown_switches_views(cx: &mut TestAppContext) {
        use futures::channel::mpsc;

        cx.update(gpui_kit::init);
        let dir = tempfile::tempdir().unwrap();
        let cfg = default_desktop_config();
        let (cmd_tx, _cmd_rx) = mpsc::unbounded::<WorkerCommand>();
        let (_evt_tx, evt_rx) = mpsc::unbounded::<crate::bridge::WorkerEvent>();
        let bridge = Bridge {
            commands: cmd_tx,
            events: evt_rx,
        };
        let root = dir.path().to_path_buf();
        let (handle, _app) = open_window(cx, Some(size(px(1280.), px(820.))), move |window, cx| {
            cx.new(|cx| MortenxApp::new(cfg, root, bridge, window, cx))
        });

        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("plane-switcher").is_some());
            assert!(window.try_find("nav-Search").is_some());
            window.hover("plane-switcher", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("plane-menu-content").is_some());
            assert!(window.try_find("plane-option-infrastructure").is_some());
            window.click("plane-option-infrastructure", cx);
            window.render_frame(cx);
            assert!(window.try_find("infra-empty").is_some());
            assert!(window.try_find("nav-Search").is_none());
            window.hover("toggle-sidebar", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("plane-menu-content").is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn start_chat_requires_agent_selection(cx: &mut TestAppContext) {
        use crate::types::AgentItem;
        use futures::channel::mpsc;

        cx.update(gpui_kit::init);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".mortenx")).unwrap();
        std::fs::write(
            dir.path().join(".mortenx/preferences.json"),
            r#"{"language":"zh-CN"}"#,
        )
        .unwrap();
        let cfg = default_desktop_config();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::unbounded::<crate::bridge::WorkerEvent>();
        let bridge = Bridge {
            commands: cmd_tx,
            events: evt_rx,
        };
        let root = dir.path().to_path_buf();
        let (handle, app) = open_window(cx, Some(size(px(1280.), px(820.))), move |window, cx| {
            cx.new(|cx| MortenxApp::new(cfg, root, bridge, window, cx))
        });

        // Sending as a new conversation without an agent is blocked.
        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("new-chat").is_some());
            app.update(cx, |app, cx| {
                app.composer
                    .update(cx, |s, cx| s.set_value("hello", window, cx));
            });
            window.render_frame(cx);
            window.click("send-message", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        let blocked = cx.update(|cx| app.read(cx).error_banner.clone());
        assert_eq!(blocked.as_deref(), Some("请先指定智能体"));
        assert!(cmd_rx.try_recv().is_err());

        // Once agents exist, Start Chat dropdown selects one and unblocks sending.
        evt_tx
            .unbounded_send(WorkerEvent::Agents {
                agents: vec![AgentItem {
                    id: "agent_demo".into(),
                    name: "Demo Agent".into(),
                    description: "demo".into(),
                    kind: "managed".into(),
                    model: "mock".into(),
                    system_prompt: String::new(),
                    max_turns: 50,
                    endpoint: String::new(),
                    remote_agent: String::new(),
                    api_key: String::new(),
                    protocol: String::new(),
                    command: String::new(),
                    args: Vec::new(),
                    skills: Vec::new(),
                    knowledge_bases: Vec::new(),
                    is_builtin: false,
                    created_at: "2026-01-01T00:00:00Z".into(),
                    updated_at: "2026-01-01T00:00:00Z".into(),
                }],
            })
            .unwrap();
        cx.run_until_parked();

        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            window.click("new-chat", cx);
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find("popup-menu").is_some());
            window.click(0usize, cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        let selected = cx.update(|cx| {
            let app = app.read(cx);
            (
                app.active_agent_id.clone(),
                app.active_agent_name.clone(),
                app.error_banner.clone(),
            )
        });
        assert_eq!(selected.0.as_deref(), Some("agent_demo"));
        assert_eq!(selected.1.as_deref(), Some("Demo Agent"));
        assert!(selected.2.is_none());

        cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
            app.update(cx, |app, cx| {
                app.composer
                    .update(cx, |s, cx| s.set_value("hello", window, cx));
            });
            window.render_frame(cx);
            window.click("send-message", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let mut sent = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if matches!(cmd, WorkerCommand::SendMessage { .. }) {
                sent = true;
            }
        }
        assert!(
            sent,
            "send-message should emit SendMessage after agent selection"
        );
    }

    #[gpui_kit::test]
    fn theme_palettes_are_silver_gray_and_light_is_bright(cx: &mut TestAppContext) {
        use gpui_kit::component::Theme as KitTheme;
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            apply_theme(ThemeMode::Light, None, cx);
            let light = KitTheme::global(cx);
            assert!(!light.is_dark());
            assert_eq!(light.colors.background, gpui_kit::rgb(0xE6EAF0).into());
            assert_eq!(light.colors.sidebar, gpui_kit::rgb(0xF7F9FB).into());

            apply_theme(ThemeMode::Dark, None, cx);
            let dark = KitTheme::global(cx);
            assert!(dark.is_dark());
            // Dark app background is slightly darker than floating card surfaces,
            // but still a lighter silver-gray rather than near-black.
            assert_eq!(dark.colors.background, gpui_kit::rgb(0x2A2F37).into());
            assert_eq!(dark.colors.sidebar, gpui_kit::rgb(0x3B424F).into());

            // Switching modes again re-applies our custom palettes instead of
            // falling back to gpui-component's built-in near-black dark theme.
            apply_theme(ThemeMode::Light, None, cx);
            assert_eq!(
                KitTheme::global(cx).colors.background,
                gpui_kit::rgb(0xE6EAF0).into()
            );
            apply_theme(ThemeMode::Dark, None, cx);
            assert_eq!(
                KitTheme::global(cx).colors.background,
                gpui_kit::rgb(0x2A2F37).into()
            );
        });
    }
}
