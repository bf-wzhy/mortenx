use std::path::PathBuf;
use std::sync::Arc;

use futures::channel::mpsc;
use futures::StreamExt;
use mortenx_core::{AppConfig, Message, RunStatus, StreamFrame};
use mortenx_harness::skills::{normalize_skill_name, Skill, SkillStore};
use mortenx_harness::{fs as fsw, KnowledgeBaseStore, MemoryStore, Workspace};
use mortenx_runtime::{
    NewThread, RunCreateRequest, RunManager, RunRequestConfig, ThreadRecord, UserService,
};
use serde_json::{json, Value};

use crate::types::*;

/// Commands sent from the GPUI thread to the background worker.
#[derive(Debug, Clone)]
pub enum WorkerCommand {
    RefreshThreads,
    CreateThread {
        title: Option<String>,
    },
    SelectThread {
        thread_id: String,
    },
    AssignThreadToProject {
        thread_id: String,
        project_id: Option<String>,
    },
    DeleteThread {
        thread_id: String,
    },
    RenameThread {
        thread_id: String,
        title: String,
    },
    ForkThread {
        thread_id: String,
        title: Option<String>,
        max_messages: Option<usize>,
    },
    ExportThread {
        thread_id: String,
        format: String,
        output: String,
    },
    SearchThreads {
        query: String,
        limit: usize,
    },
    RefreshStats,
    RefreshTasks,
    CreateTask {
        name: String,
        schedule: String,
        prompt: String,
        description: String,
        model: Option<String>,
    },
    DeleteTask {
        id: String,
    },
    ToggleTask {
        id: String,
        enabled: bool,
    },
    TriggerTask {
        id: String,
    },
    SendMessage {
        thread_id: Option<String>,
        text: String,
        model: Option<String>,
        agent_id: Option<String>,
    },
    CancelRun {
        run_id: String,
    },
    PauseRun {
        run_id: String,
    },
    ResumeRun {
        run_id: String,
    },
    ResolveApproval {
        approval_id: String,
        approved: bool,
    },
    ApproveAllApprovals {
        run_id: String,
    },
    Register {
        username: String,
        email: String,
        password: String,
        display_name: Option<String>,
    },
    Login {
        identifier: String,
        password: String,
    },
    Logout,
    DiscoverAcpAgents,
    RefreshSkills {
        agent_id: Option<String>,
    },
    CreateSkill {
        agent_id: Option<String>,
        name: String,
        description: String,
        body: String,
        allowed_tools: Vec<String>,
        license: Option<String>,
        compatibility: Option<String>,
    },
    UpdateSkill {
        agent_id: Option<String>,
        original_name: String,
        name: String,
        description: String,
        body: String,
        allowed_tools: Vec<String>,
        license: Option<String>,
        compatibility: Option<String>,
    },
    DeleteSkill {
        agent_id: Option<String>,
        name: String,
    },
    RefreshKnowledgeBases,
    CreateKnowledgeBase {
        name: String,
        description: String,
    },
    DeleteKnowledgeBase {
        id: String,
    },
    RefreshKnowledgeFiles {
        knowledge_base_id: String,
    },
    AddKnowledgeFile {
        knowledge_base_id: String,
        path: String,
        content: String,
    },
    PickKnowledgeFile {
        knowledge_base_id: String,
    },
    DeleteKnowledgeFile {
        knowledge_base_id: String,
        path: String,
    },
    ReadKnowledgeFile {
        knowledge_base_id: String,
        path: String,
    },
    RefreshMemory {
        agent_id: Option<String>,
    },
    SearchMemory {
        agent_id: Option<String>,
        query: String,
    },
    AddMemory {
        agent_id: Option<String>,
        content: String,
        category: Option<String>,
    },
    DeleteMemory {
        agent_id: Option<String>,
        id: String,
    },
    RefreshMcp {
        agent_id: Option<String>,
    },
    RefreshAgents,
    CreateAgent {
        name: String,
        description: String,
        kind: String,
        config: Value,
    },
    UpdateAgent {
        id: String,
        name: String,
        description: String,
        kind: String,
        config: Value,
    },
    DeleteAgent {
        id: String,
    },
    RefreshProjects,
    CreateProject {
        name: String,
        description: String,
    },
    ArchiveProject {
        id: String,
        archive: bool,
    },
    RestoreProject {
        id: String,
    },
    TrashProject {
        id: String,
    },
    AddProjectAgent {
        project_id: String,
        agent_id: String,
    },
    RemoveProjectAgent {
        project_id: String,
        agent_id: String,
    },
    RefreshArtifacts {
        thread_id: String,
    },
    ReadArtifact {
        thread_id: String,
        path: String,
    },
    RefreshProjectUploads {
        project_id: String,
    },
    UploadProjectFile {
        project_id: String,
        name: String,
        content: String,
    },
    PickProjectFile {
        project_id: String,
    },
    DeleteProjectUpload {
        project_id: String,
        upload_id: String,
    },
}

/// Events sent from the background worker to the GPUI view.
#[derive(Debug, Clone)]
pub enum WorkerEvent {
    Ready {
        models: Vec<ModelInfo>,
        default_model: Option<String>,
        root: String,
        db_path: String,
    },
    Threads {
        threads: Vec<ThreadSummary>,
    },
    ThreadCreated {
        thread: ThreadSummary,
    },
    ThreadSelected {
        thread: ThreadSummary,
        messages: Vec<UiMessage>,
        artifacts: Vec<ArtifactInfo>,
    },
    ThreadDeleted {
        thread_id: String,
    },
    ThreadRenamed {
        thread: ThreadSummary,
    },
    ThreadForked {
        source_thread_id: String,
        thread: ThreadSummary,
        message_count: usize,
    },
    ThreadExported {
        thread_id: String,
        format: String,
        path: String,
    },
    SearchResults {
        query: String,
        results: Vec<SearchResultItem>,
    },
    Stats {
        stats: StatsView,
    },
    Tasks {
        tasks: Vec<TaskItem>,
    },
    AuthState {
        user: Option<UserInfo>,
    },
    Approvals {
        thread_id: String,
        approvals: Vec<PendingApprovalItem>,
    },
    ApprovalRequested {
        thread_id: String,
        run_id: String,
        approval: PendingApprovalItem,
    },
    ApprovalResolved {
        thread_id: String,
        run_id: String,
        approval_id: String,
        approved: bool,
    },
    RunPaused {
        thread_id: String,
        run_id: String,
    },
    RunResumed {
        thread_id: String,
        run_id: String,
    },
    Subagents {
        thread_id: String,
        subagents: Vec<SubagentItem>,
    },
    SubagentStarted {
        thread_id: String,
        subagent: SubagentItem,
    },
    SubagentUpdated {
        thread_id: String,
        subagent: SubagentItem,
    },
    AcpCandidates {
        candidates: Vec<AcpCandidateItem>,
    },
    TaskTriggered {
        task_id: String,
        thread_id: String,
        run_id: String,
        status: String,
    },
    Transcript {
        thread_id: String,
        messages: Vec<UiMessage>,
    },
    /// Full model context projection (includes system/hidden messages).
    Context {
        thread_id: String,
        messages: Vec<ContextMessage>,
    },
    /// Incremental assistant text delta for live token streaming.
    TranscriptDelta {
        thread_id: String,
        delta: String,
    },
    RunStarted {
        thread_id: String,
        run_id: String,
        model: String,
    },
    Activity {
        thread_id: String,
        entry: ActivityEntry,
    },
    ActivityTimeline {
        thread_id: String,
        entries: Vec<ActivityEntry>,
    },
    Usage {
        thread_id: String,
        run_id: String,
        usage: UsageInfo,
    },
    Title {
        thread_id: String,
        title: String,
    },
    Todo {
        thread_id: String,
        todos: Vec<TodoView>,
    },
    RunError {
        thread_id: String,
        run_id: String,
        name: String,
        message: String,
    },
    RunFinished {
        thread_id: String,
        run_id: String,
        status: String,
        error: Option<String>,
        stop_reason: Option<String>,
        title: Option<String>,
        usage: Option<UsageInfo>,
    },
    Skills {
        agent_id: Option<String>,
        skills: Vec<SkillInfo>,
    },
    KnowledgeBases {
        knowledge_bases: Vec<KnowledgeBaseItem>,
    },
    KnowledgeFiles {
        knowledge_base_id: String,
        files: Vec<KnowledgeFileItem>,
    },
    KnowledgeFileContent {
        knowledge_base_id: String,
        path: String,
        content: String,
    },
    Memory {
        agent_id: Option<String>,
        items: Vec<MemoryItem>,
        query: Option<String>,
    },
    McpServers {
        agent_id: Option<String>,
        servers: Vec<McpServerItem>,
    },
    Agents {
        agents: Vec<AgentItem>,
    },
    Projects {
        projects: Vec<ProjectItem>,
    },
    ProjectUploads {
        project_id: String,
        uploads: Vec<ProjectUploadItem>,
    },
    Artifacts {
        thread_id: String,
        artifacts: Vec<ArtifactInfo>,
    },
    ArtifactContent {
        thread_id: String,
        path: String,
        content: String,
    },
    Error {
        message: String,
    },
}

/// Worker handle: command sender + event receiver.
pub struct Bridge {
    pub commands: mpsc::UnboundedSender<WorkerCommand>,
    pub events: mpsc::UnboundedReceiver<WorkerEvent>,
}

impl Bridge {
    /// Spawn the background worker thread with its own Tokio runtime.
    pub fn spawn(config: AppConfig, root: PathBuf) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded();
        let (evt_tx, evt_rx) = mpsc::unbounded();
        let thread = std::thread::Builder::new()
            .name("mortenx-desktop-worker".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = evt_tx.unbounded_send(WorkerEvent::Error {
                            message: format!("failed to start worker runtime: {e}"),
                        });
                        return;
                    }
                };
                rt.block_on(worker_main(config, root, cmd_rx, evt_tx));
            });
        if let Err(e) = thread {
            let (evt_tx, evt_rx2) = mpsc::unbounded();
            let _ = evt_tx.unbounded_send(WorkerEvent::Error {
                message: format!("failed to spawn worker thread: {e}"),
            });
            return Self {
                commands: cmd_tx,
                events: evt_rx2,
            };
        }
        Self {
            commands: cmd_tx,
            events: evt_rx,
        }
    }

    pub fn send(&self, command: WorkerCommand) {
        let _ = self.commands.unbounded_send(command);
    }
}

struct Worker {
    manager: Arc<RunManager>,
    config: Arc<AppConfig>,
    root: PathBuf,
    skill_store: Arc<SkillStore>,
    memory_store: Option<Arc<MemoryStore>>,
    knowledge_store: Arc<KnowledgeBaseStore>,
    users: Arc<UserService>,
    events: mpsc::UnboundedSender<WorkerEvent>,
}

impl Worker {
    fn emit(&self, event: WorkerEvent) {
        let _ = self.events.unbounded_send(event);
    }

    fn thread_summary(&self, thread: &ThreadRecord) -> ThreadSummary {
        ThreadSummary::from(thread)
    }

    fn load_threads(&self) {
        match self.manager.store().list_threads(200, 0, None) {
            Ok(threads) => self.emit(WorkerEvent::Threads {
                threads: threads.iter().map(|t| self.thread_summary(t)).collect(),
            }),
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn load_skills(&self, agent_id: Option<String>) {
        let skills: Vec<SkillInfo> = match &agent_id {
            Some(id) => self
                .manager
                .store()
                .list_agent_skills(id)
                .unwrap_or_default()
                .iter()
                .map(SkillInfo::from)
                .collect(),
            None => self
                .skill_store
                .list()
                .iter()
                .map(SkillInfo::from)
                .collect(),
        };
        self.emit(WorkerEvent::Skills { agent_id, skills });
    }

    fn session_path(&self) -> PathBuf {
        self.root.join(".mortenx").join("session.json")
    }

    fn save_session(&self, token: &str, user: &UserInfo) -> Result<(), String> {
        let path = self.session_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let value = json!({
            "token": token,
            "user": {
                "id": user.id,
                "username": user.username,
                "email": user.email,
                "display_name": user.display_name,
                "created_at": user.created_at,
            }
        });
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn read_session_token(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.session_path()).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        value
            .get("token")
            .and_then(|v| v.as_str())
            .map(String::from)
            .filter(|s| !s.trim().is_empty())
    }

    fn clear_session(&self) {
        let _ = std::fs::remove_file(self.session_path());
    }

    async fn restore_session(&self) {
        if let Some(token) = self.read_session_token() {
            match self.users.authenticate(&token).await {
                Ok(Some(user)) => {
                    self.emit(WorkerEvent::AuthState {
                        user: Some(UserInfo::from(&user)),
                    });
                    return;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "failed to restore cached session");
                }
            }
        }
        self.clear_session();
        self.emit(WorkerEvent::AuthState { user: None });
    }

    fn load_subagents(&self, thread_id: &str) {
        let events = self
            .manager
            .store()
            .list_events(thread_id, None, 0, 5000)
            .unwrap_or_default();
        let mut by_id: Vec<SubagentItem> = Vec::new();
        for event in events {
            let data = event.content.get("data").unwrap_or(&Value::Null);
            match event.event_type.as_str() {
                "custom.subagent_started" => {
                    if let Some(item) = SubagentItem::from_started(data) {
                        if let Some(existing) = by_id.iter_mut().find(|s| s.id == item.id) {
                            *existing = item;
                        } else {
                            by_id.push(item);
                        }
                    }
                }
                "custom.subagent_completed" => {
                    if let Some(id) = data.get("subagent_id").and_then(|v| v.as_str()) {
                        if let Some(existing) = by_id.iter_mut().find(|s| s.id == id) {
                            existing.apply_completed(data);
                        } else if let Some(mut item) = SubagentItem::from_started(data) {
                            item.apply_completed(data);
                            by_id.push(item);
                        }
                    }
                }
                _ => {}
            }
        }
        by_id.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        self.emit(WorkerEvent::Subagents {
            thread_id: thread_id.to_string(),
            subagents: by_id,
        });
    }

    fn load_approvals(&self, thread_id: &str) {
        let approvals = self
            .manager
            .list_pending_approvals(None)
            .into_iter()
            .filter(|p| p.thread_id == thread_id)
            .filter_map(|p| serde_json::to_value(p).ok())
            .filter_map(|v| PendingApprovalItem::from_value(&v))
            .collect();
        self.emit(WorkerEvent::Approvals {
            thread_id: thread_id.to_string(),
            approvals,
        });
    }

    fn load_knowledge_bases(&self) {
        let knowledge_bases = self
            .knowledge_store
            .list()
            .iter()
            .map(KnowledgeBaseItem::from)
            .collect();
        self.emit(WorkerEvent::KnowledgeBases { knowledge_bases });
    }

    fn load_knowledge_files(&self, knowledge_base_id: &str) {
        match self.knowledge_store.get(knowledge_base_id) {
            Ok(_) => {
                let files = self
                    .knowledge_store
                    .list_files(knowledge_base_id)
                    .iter()
                    .map(KnowledgeFileItem::from)
                    .collect();
                self.emit(WorkerEvent::KnowledgeFiles {
                    knowledge_base_id: knowledge_base_id.to_string(),
                    files,
                });
            }
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn load_memory(&self, query: Option<String>, agent_id: Option<String>) {
        let items: Vec<MemoryItem> = match &agent_id {
            Some(id) => {
                let mut items: Vec<MemoryItem> = self
                    .manager
                    .store()
                    .list_agent_memories(id)
                    .unwrap_or_default()
                    .iter()
                    .map(MemoryItem::from)
                    .collect();
                if let Some(q) = query.as_ref().map(|q| q.trim().to_lowercase()) {
                    if !q.is_empty() {
                        items.retain(|item| {
                            let hay = format!(
                                "{} {}",
                                item.content.to_lowercase(),
                                item.category.clone().unwrap_or_default().to_lowercase()
                            );
                            hay.contains(&q)
                        });
                    }
                }
                items
            }
            None => match &self.memory_store {
                Some(store) => match &query {
                    Some(q) if !q.trim().is_empty() => {
                        store.search(q, 100).iter().map(MemoryItem::from).collect()
                    }
                    _ => store.list().iter().map(MemoryItem::from).collect(),
                },
                None => Vec::new(),
            },
        };
        self.emit(WorkerEvent::Memory {
            agent_id,
            items,
            query,
        });
    }

    fn load_mcp(&self, agent_id: Option<String>) {
        let servers: Vec<McpServerItem> = match &agent_id {
            Some(id) => self
                .manager
                .store()
                .list_agent_mcp_servers(id)
                .unwrap_or_default()
                .iter()
                .map(McpServerItem::from)
                .collect(),
            None => self
                .config
                .mcp
                .servers
                .iter()
                .map(McpServerItem::from)
                .collect(),
        };
        self.emit(WorkerEvent::McpServers { agent_id, servers });
    }

    fn load_projects(&self) {
        match self.manager.store().list_projects(true, true) {
            Ok(projects) => {
                let items = projects
                    .iter()
                    .map(|project| {
                        let mut item = ProjectItem::from(project);
                        if let Ok(agents) = self.manager.store().list_project_agents(&project.id) {
                            item.agent_ids = agents.iter().map(|a| a.id.clone()).collect();
                        }
                        item
                    })
                    .collect();
                self.emit(WorkerEvent::Projects { projects: items });
            }
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn load_activity(&self, thread_id: &str) {
        match self.manager.store().list_thread_events(thread_id) {
            Ok(events) => {
                let mut pending_deltas: std::collections::HashMap<(String, String), Vec<i64>> =
                    std::collections::HashMap::new();
                let mut delta_parents: std::collections::HashMap<i64, i64> =
                    std::collections::HashMap::new();
                for event in events.iter().rev() {
                    if event.event_type == "message.delta" {
                        pending_deltas
                            .entry((event.run_id.clone(), event_turn_key(event)))
                            .or_default()
                            .push(event.seq);
                    } else if event.event_type == "message.assistant" {
                        let key = (event.run_id.clone(), event_turn_key(event));
                        let mut deltas = pending_deltas.remove(&key).unwrap_or_default();
                        if deltas.is_empty() {
                            let keys: Vec<_> = pending_deltas
                                .keys()
                                .filter(|(run_id, _)| run_id == &event.run_id)
                                .cloned()
                                .collect();
                            for key in keys {
                                if let Some(seqs) = pending_deltas.remove(&key) {
                                    deltas.extend(seqs);
                                }
                            }
                        }
                        deltas.sort_unstable();
                        for seq in deltas {
                            delta_parents.insert(seq, event.seq);
                        }
                    }
                }
                let entries = events
                    .iter()
                    .map(|event| {
                        let mut entry = activity_entry_from_run_event(event);
                        if let Some(parent) = delta_parents.get(&event.seq) {
                            entry.group_id = Some(format!("event-{parent}"));
                        }
                        entry
                    })
                    .collect();
                self.emit(WorkerEvent::ActivityTimeline {
                    thread_id: thread_id.to_string(),
                    entries,
                });
            }
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn load_agents(&self) {
        match self.manager.store().list_agents() {
            Ok(agents) => self.emit(WorkerEvent::Agents {
                agents: agents.iter().map(AgentItem::from).collect(),
            }),
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn list_artifacts(&self, thread_id: &str) -> Vec<ArtifactInfo> {
        let Ok(dir) = self.manager.thread_workspace_dir(thread_id) else {
            return Vec::new();
        };
        if !dir.exists() {
            return Vec::new();
        }
        let Ok(ws) = Workspace::new(&dir) else {
            return Vec::new();
        };
        fsw::list_dir(&ws, ".", true)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| !e.is_dir && !e.path.starts_with('.'))
            .map(|e| ArtifactInfo {
                path: e.path,
                size: e.size,
            })
            .collect()
    }

    fn load_artifacts(&self, thread_id: &str) {
        let artifacts = self.list_artifacts(thread_id);
        self.emit(WorkerEvent::Artifacts {
            thread_id: thread_id.to_string(),
            artifacts,
        });
    }

    fn load_project_uploads(&self, project_id: &str) {
        match self.manager.store().list_project_uploads(project_id) {
            Ok(uploads) => self.emit(WorkerEvent::ProjectUploads {
                project_id: project_id.to_string(),
                uploads: uploads.iter().map(ProjectUploadItem::from).collect(),
            }),
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn delete_project_file(&self, project_id: &str, upload_id: &str) -> mortenx_core::Result<()> {
        let record = self
            .manager
            .store()
            .get_project_upload(project_id, upload_id)?;
        let (_ws, shared_dir) = self.manager.paths().ensure_project_dirs(project_id)?;
        if let (Ok(shared_canon), Ok(file_canon)) = (
            shared_dir.canonicalize(),
            std::path::Path::new(&record.stored_path).canonicalize(),
        ) {
            if file_canon.starts_with(&shared_canon) {
                let _ = std::fs::remove_file(&file_canon);
            }
        }
        self.manager
            .store()
            .delete_project_upload(project_id, upload_id)?;
        Ok(())
    }

    fn store_project_file(
        &self,
        project_id: &str,
        raw_name: &str,
        data: &[u8],
    ) -> mortenx_core::Result<()> {
        let project = self.manager.store().get_project(project_id)?;
        if project.trashed_at.is_some() {
            return Err(mortenx_core::MortenxError::NotFound(format!(
                "project `{project_id}`"
            )));
        }
        let base = raw_name
            .replace('\\', "/")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if base.is_empty() || base == "." || base == ".." {
            return Err(mortenx_core::MortenxError::InvalidInput(format!(
                "invalid file name `{raw_name}`"
            )));
        }
        let safe: String = base
            .chars()
            .map(|c| if c.is_control() { '_' } else { c })
            .take(200)
            .collect();
        let (_ws, shared_dir) = self.manager.paths().ensure_project_dirs(project_id)?;
        let mut final_name = safe.clone();
        if shared_dir.join(&final_name).exists() {
            let path = std::path::Path::new(&safe);
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(&safe);
            let ext = path.extension().and_then(|s| s.to_str());
            for i in 1..10_000 {
                let candidate = match ext {
                    Some(e) => format!("{stem}-{i}.{e}"),
                    None => format!("{stem}-{i}"),
                };
                if !shared_dir.join(&candidate).exists() {
                    final_name = candidate;
                    break;
                }
            }
        }
        let target = shared_dir.join(&final_name);
        std::fs::write(&target, data)?;
        self.manager.store().add_project_upload(
            project_id,
            &final_name,
            &target.to_string_lossy(),
            data.len() as i64,
        )?;
        Ok(())
    }

    fn load_messages(&self, thread_id: &str) -> Vec<UiMessage> {
        match self.manager.store().latest_checkpoint(thread_id) {
            Ok(Some(cp)) => cp
                .state
                .get("messages")
                .cloned()
                .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
                .map(|msgs| ui_messages_from_core(&msgs))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn load_context_messages(&self, thread_id: &str) -> Vec<ContextMessage> {
        match self.manager.store().latest_checkpoint(thread_id) {
            Ok(Some(cp)) => cp
                .state
                .get("messages")
                .cloned()
                .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
                .map(|msgs| context_messages_from_core(&msgs))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn load_stats(&self) {
        match self.manager.store().stats() {
            Ok(value) => self.emit(WorkerEvent::Stats {
                stats: StatsView::from_value(&value),
            }),
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn load_tasks(&self) {
        match self.manager.store().list_scheduled_tasks() {
            Ok(tasks) => self.emit(WorkerEvent::Tasks {
                tasks: tasks.iter().map(TaskItem::from).collect(),
            }),
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn search_threads(&self, query: String, limit: usize) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            self.emit(WorkerEvent::SearchResults {
                query,
                results: Vec::new(),
            });
            return;
        }
        match mortenx_runtime::search_threads(self.manager.store(), trimmed, limit) {
            Ok(values) => {
                let results = values
                    .iter()
                    .filter_map(SearchResultItem::from_value)
                    .collect();
                self.emit(WorkerEvent::SearchResults { query, results });
            }
            Err(e) => self.emit(WorkerEvent::Error {
                message: e.to_string(),
            }),
        }
    }

    fn export_thread(&self, thread_id: String, format: String, output: String) {
        let output = output.trim();
        if output.is_empty() {
            self.emit(WorkerEvent::Error {
                message: "export path must not be empty".into(),
            });
            return;
        }
        let fmt = format.trim().to_ascii_lowercase();
        let exported_at = mortenx_core::now_rfc3339();
        let content = match fmt.as_str() {
            "markdown" | "md" => mortenx_runtime::export_thread_markdown(
                self.manager.store(),
                &thread_id,
                &exported_at,
            ),
            "json" => {
                mortenx_runtime::build_thread_export(self.manager.store(), &thread_id, &exported_at)
                    .and_then(|value| {
                        serde_json::to_string_pretty(&value)
                            .map_err(|e| mortenx_core::MortenxError::Internal(e.to_string()))
                    })
            }
            other => Err(mortenx_core::MortenxError::InvalidInput(format!(
                "unsupported export format `{other}`; expected `json` or `markdown`"
            ))),
        };
        let content = match content {
            Ok(c) => c,
            Err(e) => {
                self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                });
                return;
            }
        };
        let raw = PathBuf::from(output);
        let path = if raw.is_absolute() {
            raw
        } else {
            self.root.join(raw)
        };
        if let Some(parent) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                });
                return;
            }
        }
        if let Err(e) = std::fs::write(&path, content) {
            self.emit(WorkerEvent::Error {
                message: e.to_string(),
            });
            return;
        }
        self.emit(WorkerEvent::ThreadExported {
            thread_id,
            format: fmt,
            path: path.display().to_string(),
        });
    }

    async fn handle_command(self: &Arc<Self>, command: WorkerCommand) {
        match command {
            WorkerCommand::RefreshThreads => self.load_threads(),
            WorkerCommand::CreateThread { title } => match self.manager.create_thread(NewThread {
                title,
                ..Default::default()
            }) {
                Ok(thread) => {
                    let summary = self.thread_summary(&thread);
                    self.emit(WorkerEvent::ThreadCreated { thread: summary });
                    self.load_threads();
                }
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::AssignThreadToProject {
                thread_id,
                project_id,
            } => {
                let project_arg = Some(project_id.as_deref());
                match self
                    .manager
                    .store()
                    .update_thread(&thread_id, None, None, project_arg)
                {
                    Ok(_) => self.load_threads(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::RefreshProjectUploads { project_id } => {
                self.load_project_uploads(&project_id)
            }
            WorkerCommand::UploadProjectFile {
                project_id,
                name,
                content,
            } => {
                if let Err(e) = self.store_project_file(&project_id, &name, content.as_bytes()) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                } else {
                    self.load_project_uploads(&project_id);
                }
            }
            WorkerCommand::PickProjectFile { project_id } => {
                let Some(path) = pick_local_file() else {
                    return;
                };
                let bytes = match std::fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.emit(WorkerEvent::Error {
                            message: e.to_string(),
                        });
                        return;
                    }
                };
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                if let Err(e) = self.store_project_file(&project_id, name, &bytes) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                } else {
                    self.load_project_uploads(&project_id);
                }
            }
            WorkerCommand::DeleteProjectUpload {
                project_id,
                upload_id,
            } => match self.delete_project_file(&project_id, &upload_id) {
                Ok(()) => self.load_project_uploads(&project_id),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::SelectThread { thread_id } => {
                match self.manager.store().get_thread(&thread_id) {
                    Ok(thread) => {
                        let messages = self.load_messages(&thread_id);
                        let artifacts = self.list_artifacts(&thread_id);
                        self.emit(WorkerEvent::ThreadSelected {
                            thread: self.thread_summary(&thread),
                            messages,
                            artifacts,
                        });
                        let context = self.load_context_messages(&thread_id);
                        self.emit(WorkerEvent::Context {
                            thread_id: thread_id.clone(),
                            messages: context,
                        });
                        self.load_subagents(&thread_id);
                        self.load_approvals(&thread_id);
                        self.load_activity(&thread_id);
                    }
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::DeleteThread { thread_id } => {
                match self.manager.store().delete_thread(&thread_id) {
                    Ok(()) => {
                        let _ = self.manager.paths().delete_thread_dir(&thread_id);
                        self.emit(WorkerEvent::ThreadDeleted { thread_id });
                        self.load_threads();
                    }
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::RenameThread { thread_id, title } => {
                let title = title.trim();
                if title.is_empty() {
                    self.emit(WorkerEvent::Error {
                        message: "thread title must not be empty".into(),
                    });
                    return;
                }
                match self
                    .manager
                    .store()
                    .update_thread(&thread_id, Some(title), None, None)
                {
                    Ok(thread) => self.emit(WorkerEvent::ThreadRenamed {
                        thread: self.thread_summary(&thread),
                    }),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::ForkThread {
                thread_id,
                title,
                max_messages,
            } => match mortenx_runtime::fork_thread(
                self.manager.store(),
                &thread_id,
                title.as_deref(),
                max_messages,
            ) {
                Ok((thread, message_count)) => {
                    let summary = self.thread_summary(&thread);
                    self.emit(WorkerEvent::ThreadForked {
                        source_thread_id: thread_id,
                        thread: summary,
                        message_count,
                    });
                    self.load_threads();
                }
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::ExportThread {
                thread_id,
                format,
                output,
            } => self.export_thread(thread_id, format, output),
            WorkerCommand::SearchThreads { query, limit } => {
                self.search_threads(query, limit.max(1));
            }
            WorkerCommand::RefreshStats => self.load_stats(),
            WorkerCommand::RefreshTasks => self.load_tasks(),
            WorkerCommand::CreateTask {
                name,
                schedule,
                prompt,
                description,
                model,
            } => {
                let input = mortenx_runtime::NewScheduledTask {
                    name,
                    description,
                    schedule,
                    enabled: true,
                    prompt,
                    model_name: model,
                    ..Default::default()
                };
                match self.manager.store().create_scheduled_task(input) {
                    Ok(_) => self.load_tasks(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::DeleteTask { id } => {
                match self.manager.store().delete_scheduled_task(&id) {
                    Ok(()) => self.load_tasks(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::ToggleTask { id, enabled } => {
                match self.manager.store().update_scheduled_task(
                    &id,
                    None,
                    None,
                    None,
                    Some(enabled),
                    None,
                ) {
                    Ok(_) => self.load_tasks(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::TriggerTask { id } => match self.manager.trigger_scheduled_task(&id) {
                Ok((thread_id, run)) => {
                    self.emit(WorkerEvent::TaskTriggered {
                        task_id: id,
                        thread_id,
                        run_id: run.id,
                        status: run.status.as_str().to_string(),
                    });
                    self.load_tasks();
                    self.load_threads();
                }
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::SendMessage {
                thread_id,
                text,
                model,
                agent_id,
            } => {
                self.clone()
                    .handle_send_message(thread_id, text, model, agent_id);
            }
            WorkerCommand::PauseRun { run_id } => {
                if let Err(e) = self.manager.pause_run(&run_id) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
            WorkerCommand::ResumeRun { run_id } => {
                if let Err(e) = self.manager.resume_run(&run_id) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
            WorkerCommand::ResolveApproval {
                approval_id,
                approved,
            } => {
                if let Err(e) = self.manager.resolve_approval(&approval_id, approved) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
            WorkerCommand::ApproveAllApprovals { run_id } => {
                if let Err(e) = self.manager.approve_all_approvals(&run_id) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
            WorkerCommand::Register {
                username,
                email,
                password,
                display_name,
            } => match self
                .users
                .register(&username, &email, &password, display_name.as_deref())
                .await
            {
                Ok(auth) => {
                    let user = UserInfo::from(&auth.user);
                    if let Err(e) = self.save_session(&auth.token, &user) {
                        tracing::warn!(error = %e, "failed to cache login session");
                    }
                    self.emit(WorkerEvent::AuthState { user: Some(user) });
                }
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::Login {
                identifier,
                password,
            } => match self.users.login(&identifier, &password).await {
                Ok(auth) => {
                    let user = UserInfo::from(&auth.user);
                    if let Err(e) = self.save_session(&auth.token, &user) {
                        tracing::warn!(error = %e, "failed to cache login session");
                    }
                    self.emit(WorkerEvent::AuthState { user: Some(user) });
                }
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::Logout => {
                if let Some(token) = self.read_session_token() {
                    if let Err(e) = self.users.logout(&token).await {
                        tracing::warn!(error = %e, "failed to revoke session");
                    }
                }
                self.clear_session();
                self.emit(WorkerEvent::AuthState { user: None });
            }
            WorkerCommand::DiscoverAcpAgents => {
                let discovered = mortenx_harness::acp::discover_and_probe_acp(
                    &self.config.acp,
                    std::time::Duration::from_secs(2),
                )
                .await;
                self.emit(WorkerEvent::AcpCandidates {
                    candidates: discovered.iter().map(AcpCandidateItem::from).collect(),
                });
            }
            WorkerCommand::CancelRun { run_id } => {
                if let Err(e) = self.manager.cancel_run(&run_id) {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
            WorkerCommand::RefreshSkills { agent_id } => self.load_skills(agent_id),
            WorkerCommand::CreateSkill {
                agent_id,
                name,
                description,
                body,
                allowed_tools,
                license,
                compatibility,
            } => {
                let name = match normalize_skill_name(&name) {
                    Ok(n) => n,
                    Err(e) => {
                        self.emit(WorkerEvent::Error {
                            message: e.to_string(),
                        });
                        return;
                    }
                };
                let result = if let Some(id) = &agent_id {
                    self.manager
                        .store()
                        .create_agent_skill(id, &name, &description, &body, &allowed_tools)
                        .map(|_| ())
                } else {
                    let skill = Skill {
                        name,
                        description,
                        body,
                        allowed_tools,
                        license: license.filter(|s| !s.trim().is_empty()),
                        compatibility: compatibility.filter(|s| !s.trim().is_empty()),
                        metadata: json!({}),
                        path: None,
                    };
                    self.skill_store.create(&skill).map(|_| ())
                };
                match result {
                    Ok(()) => self.load_skills(agent_id),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::UpdateSkill {
                agent_id,
                original_name,
                name,
                description,
                body,
                allowed_tools,
                license,
                compatibility,
            } => {
                if let Some(id) = &agent_id {
                    let result = self
                        .manager
                        .store()
                        .delete_agent_skill(id, &original_name)
                        .and_then(|_| {
                            self.manager
                                .store()
                                .create_agent_skill(id, &name, &description, &body, &allowed_tools)
                                .map(|_| ())
                        });
                    match result {
                        Ok(()) => self.load_skills(agent_id),
                        Err(e) => self.emit(WorkerEvent::Error {
                            message: e.to_string(),
                        }),
                    }
                } else {
                    let existing = self
                        .skill_store
                        .get(&original_name)
                        .map(|s| s.metadata)
                        .unwrap_or_else(|| json!({}));
                    let skill = match normalize_skill_name(&name) {
                        Ok(n) => Skill {
                            name: n,
                            description,
                            body,
                            allowed_tools,
                            license: license.filter(|s| !s.trim().is_empty()),
                            compatibility: compatibility.filter(|s| !s.trim().is_empty()),
                            metadata: existing,
                            path: None,
                        },
                        Err(e) => {
                            self.emit(WorkerEvent::Error {
                                message: e.to_string(),
                            });
                            return;
                        }
                    };
                    match self.skill_store.update(&original_name, &skill) {
                        Ok(_) => self.load_skills(None),
                        Err(e) => self.emit(WorkerEvent::Error {
                            message: e.to_string(),
                        }),
                    }
                }
            }
            WorkerCommand::DeleteSkill { agent_id, name } => {
                let result = match &agent_id {
                    Some(id) => self.manager.store().delete_agent_skill(id, &name),
                    None => self.skill_store.delete(&name),
                };
                match result {
                    Ok(()) => self.load_skills(agent_id),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::RefreshKnowledgeBases => self.load_knowledge_bases(),
            WorkerCommand::CreateKnowledgeBase { name, description } => {
                match self.knowledge_store.create(&name, &description) {
                    Ok(_) => self.load_knowledge_bases(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::DeleteKnowledgeBase { id } => match self.knowledge_store.delete(&id) {
                Ok(()) => self.load_knowledge_bases(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::RefreshKnowledgeFiles { knowledge_base_id } => {
                self.load_knowledge_files(&knowledge_base_id)
            }
            WorkerCommand::AddKnowledgeFile {
                knowledge_base_id,
                path,
                content,
            } => match self
                .knowledge_store
                .add_file(&knowledge_base_id, &path, &content)
            {
                Ok(_) => self.load_knowledge_files(&knowledge_base_id),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::PickKnowledgeFile { knowledge_base_id } => {
                let Some(path) = pick_local_file() else {
                    return;
                };
                let bytes = match std::fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.emit(WorkerEvent::Error {
                            message: e.to_string(),
                        });
                        return;
                    }
                };
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                match self
                    .knowledge_store
                    .add_file_bytes(&knowledge_base_id, name, &bytes)
                {
                    Ok(_) => self.load_knowledge_files(&knowledge_base_id),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::DeleteKnowledgeFile {
                knowledge_base_id,
                path,
            } => match self.knowledge_store.delete_file(&knowledge_base_id, &path) {
                Ok(()) => self.load_knowledge_files(&knowledge_base_id),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::ReadKnowledgeFile {
                knowledge_base_id,
                path,
            } => match self.knowledge_store.read_file(&knowledge_base_id, &path) {
                Ok(content) => self.emit(WorkerEvent::KnowledgeFileContent {
                    knowledge_base_id,
                    path,
                    content,
                }),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::RefreshMemory { agent_id } => self.load_memory(None, agent_id),
            WorkerCommand::SearchMemory { agent_id, query } => {
                self.load_memory(Some(query), agent_id)
            }
            WorkerCommand::AddMemory {
                agent_id,
                content,
                category,
            } => {
                let result = match &agent_id {
                    Some(id) => self
                        .manager
                        .store()
                        .add_agent_memory(id, &content, category)
                        .map(|_| ()),
                    None => {
                        let Some(store) = &self.memory_store else {
                            self.emit(WorkerEvent::Error {
                                message: "memory is disabled".into(),
                            });
                            return;
                        };
                        store.add(&content, category).map(|_| ())
                    }
                };
                match result {
                    Ok(()) => self.load_memory(None, agent_id),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::DeleteMemory { agent_id, id } => {
                let result = match &agent_id {
                    Some(aid) => self.manager.store().delete_agent_memory(aid, &id),
                    None => {
                        let Some(store) = &self.memory_store else {
                            self.emit(WorkerEvent::Error {
                                message: "memory is disabled".into(),
                            });
                            return;
                        };
                        store.delete(&id)
                    }
                };
                match result {
                    Ok(()) => self.load_memory(None, agent_id),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::RefreshMcp { agent_id } => self.load_mcp(agent_id),
            WorkerCommand::RefreshAgents => self.load_agents(),
            WorkerCommand::CreateAgent {
                name,
                description,
                kind,
                config,
            } => match self
                .manager
                .store()
                .create_agent(&name, &description, &kind, config)
            {
                Ok(agent) => {
                    for server in &self.config.mcp.servers {
                        let _ = self.manager.store().save_agent_mcp_server(
                            &agent.id,
                            &server.name,
                            &server.command,
                            &server.args,
                            &server.env,
                            server.enabled,
                        );
                    }
                    self.load_agents();
                }
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::UpdateAgent {
                id,
                name,
                description,
                kind,
                config,
            } => match self.manager.store().update_agent(
                &id,
                Some(&name),
                Some(&description),
                Some(&kind),
                Some(config),
            ) {
                Ok(_) => self.load_agents(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::DeleteAgent { id } => match self.manager.store().delete_agent(&id) {
                Ok(()) => self.load_agents(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::RefreshProjects => self.load_projects(),
            WorkerCommand::AddProjectAgent {
                project_id,
                agent_id,
            } => match self
                .manager
                .store()
                .add_project_agent(&project_id, &agent_id)
            {
                Ok(()) => self.load_projects(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::RemoveProjectAgent {
                project_id,
                agent_id,
            } => match self
                .manager
                .store()
                .remove_project_agent(&project_id, &agent_id)
            {
                Ok(()) => self.load_projects(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::CreateProject { name, description } => {
                match self.manager.store().create_project(&name, &description, "") {
                    Ok(_) => self.load_projects(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::ArchiveProject { id, archive } => {
                let status = if archive { "archived" } else { "active" };
                match self.manager.store().set_project_status(&id, status) {
                    Ok(_) => self.load_projects(),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
            WorkerCommand::RestoreProject { id } => match self.manager.store().restore_project(&id)
            {
                Ok(_) => self.load_projects(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::TrashProject { id } => match self.manager.store().trash_project(&id) {
                Ok(_) => self.load_projects(),
                Err(e) => self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                }),
            },
            WorkerCommand::RefreshArtifacts { thread_id } => self.load_artifacts(&thread_id),
            WorkerCommand::ReadArtifact { thread_id, path } => {
                match self.read_artifact(&thread_id, &path) {
                    Ok(content) => self.emit(WorkerEvent::ArtifactContent {
                        thread_id,
                        path,
                        content,
                    }),
                    Err(e) => self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    }),
                }
            }
        }
    }

    fn read_artifact(&self, thread_id: &str, path: &str) -> mortenx_core::Result<String> {
        let thread = self.manager.store().get_thread(thread_id)?;
        let _ = thread;
        let dir = self.manager.thread_workspace_dir(thread_id)?;
        if !dir.exists() {
            return Err(mortenx_core::MortenxError::NotFound(format!(
                "artifact `{path}`"
            )));
        }
        let ws = Workspace::new(&dir)?.with_allow_symlinks(self.config.sandbox.allow_symlinks);
        let resolved = ws.resolve_existing(path)?;
        if resolved.is_dir() {
            return Err(mortenx_core::MortenxError::InvalidInput(
                "artifact is a directory".into(),
            ));
        }
        let bytes = std::fs::read(&resolved)?;
        const MAX_PREVIEW: usize = 256 * 1024;
        if bytes.len() > MAX_PREVIEW {
            let head = String::from_utf8_lossy(&bytes[..MAX_PREVIEW]).to_string();
            return Ok(format!(
                "{head}\n\n… preview truncated ({} bytes total)",
                bytes.len()
            ));
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(text),
            Err(_) => Ok("(binary file — preview unavailable)".into()),
        }
    }

    fn handle_send_message(
        self: Arc<Self>,
        thread_id: Option<String>,
        text: String,
        model: Option<String>,
        agent_id: Option<String>,
    ) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let was_new_thread = thread_id.is_none();
        let thread = match thread_id {
            Some(id) => self.manager.store().get_thread(&id),
            None => self.manager.create_thread(NewThread {
                metadata: json!({
                    "agent_id": agent_id
                        .clone()
                        .unwrap_or_else(|| mortenx_runtime::BUILTIN_AGENT_ID.to_string())
                }),
                ..Default::default()
            }),
        };
        let thread = match thread {
            Ok(t) => t,
            Err(e) => {
                self.emit(WorkerEvent::Error {
                    message: e.to_string(),
                });
                return;
            }
        };
        if was_new_thread {
            // Notify sidebar immediately when a new thread is created.
            self.emit(WorkerEvent::ThreadCreated {
                thread: self.thread_summary(&thread),
            });
        }
        let thread_id = thread.id.clone();
        self.emit(WorkerEvent::ThreadSelected {
            thread: self.thread_summary(&thread),
            messages: self.load_messages(&thread_id),
            artifacts: self.list_artifacts(&thread_id),
        });
        let mut context = self.load_context_messages(&thread_id);
        context.push(ContextMessage::from_core(&Message::user(text.clone())));
        self.emit(WorkerEvent::Context {
            thread_id: thread_id.clone(),
            messages: context,
        });

        let mut messages = self.load_messages(&thread_id);
        messages.push(UiMessage::user(text.clone()));
        self.emit(WorkerEvent::Transcript {
            thread_id: thread_id.clone(),
            messages,
        });
        self.load_activity(&thread_id);

        let mut configurable = std::collections::HashMap::new();
        if let Some(m) = model {
            configurable.insert("model_name".to_string(), json!(m));
        }
        if let Some(agent_id) = agent_id {
            configurable.insert("agent_id".to_string(), json!(agent_id));
        }
        let req = RunCreateRequest {
            input: json!({"messages": [{"role": "user", "content": text}]}),
            config: Some(RunRequestConfig {
                configurable,
                ..Default::default()
            }),
            ..Default::default()
        };
        let run = match self.manager.create_run(&thread_id, req, None) {
            Ok(r) => r,
            Err(e) => {
                self.emit(WorkerEvent::RunFinished {
                    thread_id,
                    run_id: String::new(),
                    status: "error".into(),
                    error: Some(e.to_string()),
                    stop_reason: None,
                    title: None,
                    usage: None,
                });
                return;
            }
        };
        let model_name = run.model_name.clone().unwrap_or_default();
        self.emit(WorkerEvent::RunStarted {
            thread_id: thread_id.clone(),
            run_id: run.id.clone(),
            model: model_name,
        });
        let worker = self.clone();
        let run_id = run.id.clone();
        tokio::spawn(async move {
            worker.stream_run_task(thread_id, run_id).await;
        });
    }

    async fn stream_run_task(self: Arc<Self>, thread_id: String, run_id: String) {
        let stream = self
            .manager
            .stream_run(thread_id.clone(), run_id.clone(), 0);
        let mut stream = Box::pin(stream);
        let mut last_usage: Option<UsageInfo> = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(frame) => {
                    if handle_stream_frame(&self, &thread_id, &run_id, frame, &mut last_usage) {
                        break;
                    }
                }
                Err(e) => {
                    self.emit(WorkerEvent::Error {
                        message: e.to_string(),
                    });
                    break;
                }
            }
        }
        let context = self.load_context_messages(&thread_id);
        self.emit(WorkerEvent::Context {
            thread_id: thread_id.clone(),
            messages: context,
        });
        self.load_activity(&thread_id);
        self.load_threads();
        let _ = last_usage;
        self.load_artifacts(&thread_id);
    }
}

fn value_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn value_pretty(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

fn event_turn_key(event: &mortenx_core::RunEvent) -> String {
    event
        .content
        .get("metadata")
        .and_then(|metadata| metadata.get("turn"))
        .map(|turn| turn.to_string())
        .unwrap_or_else(|| "0".to_string())
}

fn activity_entry_from_run_event(event: &mortenx_core::RunEvent) -> ActivityEntry {
    let content = &event.content;
    let mut kind = "event";
    let mut title = event.event_type.clone();
    let mut detail = String::new();
    let mut is_error = matches!(event.category, mortenx_core::event::EventCategory::Error);
    match event.event_type.as_str() {
        "run.start" => {
            kind = "run";
            title = String::new();
            detail = content.get("model").map(value_string).unwrap_or_default();
        }
        "run.end" => {
            kind = "finished";
            let status = content
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("success");
            title = status.to_string();
            if status == "error" {
                is_error = true;
            }
            let error = content
                .get("error")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty());
            let stop = content
                .get("stop_reason")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty());
            detail = error.or(stop).unwrap_or("").to_string();
        }
        "run.error" => {
            kind = "error";
            title = content
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("RunError")
                .to_string();
            detail = content
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            is_error = true;
        }
        "tool.start" => {
            kind = "tool_start";
            title = content
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            detail = content
                .get("arguments")
                .map(value_pretty)
                .unwrap_or_default();
        }
        "tool.result" => {
            kind = "tool";
            title = content
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("tool")
                .to_string();
            detail = content.get("content").map(value_string).unwrap_or_default();
            is_error = content
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        }
        "graph.update" => {
            let node = content.get("node").and_then(|v| v.as_str()).unwrap_or("");
            if node == "tools" {
                kind = "tools";
                title = String::new();
                detail = content.get("update").map(value_pretty).unwrap_or_default();
            } else {
                title = format!("graph.update · {}", node);
                detail = content.get("update").map(value_pretty).unwrap_or_default();
            }
        }
        "message.assistant" => {
            kind = "message";
            detail = content
                .get("message")
                .and_then(|m| m.get("content"))
                .map(value_string)
                .unwrap_or_default();
        }
        "message.delta" => {
            kind = "delta";
            detail = content.get("delta").map(value_string).unwrap_or_default();
        }
        "state.values" => {
            kind = "state";
            detail = content.get("values").map(value_pretty).unwrap_or_default();
        }
        _ => {
            if let Some(name) = content.get("name").and_then(|v| v.as_str()) {
                let data = content.get("data").cloned().unwrap_or(Value::Null);
                match name {
                    "tool_start" => {
                        kind = "tool_start";
                        title = data
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        detail = data.get("arguments").map(value_pretty).unwrap_or_default();
                    }
                    "tool_result" => {
                        kind = "tool";
                        title = data
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        detail = data.get("content").map(value_string).unwrap_or_default();
                        is_error = data
                            .get("is_error")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                    }
                    "tool_error" => {
                        kind = "tool_error";
                        title = data
                            .get("name")
                            .or_else(|| data.get("tool"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        detail = data.get("error").map(value_string).unwrap_or_default();
                        is_error = true;
                    }
                    "approval_request" => {
                        kind = "approval";
                        title = data
                            .get("tool")
                            .or_else(|| data.get("name"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                    }
                    "mcp_tools" => {
                        kind = "mcp";
                        title = String::new();
                        detail = data.get("tools").map(value_pretty).unwrap_or_default();
                    }
                    "context_compacted" => {
                        kind = "context";
                        title = String::new();
                        detail = data
                            .get("summarized_messages")
                            .map(value_string)
                            .unwrap_or_default();
                    }
                    _ => {
                        title = name.to_string();
                        detail = value_pretty(&data);
                    }
                }
            } else {
                detail = value_pretty(content);
            }
        }
    }
    let mut raw_value = json!({
        "thread_id": event.thread_id,
        "run_id": event.run_id,
        "seq": event.seq,
        "event_type": event.event_type,
        "category": event.category,
        "created_at": event.created_at,
        "content": event.content,
        "metadata": event.metadata,
    });
    if let Some(raw) = &event.raw_json {
        if let Ok(parsed) = serde_json::from_str::<Value>(raw) {
            raw_value["raw"] = parsed;
        } else {
            raw_value["raw"] = Value::String(raw.clone());
        }
    }
    ActivityEntry {
        id: format!("event-{}", event.seq),
        kind: kind.to_string(),
        title,
        detail,
        is_error,
        created_at: event.created_at.clone(),
        raw: serde_json::to_string_pretty(&raw_value).unwrap_or_default(),
        seq: Some(event.seq),
        group_id: None,
    }
}

/// Process one SSE frame; returns true when the run ended.
fn handle_stream_frame(
    worker: &Worker,
    thread_id: &str,
    run_id: &str,
    frame: StreamFrame,
    last_usage: &mut Option<UsageInfo>,
) -> bool {
    match frame.event.as_str() {
        "messages-tuple" => {
            let metadata = frame.data.get(1).cloned().unwrap_or(Value::Null);
            let is_delta = metadata
                .get("delta")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if is_delta {
                let delta = frame
                    .data
                    .get(0)
                    .and_then(|m| m.get("content"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !delta.is_empty() {
                    worker.emit(WorkerEvent::TranscriptDelta {
                        thread_id: thread_id.to_string(),
                        delta: delta.to_string(),
                    });
                }
            }
            false
        }
        "values" => {
            let raw = frame
                .data
                .get("messages")
                .cloned()
                .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
                .unwrap_or_default();
            let messages = ui_messages_from_core(&raw);
            let context = context_messages_from_core(&raw);
            worker.emit(WorkerEvent::Transcript {
                thread_id: thread_id.to_string(),
                messages,
            });
            worker.emit(WorkerEvent::Context {
                thread_id: thread_id.to_string(),
                messages: context,
            });
            false
        }
        "updates" => {
            if let Some(node) = frame.data.get("node").and_then(|v| v.as_str()) {
                if node == "tools" {
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry: ActivityEntry::new("tools", "", ""),
                    });
                }
            }
            false
        }
        "custom" => {
            let name = frame
                .data
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let data = frame.data.get("data").cloned().unwrap_or(Value::Null);
            match name {
                "title" => {
                    if let Some(title) = data.get("title").and_then(|v| v.as_str()) {
                        worker.emit(WorkerEvent::Title {
                            thread_id: thread_id.to_string(),
                            title: title.to_string(),
                        });
                    }
                }
                "token_usage" => {
                    if let Some(usage) = data
                        .get("total_usage")
                        .and_then(UsageInfo::from_value)
                        .or_else(|| data.get("usage").and_then(UsageInfo::from_value))
                    {
                        *last_usage = Some(usage);
                        worker.emit(WorkerEvent::Usage {
                            thread_id: thread_id.to_string(),
                            run_id: run_id.to_string(),
                            usage,
                        });
                    }
                }
                "todo" => {
                    let todos: Vec<TodoView> = data
                        .get("todos")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .map(|t| TodoView {
                                    id: t
                                        .get("id")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    content: t
                                        .get("content")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    status: t
                                        .get("status")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("pending")
                                        .to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    worker.emit(WorkerEvent::Todo {
                        thread_id: thread_id.to_string(),
                        todos,
                    });
                }
                "context_compacted" => {
                    let summarized = data
                        .get("summarized_messages")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry: ActivityEntry::new("context", "", summarized.to_string()),
                    });
                }
                "tool_start" => {
                    let tool = data.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                    let args = data
                        .get("arguments")
                        .map(|v| v.to_string())
                        .unwrap_or_default();
                    let mut entry = ActivityEntry::new("tool_start", tool, args);
                    if let Some(id) = data.get("tool_call_id").and_then(|v| v.as_str()) {
                        entry.id = id.to_string();
                    }
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry,
                    });
                }
                "tool_result" => {
                    let tool = data.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                    let content = data.get("content").and_then(|v| v.as_str()).unwrap_or("");
                    let is_error = data
                        .get("is_error")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let mut entry = ActivityEntry::new("tool", tool, content.to_string());
                    if let Some(id) = data.get("tool_call_id").and_then(|v| v.as_str()) {
                        entry.id = id.to_string();
                    }
                    if is_error {
                        entry = entry.error();
                    }
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry,
                    });
                }
                "tool_error" => {
                    let tool = data.get("tool").and_then(|v| v.as_str()).unwrap_or("tool");
                    let err = data.get("error").and_then(|v| v.as_str()).unwrap_or("");
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry: ActivityEntry::new("tool_error", tool, err.to_string()).error(),
                    });
                }
                "approval_request" => {
                    let tool = data.get("tool").and_then(|v| v.as_str()).unwrap_or("tool");
                    if let Some(approval) = PendingApprovalItem::from_value(&data) {
                        worker.emit(WorkerEvent::ApprovalRequested {
                            thread_id: thread_id.to_string(),
                            run_id: run_id.to_string(),
                            approval,
                        });
                    }
                    let mut entry = ActivityEntry::new("approval", tool, "");
                    if let Some(id) = data.get("approval_id").and_then(|v| v.as_str()) {
                        entry.id = id.to_string();
                    }
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry,
                    });
                }
                "approval_resolved" => {
                    let approval_id = data
                        .get("approval_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let approved = data
                        .get("approved")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    worker.emit(WorkerEvent::ApprovalResolved {
                        thread_id: thread_id.to_string(),
                        run_id: run_id.to_string(),
                        approval_id: approval_id.clone(),
                        approved,
                    });
                    let tool = data
                        .get("tool")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    let mut entry = ActivityEntry::new(
                        if approved { "approval" } else { "tool_error" },
                        tool,
                        if approved { "approved" } else { "denied" }.to_string(),
                    );
                    entry.id = approval_id;
                    if !approved {
                        entry = entry.error();
                    }
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry,
                    });
                }
                "run_paused" => {
                    let rid = data
                        .get("run_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or(run_id)
                        .to_string();
                    worker.emit(WorkerEvent::RunPaused {
                        thread_id: thread_id.to_string(),
                        run_id: rid,
                    });
                }
                "run_resumed" => {
                    let rid = data
                        .get("run_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or(run_id)
                        .to_string();
                    worker.emit(WorkerEvent::RunResumed {
                        thread_id: thread_id.to_string(),
                        run_id: rid,
                    });
                }
                "subagent_started" => {
                    if let Some(subagent) = SubagentItem::from_started(&data) {
                        worker.emit(WorkerEvent::SubagentStarted {
                            thread_id: thread_id.to_string(),
                            subagent,
                        });
                    }
                }
                "subagent_completed" => {
                    if let Some(id) = data.get("subagent_id").and_then(|v| v.as_str()) {
                        let mut item = SubagentItem::from_started(&data).unwrap_or(SubagentItem {
                            id: id.to_string(),
                            parent_thread_id: thread_id.to_string(),
                            parent_run_id: run_id.to_string(),
                            description: String::new(),
                            task: String::new(),
                            status: "running".into(),
                            report: None,
                            error: None,
                            started_at: String::new(),
                            finished_at: None,
                            reclaimed: false,
                        });
                        item.apply_completed(&data);
                        worker.emit(WorkerEvent::SubagentUpdated {
                            thread_id: thread_id.to_string(),
                            subagent: item,
                        });
                    }
                }
                "acp_start" => {
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry: ActivityEntry::new("acp", "ACP", data.to_string()),
                    });
                }
                "mcp_tools" => {
                    worker.emit(WorkerEvent::Activity {
                        thread_id: thread_id.to_string(),
                        entry: ActivityEntry::new("mcp", "", data.to_string()),
                    });
                }
                _ => {}
            }
            false
        }
        "error" => {
            let name = frame
                .data
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("RunError");
            let message = frame
                .data
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Run failed.");
            worker.emit(WorkerEvent::RunError {
                thread_id: thread_id.to_string(),
                run_id: run_id.to_string(),
                name: name.to_string(),
                message: message.to_string(),
            });
            false
        }
        "end" => {
            let status = frame
                .data
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("success")
                .to_string();
            let error = frame
                .data
                .get("error")
                .and_then(|v| v.as_str())
                .map(String::from);
            let stop_reason = frame
                .data
                .get("stop_reason")
                .and_then(|v| v.as_str())
                .map(String::from);
            let title = frame
                .data
                .get("title")
                .and_then(|v| v.as_str())
                .map(String::from);
            let usage = frame
                .data
                .get("usage")
                .and_then(UsageInfo::from_value)
                .or(*last_usage);
            worker.emit(WorkerEvent::RunFinished {
                thread_id: thread_id.to_string(),
                run_id: run_id.to_string(),
                status,
                error,
                stop_reason,
                title,
                usage,
            });
            true
        }
        _ => false,
    }
}

fn pick_local_file() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("osascript")
            .args(["-e", "POSIX path of (choose file)"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let value = String::from_utf8(output.stdout).ok()?;
        let path = PathBuf::from(value.trim());
        if path.is_file() {
            Some(path)
        } else {
            None
        }
    }
    #[cfg(target_os = "windows")]
    {
        let script = r#"Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.OpenFileDialog; if ($f.ShowDialog() -eq 'OK') { Write-Output $f.FileName }"#;
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let value = String::from_utf8(output.stdout).ok()?;
        let path = PathBuf::from(value.trim());
        if path.is_file() {
            Some(path)
        } else {
            None
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for (command, args) in [
            ("zenity", vec!["--file-selection"]),
            ("kdialog", vec!["--getopenfilename"]),
        ] {
            let Ok(output) = std::process::Command::new(command).args(args).output() else {
                continue;
            };
            if output.status.success() {
                let value = String::from_utf8(output.stdout).ok()?;
                let path = PathBuf::from(value.trim());
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        None
    }
}

fn sync_agent_mcp_defaults(manager: &RunManager, config: &AppConfig) {
    let store = manager.store();
    // The built-in default agent mirrors the global config MCP servers so
    // activity/tools and the agent info tab always agree.
    if let Ok(existing) = store.list_agent_mcp_servers(mortenx_runtime::BUILTIN_AGENT_ID) {
        for old in existing {
            if !config.mcp.servers.iter().any(|s| s.name == old.name) {
                let _ = store.delete_agent_mcp_server(mortenx_runtime::BUILTIN_AGENT_ID, &old.name);
            }
        }
    }
    for server in &config.mcp.servers {
        let _ = store.save_agent_mcp_server(
            mortenx_runtime::BUILTIN_AGENT_ID,
            &server.name,
            &server.command,
            &server.args,
            &server.env,
            server.enabled,
        );
    }
    // Backfill agents created before per-agent MCP records existed.
    for agent in store.list_agents().unwrap_or_default() {
        if agent.id == mortenx_runtime::BUILTIN_AGENT_ID {
            continue;
        }
        let empty = store
            .list_agent_mcp_servers(&agent.id)
            .map(|servers| servers.is_empty())
            .unwrap_or(false);
        if !empty {
            continue;
        }
        for server in &config.mcp.servers {
            let _ = store.save_agent_mcp_server(
                &agent.id,
                &server.name,
                &server.command,
                &server.args,
                &server.env,
                server.enabled,
            );
        }
    }
}

async fn worker_main(
    config: AppConfig,
    root: PathBuf,
    mut commands: mpsc::UnboundedReceiver<WorkerCommand>,
    events: mpsc::UnboundedSender<WorkerEvent>,
) {
    let config = Arc::new(config);
    let manager = match RunManager::new((*config).clone(), &root) {
        Ok(m) => Arc::new(m),
        Err(e) => {
            let _ = events.unbounded_send(WorkerEvent::Error {
                message: format!("failed to open runtime: {e}"),
            });
            return;
        }
    };
    sync_agent_mcp_defaults(&manager, &config);
    let skill_store = Arc::new(SkillStore::from_config(&config.skills, &root));
    let memory_store = if config.memory.enabled {
        let path = root.join(&config.memory.path);
        Some(Arc::new(MemoryStore::new(
            path,
            config.memory.max_entries,
            config.memory.max_entry_chars,
        )))
    } else {
        None
    };
    let repo: Arc<dyn mortenx_runtime::UserRepository> = manager.store().clone();
    let users = Arc::new(UserService::new(repo));
    let knowledge_store = Arc::new(KnowledgeBaseStore::from_project_root(&root));
    let worker = Arc::new(Worker {
        manager,
        config: config.clone(),
        root: root.clone(),
        skill_store,
        memory_store,
        knowledge_store,
        users,
        events,
    });
    let models = models_from_config(&config);
    let db_path = worker
        .manager
        .config()
        .resolve_path(&root, &worker.manager.config().storage.path);
    worker.emit(WorkerEvent::Ready {
        models,
        default_model: config.default_model_name().map(String::from),
        root: root.display().to_string(),
        db_path: db_path.display().to_string(),
    });
    worker.load_threads();
    worker.load_skills(None);
    worker.load_knowledge_bases();
    worker.load_memory(None, None);
    worker.load_mcp(None);
    worker.load_projects();
    worker.load_agents();
    worker.restore_session().await;
    let _scheduler = if config.scheduler.enabled {
        Some(mortenx_runtime::spawn_scheduler(worker.manager.clone()))
    } else {
        None
    };

    while let Some(cmd) = commands.next().await {
        worker.handle_command(cmd).await;
    }
}

/// UI-facing status label for a run status string.
pub fn status_label(status: &str) -> &'static str {
    match status {
        "pending" => "Queued",
        "running" => "Running",
        "success" => "Done",
        "error" => "Error",
        "cancelled" => "Cancelled",
        "interrupted" => "Interrupted",
        _ => "Idle",
    }
}

/// Convert a core RunStatus into display string.
pub fn run_status_str(status: RunStatus) -> &'static str {
    status.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use mortenx_core::config::parse_config_str;
    use std::time::Duration;

    fn mock_config() -> AppConfig {
        parse_config_str(
            r#"
models:
  - name: "mock"
    provider: "mock"
    model: "mock-1"
default_model: "mock"
"#,
        )
        .unwrap()
    }

    async fn next_event(rx: &mut mpsc::UnboundedReceiver<WorkerEvent>) -> WorkerEvent {
        tokio::time::timeout(Duration::from_secs(10), rx.next())
            .await
            .expect("timed out waiting for worker event")
            .expect("worker channel closed")
    }

    async fn wait_for<F>(rx: &mut mpsc::UnboundedReceiver<WorkerEvent>, mut pred: F) -> WorkerEvent
    where
        F: FnMut(&WorkerEvent) -> bool,
    {
        loop {
            let ev = next_event(rx).await;
            if pred(&ev) {
                return ev;
            }
        }
    }

    #[tokio::test]
    async fn bridge_initializes_and_lists_empty_state() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands: _commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let ready = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        if let WorkerEvent::Ready {
            models,
            default_model,
            db_path,
            ..
        } = ready
        {
            assert_eq!(models.len(), 1);
            assert_eq!(models[0].name, "mock");
            assert_eq!(models[0].model, "mock-1");
            assert_eq!(default_model.as_deref(), Some("mock"));
            assert!(db_path.ends_with(".mortenx/mortenx.db"));
        } else {
            panic!("expected ready");
        }
        let ev = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Threads { .. })).await;
        if let WorkerEvent::Threads { threads } = ev {
            assert!(threads.is_empty());
        }
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Skills { .. })).await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Memory { .. })).await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Projects { .. })).await;
    }

    #[tokio::test]
    async fn bridge_creates_and_selects_thread() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = commands.unbounded_send(WorkerCommand::CreateThread {
            title: Some("Hello Desktop".into()),
        });
        let created = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadCreated { .. })
        })
        .await;
        let thread_id = if let WorkerEvent::ThreadCreated { thread } = created {
            assert_eq!(thread.title, "Hello Desktop");
            thread.id
        } else {
            unreachable!()
        };
        let _ = commands.unbounded_send(WorkerCommand::SelectThread {
            thread_id: thread_id.clone(),
        });
        let selected = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadSelected { .. })
        })
        .await;
        if let WorkerEvent::ThreadSelected {
            thread,
            messages,
            artifacts,
        } = selected
        {
            assert_eq!(thread.id, thread_id);
            assert!(messages.is_empty());
            assert!(artifacts.is_empty());
        }
        let _ = commands.unbounded_send(WorkerCommand::DeleteThread {
            thread_id: thread_id.clone(),
        });
        let deleted = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadDeleted { .. })
        })
        .await;
        if let WorkerEvent::ThreadDeleted { thread_id: tid } = deleted {
            assert_eq!(tid, thread_id);
        }
    }

    #[tokio::test]
    async fn bridge_send_message_streams_transcript_title_and_finish() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = commands.unbounded_send(WorkerCommand::SendMessage {
            thread_id: None,
            text: "hello desktop".into(),
            model: None,
            agent_id: None,
        });
        let mut transcripts: Vec<Vec<UiMessage>> = Vec::new();
        let mut title: Option<String> = None;
        let finished: (String, String, String);
        let mut thread_id_seen: Option<String> = None;
        let mut usage_seen = false;
        loop {
            let ev = next_event(&mut events).await;
            match ev {
                WorkerEvent::ThreadSelected { thread, .. } => {
                    thread_id_seen = Some(thread.id);
                }
                WorkerEvent::RunStarted {
                    thread_id, run_id, ..
                } => {
                    thread_id_seen = Some(thread_id);
                    assert!(!run_id.is_empty());
                }
                WorkerEvent::Transcript { messages, .. } => transcripts.push(messages),
                WorkerEvent::Title { title: t, .. } => title = Some(t),
                WorkerEvent::Usage { .. } => usage_seen = true,
                WorkerEvent::RunFinished {
                    thread_id,
                    run_id,
                    status,
                    error: _,
                    title: ft,
                    ..
                } => {
                    finished = (thread_id, run_id, status);
                    if title.is_none() {
                        title = ft;
                    }
                    break;
                }
                WorkerEvent::Error { message } => panic!("worker error: {message}"),
                _ => {}
            }
        }
        assert!(usage_seen);
        assert_eq!(title.as_deref(), Some("hello desktop"));
        let (thread_id, _run_id, status) = finished;
        assert_eq!(status, "success");
        assert_eq!(thread_id_seen.as_deref(), Some(thread_id.as_str()));
        // First transcript has optimistic user message; final transcript has assistant echo.
        assert_eq!(transcripts[0].last().unwrap().content, "hello desktop");
        let last = transcripts.last().unwrap();
        assert!(last
            .iter()
            .any(|m| m.role == "user" && m.content == "hello desktop"));
        assert!(last
            .iter()
            .any(|m| m.role == "assistant" && m.content.contains("[mock] hello desktop")));

        // Select thread later loads persisted checkpoint transcript.
        let _ = commands.unbounded_send(WorkerCommand::SelectThread {
            thread_id: thread_id.clone(),
        });
        let selected = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadSelected { .. })
        })
        .await;
        if let WorkerEvent::ThreadSelected {
            thread, messages, ..
        } = selected
        {
            assert_eq!(thread.title, "hello desktop");
            assert_eq!(messages.len(), 2);
            assert!(messages[1].content.contains("[mock] hello desktop"));
        }
        let context = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Context { .. })).await;
        if let WorkerEvent::Context { messages, .. } = context {
            assert!(messages.iter().any(|m| m.role == "system"));
            assert!(messages.iter().any(|m| m.role == "user"));
            assert!(messages
                .iter()
                .any(|m| m.role == "assistant" && m.content.contains("[mock] hello desktop")));
            assert!(messages.iter().all(|m| m.tokens > 0));
        }
    }

    #[tokio::test]
    async fn bridge_manages_skills_memory_projects_and_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Skills { .. })).await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Memory { .. })).await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Projects { .. })).await;

        // Skills create/list/delete
        let _ = commands.unbounded_send(WorkerCommand::CreateSkill {
            agent_id: None,
            name: "Research".into(),
            description: "Deep research".into(),
            body: "Step 1".into(),
            allowed_tools: vec!["read_file".into()],
            license: Some("MIT".into()),
            compatibility: Some("mortenx".into()),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { skills, .. } if !skills.is_empty()),
        )
        .await;
        if let WorkerEvent::Skills { skills, .. } = ev {
            assert_eq!(skills[0].name, "research");
            assert_eq!(skills[0].body, "Step 1");
        }
        let _ = commands.unbounded_send(WorkerCommand::DeleteSkill {
            agent_id: None,
            name: "research".into(),
        });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { skills, .. } if skills.is_empty()),
        )
        .await;

        // Memory add/search/delete
        let _ = commands.unbounded_send(WorkerCommand::AddMemory {
            agent_id: None,
            content: "User likes Rust".into(),
            category: Some("pref".into()),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Memory { items, .. } if !items.is_empty()),
        )
        .await;
        let mem_id = if let WorkerEvent::Memory { items, .. } = ev {
            assert_eq!(items[0].content, "User likes Rust");
            items[0].id.clone()
        } else {
            unreachable!()
        };
        let _ = commands.unbounded_send(WorkerCommand::SearchMemory {
            agent_id: None,
            query: "rust".into(),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Memory { query: Some(_), .. })
        })
        .await;
        if let WorkerEvent::Memory { items, query, .. } = ev {
            assert_eq!(query.as_deref(), Some("rust"));
            assert_eq!(items.len(), 1);
        }
        let _ = commands.unbounded_send(WorkerCommand::DeleteMemory {
            agent_id: None,
            id: mem_id,
        });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Memory { items, query: None, .. } if items.is_empty()),
        )
        .await;

        // Projects create/archive/restore/trash
        let _ = commands.unbounded_send(WorkerCommand::CreateProject {
            name: "Demo".into(),
            description: "desc".into(),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Projects { projects } if !projects.is_empty()),
        )
        .await;
        let proj_id = if let WorkerEvent::Projects { projects } = ev {
            assert_eq!(projects[0].name, "Demo");
            projects[0].id.clone()
        } else {
            unreachable!()
        };
        let _ = commands.unbounded_send(WorkerCommand::ArchiveProject {
            id: proj_id.clone(),
            archive: true,
        });
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Projects { projects } if projects.iter().any(|p| p.status == "archived"))).await;
        let _ = commands.unbounded_send(WorkerCommand::ArchiveProject {
            id: proj_id.clone(),
            archive: false,
        });
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Projects { projects } if projects.iter().any(|p| p.status == "active"))).await;
        let _ = commands.unbounded_send(WorkerCommand::TrashProject {
            id: proj_id.clone(),
        });
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Projects { projects } if projects.iter().any(|p| p.trashed_at.is_some()))).await;
        let _ = commands.unbounded_send(WorkerCommand::RestoreProject {
            id: proj_id.clone(),
        });
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Projects { projects } if projects.iter().any(|p| p.id == proj_id && p.trashed_at.is_none() && p.status == "active"))).await;

        // Artifacts: create thread and write a file in its workspace
        let _ = commands.unbounded_send(WorkerCommand::CreateThread { title: None });
        let created = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadCreated { .. })
        })
        .await;
        let thread_id = if let WorkerEvent::ThreadCreated { thread } = created {
            thread.id
        } else {
            unreachable!()
        };
        // Assign thread to the project and share files in its public data area.
        let _ = commands.unbounded_send(WorkerCommand::AssignThreadToProject {
            thread_id: thread_id.clone(),
            project_id: Some(proj_id.clone()),
        });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Threads { threads }
                if threads.iter().any(|t| t.id == thread_id && t.project_id.as_deref() == Some(proj_id.as_str())))
        })
        .await;
        let _ = commands.unbounded_send(WorkerCommand::UploadProjectFile {
            project_id: proj_id.clone(),
            name: "shared.txt".into(),
            content: "hello shared".into(),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ProjectUploads { project_id, uploads }
                if project_id == &proj_id && !uploads.is_empty())
        })
        .await;
        if let WorkerEvent::ProjectUploads { uploads, .. } = ev {
            assert_eq!(uploads[0].name, "shared.txt");
            assert_eq!(uploads[0].path, "shared/shared.txt");
        }
        let shared_file = dir
            .path()
            .canonicalize()
            .unwrap()
            .join(".mortenx/projects")
            .join(&proj_id)
            .join("workspace/shared/shared.txt");
        assert_eq!(
            std::fs::read_to_string(&shared_file).unwrap(),
            "hello shared"
        );

        let ws_dir = dir
            .path()
            .canonicalize()
            .unwrap()
            .join(".mortenx/projects")
            .join(&proj_id)
            .join("workspace");
        std::fs::create_dir_all(&ws_dir).unwrap();
        std::fs::write(ws_dir.join("note.txt"), "artifact preview").unwrap();
        let _ = commands.unbounded_send(WorkerCommand::RefreshArtifacts {
            thread_id: thread_id.clone(),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Artifacts { artifacts, .. } if !artifacts.is_empty()),
        )
        .await;
        if let WorkerEvent::Artifacts { artifacts, .. } = ev {
            assert_eq!(artifacts[0].path, "note.txt");
            assert_eq!(artifacts[0].size, 16);
        }
        let _ = commands.unbounded_send(WorkerCommand::ReadArtifact {
            thread_id: thread_id.clone(),
            path: "note.txt".into(),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ArtifactContent { .. })
        })
        .await;
        if let WorkerEvent::ArtifactContent { content, .. } = ev {
            assert_eq!(content, "artifact preview");
        }
        // traversal blocked
        let _ = commands.unbounded_send(WorkerCommand::ReadArtifact {
            thread_id,
            path: "../secret.txt".into(),
        });
        let ev = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Error { .. })).await;
        if let WorkerEvent::Error { message } = ev {
            assert!(!message.is_empty());
        }
    }

    #[tokio::test]
    async fn bridge_scopes_agent_resources_by_agent() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;

        let _ = commands.unbounded_send(WorkerCommand::CreateAgent {
            name: "Scoped".into(),
            description: String::new(),
            kind: "managed".into(),
            config: json!({}),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Agents { agents } if agents.iter().any(|a| a.name == "Scoped")),
        )
        .await;
        let agent_id = if let WorkerEvent::Agents { agents } = ev {
            agents.into_iter().find(|a| a.name == "Scoped").unwrap().id
        } else {
            unreachable!()
        };

        let _ = commands.unbounded_send(WorkerCommand::CreateSkill {
            agent_id: Some(agent_id.clone()),
            name: "Scoped-Skill".into(),
            description: "only here".into(),
            body: "body".into(),
            allowed_tools: Vec::new(),
            license: None,
            compatibility: None,
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { agent_id: Some(id), skills } if id == &agent_id && !skills.is_empty()),
        )
        .await;
        if let WorkerEvent::Skills { skills, .. } = ev {
            assert_eq!(skills[0].name, "scoped-skill");
        }
        let _ = commands.unbounded_send(WorkerCommand::RefreshSkills { agent_id: None });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { agent_id: None, skills } if skills.is_empty()),
        )
        .await;

        let _ = commands.unbounded_send(WorkerCommand::AddMemory {
            agent_id: Some(agent_id.clone()),
            content: "agent-only memory".into(),
            category: None,
        });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Memory { agent_id: Some(id), items, .. } if id == &agent_id && items.len() == 1),
        )
        .await;
        let _ = commands.unbounded_send(WorkerCommand::RefreshMemory { agent_id: None });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Memory { agent_id: None, items, .. } if items.is_empty()),
        )
        .await;

        let _ = commands.unbounded_send(WorkerCommand::RefreshMcp {
            agent_id: Some(agent_id.clone()),
        });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::McpServers { agent_id: Some(id), servers } if id == &agent_id && servers.is_empty()),
        )
        .await;
    }

    #[tokio::test]
    async fn bridge_emits_persisted_activity_timeline_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = commands.unbounded_send(WorkerCommand::SendMessage {
            thread_id: None,
            text: "activity audit".into(),
            model: None,
            agent_id: None,
        });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::RunFinished { .. })
        })
        .await;
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::ActivityTimeline { entries, .. } if entries.len() >= 2),
        )
        .await;
        if let WorkerEvent::ActivityTimeline { entries, .. } = ev {
            assert!(entries
                .windows(2)
                .all(|pair| pair[0].created_at >= pair[1].created_at));
            assert!(entries.iter().any(|entry| entry.kind == "run"));
            assert!(entries.iter().any(|entry| entry.kind == "finished"));
            assert!(entries.iter().all(|entry| !entry.raw.is_empty()));
            assert!(entries.iter().any(|entry| entry.raw.contains("\"kind\"")));
            assert!(entries.iter().all(|entry| entry.seq.is_some()));
            let deltas: Vec<_> = entries
                .iter()
                .filter(|entry| entry.kind == "delta")
                .collect();
            assert!(!deltas.is_empty());
            let message_ids: Vec<_> = entries
                .iter()
                .filter(|entry| entry.kind == "message")
                .map(|entry| entry.id.as_str())
                .collect();
            assert!(!message_ids.is_empty());
            for delta in deltas {
                assert!(delta
                    .group_id
                    .as_deref()
                    .is_some_and(|parent| message_ids.contains(&parent)));
            }
        }
    }

    #[tokio::test]
    async fn bridge_syncs_configured_mcp_to_agents() {
        let dir = tempfile::tempdir().unwrap();
        let config = mortenx_core::config::parse_config_str(
            r#"
models:
  - name: "mock"
    provider: "mock"
    model: "mock-1"
default_model: "mock"
mcp:
  servers:
    - name: "demo"
      command: "echo"
      args: ["hello"]
      enabled: true
"#,
        )
        .unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(config, dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;

        let _ = commands.unbounded_send(WorkerCommand::RefreshMcp {
            agent_id: Some(mortenx_runtime::BUILTIN_AGENT_ID.to_string()),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::McpServers { agent_id: Some(id), servers }
                if id == mortenx_runtime::BUILTIN_AGENT_ID && !servers.is_empty())
        })
        .await;
        if let WorkerEvent::McpServers { servers, .. } = ev {
            assert_eq!(servers[0].name, "demo");
            assert_eq!(servers[0].command, "echo");
            assert_eq!(servers[0].args, vec!["hello".to_string()]);
        }

        let _ = commands.unbounded_send(WorkerCommand::CreateAgent {
            name: "Inheriting".into(),
            description: String::new(),
            kind: "managed".into(),
            config: json!({}),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Agents { agents } if agents.iter().any(|a| a.name == "Inheriting")),
        )
        .await;
        let agent_id = if let WorkerEvent::Agents { agents } = ev {
            agents
                .into_iter()
                .find(|a| a.name == "Inheriting")
                .unwrap()
                .id
        } else {
            unreachable!()
        };
        let _ = commands.unbounded_send(WorkerCommand::RefreshMcp {
            agent_id: Some(agent_id.clone()),
        });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::McpServers { agent_id: Some(id), servers }
                if id == &agent_id && servers.len() == 1 && servers[0].name == "demo")
        })
        .await;
    }

    #[tokio::test]
    async fn bridge_manages_agents_crud() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let builtin = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Agents { .. })).await;
        if let WorkerEvent::Agents { agents } = builtin {
            assert_eq!(agents.len(), 1);
            assert!(agents[0].is_builtin);
        }

        let _ = commands.unbounded_send(WorkerCommand::CreateAgent {
            name: "Local Helper".into(),
            description: "managed".into(),
            kind: "managed".into(),
            config: json!({"model": "mock", "max_turns": 12}),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Agents { agents }
                if agents.iter().any(|a| a.name == "Local Helper"))
        })
        .await;
        let created_id = if let WorkerEvent::Agents { agents } = ev {
            let created = agents.iter().find(|a| a.name == "Local Helper").unwrap();
            assert_eq!(created.kind, "managed");
            assert_eq!(created.model, "mock");
            created.id.clone()
        } else {
            unreachable!()
        };

        let _ = commands.unbounded_send(WorkerCommand::UpdateAgent {
            id: created_id.clone(),
            name: "Remote Proxy".into(),
            description: "proxy".into(),
            kind: "proxy".into(),
            config: json!({"endpoint": "https://example.com/agent"}),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Agents { agents }
                if agents.iter().any(|a| a.name == "Remote Proxy"))
        })
        .await;
        if let WorkerEvent::Agents { agents } = ev {
            let updated = agents.iter().find(|a| a.name == "Remote Proxy").unwrap();
            assert!(updated.is_proxy());
            assert_eq!(updated.endpoint, "https://example.com/agent");
        }

        let _ = commands.unbounded_send(WorkerCommand::DeleteAgent { id: created_id });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Agents { agents }
                if agents.len() == 1 && agents[0].is_builtin)
        })
        .await;
    }

    #[tokio::test]
    async fn bridge_thread_actions_search_stats_and_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Threads { .. })).await;

        // Create a thread and run one mock exchange.
        let _ = commands.unbounded_send(WorkerCommand::CreateThread {
            title: Some("Alpha".into()),
        });
        let thread_id = match wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadCreated { .. })
        })
        .await
        {
            WorkerEvent::ThreadCreated { thread } => thread.id,
            _ => unreachable!(),
        };
        let _ = commands.unbounded_send(WorkerCommand::SendMessage {
            thread_id: Some(thread_id.clone()),
            text: "hello needle".into(),
            model: None,
            agent_id: None,
        });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::RunFinished { .. })
        })
        .await;

        // Rename
        let _ = commands.unbounded_send(WorkerCommand::RenameThread {
            thread_id: thread_id.clone(),
            title: "Renamed Alpha".into(),
        });
        let renamed = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadRenamed { .. })
        })
        .await;
        match renamed {
            WorkerEvent::ThreadRenamed { thread } => {
                assert_eq!(thread.title, "Renamed Alpha");
            }
            _ => unreachable!(),
        }

        // Global search across message content
        let _ = commands.unbounded_send(WorkerCommand::SearchThreads {
            query: "needle".into(),
            limit: 10,
        });
        let search = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::SearchResults { .. })
        })
        .await;
        match search {
            WorkerEvent::SearchResults { query, results } => {
                assert_eq!(query, "needle");
                assert_eq!(results.len(), 1);
                assert_eq!(results[0].thread_id, thread_id);
                assert!(results[0].matched_in.iter().any(|m| m == "message"));
            }
            _ => unreachable!(),
        }

        // Fork with truncation
        let _ = commands.unbounded_send(WorkerCommand::ForkThread {
            thread_id: thread_id.clone(),
            title: Some("Branch".into()),
            max_messages: Some(1),
        });
        let forked = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadForked { .. })
        })
        .await;
        let forked_id = match forked {
            WorkerEvent::ThreadForked {
                source_thread_id,
                thread,
                message_count,
            } => {
                assert_eq!(source_thread_id, thread_id);
                assert_eq!(thread.title, "Branch");
                assert_eq!(message_count, 1);
                thread.id
            }
            _ => unreachable!(),
        };
        assert_ne!(forked_id, thread_id);

        // Export Markdown to a project-relative file
        let _ = commands.unbounded_send(WorkerCommand::ExportThread {
            thread_id: thread_id.clone(),
            format: "markdown".into(),
            output: "exports/thread.md".into(),
        });
        let exported = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::ThreadExported { .. })
        })
        .await;
        if let WorkerEvent::ThreadExported { path, format, .. } = exported {
            assert_eq!(format, "markdown");
            assert!(path.ends_with("exports\\thread.md") || path.ends_with("exports/thread.md"));
            let body = std::fs::read_to_string(&path).unwrap();
            assert!(body.contains("hello needle"));
        } else {
            unreachable!();
        }

        // Stats
        let _ = commands.unbounded_send(WorkerCommand::RefreshStats);
        let stats = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Stats { .. })).await;
        if let WorkerEvent::Stats { stats } = stats {
            assert!(stats.threads >= 2);
            assert!(stats.runs_total >= 1);
            assert!(!stats.models.is_empty());
        } else {
            unreachable!();
        }

        // Scheduled tasks create -> toggle -> trigger -> delete
        let _ = commands.unbounded_send(WorkerCommand::CreateTask {
            name: "Daily check".into(),
            schedule: "every 60s".into(),
            prompt: "summarize status".into(),
            description: String::new(),
            model: None,
        });
        let task = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Tasks { tasks } if !tasks.is_empty()),
        )
        .await;
        let task_id = match task {
            WorkerEvent::Tasks { tasks } => {
                assert_eq!(tasks[0].name, "Daily check");
                assert!(tasks[0].enabled);
                tasks[0].id.clone()
            }
            _ => unreachable!(),
        };
        let _ = commands.unbounded_send(WorkerCommand::ToggleTask {
            id: task_id.clone(),
            enabled: false,
        });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Tasks { tasks } if tasks.iter().any(|t| t.id == task_id && !t.enabled))
        })
        .await;
        let _ = commands.unbounded_send(WorkerCommand::TriggerTask {
            id: task_id.clone(),
        });
        let triggered = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::TaskTriggered { .. })
        })
        .await;
        if let WorkerEvent::TaskTriggered { task_id: id, .. } = triggered {
            assert_eq!(id, task_id);
        } else {
            unreachable!();
        }
        let _ = commands.unbounded_send(WorkerCommand::DeleteTask {
            id: task_id.clone(),
        });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Tasks { tasks } if tasks.is_empty()),
        )
        .await;
    }

    #[tokio::test]
    async fn bridge_auth_register_login_cached_session_and_logout() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), root.clone());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::AuthState { user: None })
        })
        .await;

        let _ = commands.unbounded_send(WorkerCommand::Register {
            username: "Alice".into(),
            email: "Alice@Example.com".into(),
            password: "secret123".into(),
            display_name: Some("Alice".into()),
        });
        let auth = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::AuthState { user: Some(_) })
        })
        .await;
        if let WorkerEvent::AuthState { user: Some(user) } = auth {
            assert_eq!(user.username, "alice");
            assert_eq!(user.email, "alice@example.com");
        }
        let session_path = root.join(".mortenx").join("session.json");
        assert!(session_path.exists());

        // Simulate next launch: a fresh worker restores the cached token.
        let Bridge {
            commands: commands2,
            events: mut events2,
        } = Bridge::spawn(mock_config(), root.clone());
        let _ = wait_for(&mut events2, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let restored = wait_for(&mut events2, |ev| {
            matches!(ev, WorkerEvent::AuthState { user: Some(_) })
        })
        .await;
        if let WorkerEvent::AuthState { user: Some(user) } = restored {
            assert_eq!(user.username, "alice");
        }

        let _ = commands2.unbounded_send(WorkerCommand::Logout);
        let _ = wait_for(&mut events2, |ev| {
            matches!(ev, WorkerEvent::AuthState { user: None })
        })
        .await;
        assert!(!session_path.exists());

        let _ = commands2.unbounded_send(WorkerCommand::Login {
            identifier: "alice".into(),
            password: "secret123".into(),
        });
        let login = wait_for(&mut events2, |ev| {
            matches!(ev, WorkerEvent::AuthState { user: Some(_) })
        })
        .await;
        assert!(matches!(login, WorkerEvent::AuthState { user: Some(_) }));
        let _ = commands2.unbounded_send(WorkerCommand::Login {
            identifier: "alice".into(),
            password: "wrong".into(),
        });
        let err = wait_for(&mut events2, |ev| matches!(ev, WorkerEvent::Error { .. })).await;
        assert!(matches!(err, WorkerEvent::Error { .. }));
    }

    #[tokio::test]
    async fn bridge_manages_skill_crud_knowledge_bases_and_agent_selection() {
        let dir = tempfile::tempdir().unwrap();
        let Bridge {
            commands,
            mut events,
        } = Bridge::spawn(mock_config(), dir.path().to_path_buf());
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::Ready { .. })).await;
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { skills, .. } if skills.is_empty()),
        )
        .await;
        let _ = wait_for(&mut events, |ev| matches!(ev, WorkerEvent::KnowledgeBases { knowledge_bases } if knowledge_bases.is_empty())).await;

        // Skill create/update with standard fields.
        let _ = commands.unbounded_send(WorkerCommand::CreateSkill {
            agent_id: None,
            name: "Research".into(),
            description: "Deep research".into(),
            body: "Step 1".into(),
            allowed_tools: vec!["read_file".into(), "grep".into()],
            license: Some("MIT".into()),
            compatibility: Some("mortenx".into()),
        });
        let ev = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { skills, .. } if !skills.is_empty()),
        )
        .await;
        if let WorkerEvent::Skills { skills, .. } = ev {
            assert_eq!(skills[0].name, "research");
            assert_eq!(skills[0].license, "MIT");
            assert_eq!(skills[0].compatibility, "mortenx");
            assert_eq!(skills[0].allowed_tools, vec!["read_file", "grep"]);
        }
        let _ = commands.unbounded_send(WorkerCommand::UpdateSkill {
            agent_id: None,
            original_name: "research".into(),
            name: "research-v2".into(),
            description: "Updated research".into(),
            body: "Step 2".into(),
            allowed_tools: vec!["read_file".into()],
            license: None,
            compatibility: None,
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Skills { skills, .. } if skills.iter().any(|s| s.name == "research-v2"))
        })
        .await;
        if let WorkerEvent::Skills { skills, .. } = ev {
            assert_eq!(skills[0].description, "Updated research");
            assert_eq!(skills[0].body, "Step 2");
        }

        // Knowledge base CRUD + file tree.
        let _ = commands.unbounded_send(WorkerCommand::CreateKnowledgeBase {
            name: "Product Docs".into(),
            description: "Docs".into(),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::KnowledgeBases { knowledge_bases } if !knowledge_bases.is_empty())
        })
        .await;
        let kb_id = if let WorkerEvent::KnowledgeBases { knowledge_bases } = ev {
            assert_eq!(knowledge_bases[0].name, "Product Docs");
            knowledge_bases[0].id.clone()
        } else {
            unreachable!()
        };
        let _ = commands.unbounded_send(WorkerCommand::AddKnowledgeFile {
            knowledge_base_id: kb_id.clone(),
            path: "guides/start.md".into(),
            content: "hello kb".into(),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::KnowledgeFiles { knowledge_base_id, files }
                if knowledge_base_id == &kb_id && !files.is_empty())
        })
        .await;
        if let WorkerEvent::KnowledgeFiles { files, .. } = ev {
            assert!(files.iter().any(|f| f.path == "guides" && f.is_dir));
            assert!(files
                .iter()
                .any(|f| f.path == "guides/start.md" && !f.is_dir));
        }
        let _ = commands.unbounded_send(WorkerCommand::ReadKnowledgeFile {
            knowledge_base_id: kb_id.clone(),
            path: "guides/start.md".into(),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::KnowledgeFileContent { content, .. } if content == "hello kb")
        })
        .await;
        assert!(matches!(ev, WorkerEvent::KnowledgeFileContent { .. }));

        // Agent stores selected skills + knowledge bases.
        let _ = commands.unbounded_send(WorkerCommand::CreateAgent {
            name: "KB Agent".into(),
            description: "uses kb".into(),
            kind: "managed".into(),
            config: json!({
                "skills": ["research-v2"],
                "knowledge_bases": [kb_id.clone()],
            }),
        });
        let ev = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::Agents { agents } if agents.iter().any(|a| a.name == "KB Agent"))
        })
        .await;
        if let WorkerEvent::Agents { agents } = ev {
            let agent = agents.iter().find(|a| a.name == "KB Agent").unwrap();
            assert_eq!(agent.skills, vec!["research-v2"]);
            assert_eq!(agent.knowledge_bases, vec![kb_id.clone()]);
        }

        let _ = commands.unbounded_send(WorkerCommand::DeleteKnowledgeFile {
            knowledge_base_id: kb_id.clone(),
            path: "guides/start.md".into(),
        });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::KnowledgeFiles { knowledge_base_id, files }
                if knowledge_base_id == &kb_id && !files.iter().any(|f| !f.is_dir))
        })
        .await;
        let _ = commands.unbounded_send(WorkerCommand::DeleteKnowledgeBase { id: kb_id });
        let _ = wait_for(&mut events, |ev| {
            matches!(ev, WorkerEvent::KnowledgeBases { knowledge_bases } if knowledge_bases.is_empty())
        })
        .await;
        let _ = commands.unbounded_send(WorkerCommand::DeleteSkill {
            agent_id: None,
            name: "research-v2".into(),
        });
        let _ = wait_for(
            &mut events,
            |ev| matches!(ev, WorkerEvent::Skills { skills, .. } if skills.is_empty()),
        )
        .await;
    }

    #[tokio::test]
    async fn status_helpers() {
        assert_eq!(status_label("running"), "Running");
        assert_eq!(status_label("weird"), "Idle");
        assert_eq!(run_status_str(RunStatus::Success), "success");
    }
}
