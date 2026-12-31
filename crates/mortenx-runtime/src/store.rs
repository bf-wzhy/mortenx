use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use mortenx_core::event::EventCategory;
use mortenx_core::{new_id, now_rfc3339, MortenxError, Result, RunEvent, RunStatus};
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Stable id for the built-in default agent.
pub const BUILTIN_AGENT_ID: &str = "builtin_default";

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS threads (
    id TEXT PRIMARY KEY,
    title TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    project_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);
CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL,
    status TEXT NOT NULL,
    input_json TEXT NOT NULL DEFAULT '{}',
    output_json TEXT,
    error TEXT,
    stop_reason TEXT,
    model_name TEXT,
    created_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    idempotency_key TEXT
);
CREATE INDEX IF NOT EXISTS idx_runs_thread ON runs(thread_id, created_at);
CREATE UNIQUE INDEX IF NOT EXISTS idx_runs_idem ON runs(thread_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL;
CREATE TABLE IF NOT EXISTS run_events (
    thread_id TEXT NOT NULL,
    run_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    event_type TEXT NOT NULL,
    category TEXT NOT NULL,
    content_json TEXT NOT NULL,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    raw_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    PRIMARY KEY (thread_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_events_run ON run_events(run_id, seq);
CREATE TABLE IF NOT EXISTS run_event_thread_seq (
    thread_id TEXT PRIMARY KEY,
    seq INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS checkpoints (
    thread_id TEXT NOT NULL,
    checkpoint_id TEXT NOT NULL,
    step INTEGER NOT NULL,
    state_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (thread_id, checkpoint_id)
);
CREATE INDEX IF NOT EXISTS idx_checkpoints_thread ON checkpoints(thread_id, step);
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    instructions TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    trashed_at TEXT
);
CREATE TABLE IF NOT EXISTS agents (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    config_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS agent_skills (
    agent_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL DEFAULT '',
    allowed_tools_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (agent_id, name)
);
CREATE TABLE IF NOT EXISTS agent_memories (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    content TEXT NOT NULL,
    category TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_memories_agent
    ON agent_memories(agent_id, updated_at);
CREATE TABLE IF NOT EXISTS agent_mcp_servers (
    agent_id TEXT NOT NULL,
    name TEXT NOT NULL,
    command TEXT NOT NULL,
    args_json TEXT NOT NULL DEFAULT '[]',
    env_json TEXT NOT NULL DEFAULT '{}',
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (agent_id, name)
);
CREATE TABLE IF NOT EXISTS project_documents (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    name TEXT NOT NULL,
    content TEXT NOT NULL,
    summary TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    trashed_at TEXT,
    trash_origin TEXT
);
CREATE TABLE IF NOT EXISTS uploads (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL,
    name TEXT NOT NULL,
    stored_path TEXT NOT NULL,
    size INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS project_uploads (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    name TEXT NOT NULL,
    stored_path TEXT NOT NULL,
    size INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_project_uploads_project
    ON project_uploads(project_id, created_at);
CREATE TABLE IF NOT EXISTS project_agents (
    project_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (project_id, agent_id)
);
CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    email TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL DEFAULT '',
    password_hash TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS user_sessions (
    token_hash TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_user_sessions_user ON user_sessions(user_id);
CREATE TABLE IF NOT EXISTS scheduled_tasks (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    schedule TEXT NOT NULL,
    timezone TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    prompt TEXT NOT NULL DEFAULT '',
    thread_id TEXT,
    model_name TEXT,
    next_run_at TEXT,
    last_run_at TEXT,
    last_status TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
"#;

/// Thread record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThreadRecord {
    pub id: String,
    pub title: Option<String>,
    pub metadata: Value,
    pub project_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NewThread {
    pub title: Option<String>,
    pub metadata: Value,
    pub project_id: Option<String>,
}

/// Run record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RunRecord {
    pub id: String,
    pub thread_id: String,
    pub status: RunStatus,
    pub input: Value,
    pub output: Option<Value>,
    pub error: Option<String>,
    pub stop_reason: Option<String>,
    pub model_name: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub metadata: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
}

/// Checkpoint record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CheckpointRecord {
    pub thread_id: String,
    pub checkpoint_id: String,
    pub step: i64,
    pub state: Value,
    pub created_at: String,
}

/// Agent configuration record (managed or proxy agent).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub config: Value,
    pub created_at: String,
    pub updated_at: String,
}

/// Per-agent skill record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentSkillRecord {
    pub agent_id: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub allowed_tools: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Per-agent memory record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMemoryRecord {
    pub id: String,
    pub agent_id: String,
    pub content: String,
    pub category: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Per-agent MCP server record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMcpRecord {
    pub agent_id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Project record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed_at: Option<String>,
}

/// Project document record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectDocument {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub content: String,
    pub summary: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_origin: Option<String>,
}

/// Upload record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UploadRecord {
    pub id: String,
    pub thread_id: String,
    pub name: String,
    pub stored_path: String,
    pub size: i64,
    pub created_at: String,
}

/// Project shared-area upload record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectUpload {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub stored_path: String,
    pub size: i64,
    pub created_at: String,
}

/// Scheduled task record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScheduledTask {
    pub id: String,
    pub name: String,
    pub description: String,
    pub schedule: String,
    pub timezone: Option<String>,
    pub enabled: bool,
    pub prompt: String,
    pub thread_id: Option<String>,
    pub model_name: Option<String>,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct NewScheduledTask {
    pub name: String,
    pub description: String,
    pub schedule: String,
    pub timezone: Option<String>,
    pub enabled: bool,
    pub prompt: String,
    pub thread_id: Option<String>,
    pub model_name: Option<String>,
    pub next_run_at: Option<String>,
}

/// SQLite-backed persistence layer.
#[derive(Clone)]
pub struct SqliteStore {
    conn: Arc<Mutex<Connection>>,
    path: Option<String>,
}

impl SqliteStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| MortenxError::Storage(format!("failed to open sqlite db: {e}")))?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            path: Some(path.display().to_string()),
        };
        store.init()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| MortenxError::Storage(format!("failed to open sqlite memory db: {e}")))?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
            path: None,
        };
        store.init()?;
        Ok(store)
    }

    fn init(&self) -> Result<()> {
        let conn = self.conn.lock();
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "foreign_keys", "ON").ok();
        conn.execute_batch(SCHEMA)
            .map_err(|e| MortenxError::Storage(format!("failed to init schema: {e}")))?;
        // Backward-compatible migration for pre-audit databases.
        let _ = conn.execute(
            "ALTER TABLE run_events ADD COLUMN raw_json TEXT NOT NULL DEFAULT '{}'",
            [],
        );
        let now = now_rfc3339();
        conn.execute(
            "INSERT OR IGNORE INTO agents (id, name, description, kind, config_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                BUILTIN_AGENT_ID,
                "Default Agent",
                "Built-in default agent used for new chats",
                "managed",
                serde_json::json!({
                    "model": "",
                    "system_prompt": "",
                    "max_turns": 50,
                    "builtin": true
                })
                .to_string(),
                now,
                now
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    // ------------------------- Threads -------------------------

    pub fn create_thread(&self, input: NewThread) -> Result<ThreadRecord> {
        let id = new_id("thread");
        let now = now_rfc3339();
        let metadata = if input.metadata.is_null() {
            serde_json::json!({})
        } else {
            input.metadata
        };
        let record = ThreadRecord {
            id: id.clone(),
            title: input.title,
            metadata,
            project_id: input.project_id,
            created_at: now.clone(),
            updated_at: now.clone(),
            deleted_at: None,
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO threads (id, title, metadata_json, project_id, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                record.id,
                record.title,
                record.metadata.to_string(),
                record.project_id,
                record.created_at,
                record.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn get_thread(&self, id: &str) -> Result<ThreadRecord> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, title, metadata_json, project_id, created_at, updated_at, deleted_at
                 FROM threads WHERE id = ?1 AND deleted_at IS NULL",
                params![id],
                row_to_thread,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        row.ok_or_else(|| MortenxError::NotFound(format!("thread `{id}`")))
    }

    pub fn list_threads(
        &self,
        limit: usize,
        offset: usize,
        search: Option<&str>,
    ) -> Result<Vec<ThreadRecord>> {
        let conn = self.conn.lock();
        let pattern = format!("%{}%", search.unwrap_or(""));
        let mut stmt = conn
            .prepare(
                "SELECT id, title, metadata_json, project_id, created_at, updated_at, deleted_at
                 FROM threads
                 WHERE deleted_at IS NULL
                   AND (?1 = '' OR title LIKE ?2 OR id LIKE ?2 OR metadata_json LIKE ?2)
                 ORDER BY updated_at DESC, created_at DESC
                 LIMIT ?3 OFFSET ?4",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(
                params![search.unwrap_or(""), pattern, limit as i64, offset as i64],
                row_to_thread,
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn update_thread(
        &self,
        id: &str,
        title: Option<&str>,
        metadata: Option<&Value>,
        project_id: Option<Option<&str>>,
    ) -> Result<ThreadRecord> {
        let existing = self.get_thread(id)?;
        let new_title = title.map(|t| t.to_string()).or(existing.title);
        let new_metadata = metadata.cloned().unwrap_or(existing.metadata);
        let new_project = match project_id {
            Some(p) => p.map(String::from),
            None => existing.project_id,
        };
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            conn.execute(
                "UPDATE threads SET title = ?2, metadata_json = ?3, project_id = ?4, updated_at = ?5 WHERE id = ?1",
                params![id, new_title, new_metadata.to_string(), new_project, now],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        }
        self.get_thread(id)
    }

    pub fn touch_thread(&self, id: &str, title: Option<&str>) -> Result<()> {
        let now = now_rfc3339();
        let conn = self.conn.lock();
        if let Some(t) = title {
            conn.execute(
                "UPDATE threads SET updated_at = ?2, title = COALESCE(title, ?3) WHERE id = ?1",
                params![id, now, t],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        } else {
            conn.execute(
                "UPDATE threads SET updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        }
        Ok(())
    }

    pub fn set_thread_title_if_empty(&self, id: &str, title: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE threads SET title = ?2 WHERE id = ?1 AND (title IS NULL OR title = '')",
            params![id, title],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Delete a thread and all associated runs/events/checkpoints/uploads.
    pub fn delete_thread(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute("DELETE FROM threads WHERE id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("thread `{id}`")));
        }
        conn.execute("DELETE FROM runs WHERE thread_id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute("DELETE FROM run_events WHERE thread_id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "DELETE FROM run_event_thread_seq WHERE thread_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute("DELETE FROM checkpoints WHERE thread_id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute("DELETE FROM uploads WHERE thread_id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    // ------------------------- Runs -------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_run(
        &self,
        thread_id: &str,
        input: &Value,
        model_name: Option<&str>,
        metadata: &Value,
        idempotency_key: Option<&str>,
    ) -> Result<RunRecord> {
        // Check idempotency inside the same connection lock.
        let conn = self.conn.lock();
        if let Some(key) = idempotency_key {
            if let Some(existing) = conn
                .query_row(
                    "SELECT id, thread_id, status, input_json, output_json, error, stop_reason, model_name,
                            created_at, started_at, finished_at, metadata_json, idempotency_key
                     FROM runs WHERE thread_id = ?1 AND idempotency_key = ?2",
                    params![thread_id, key],
                    row_to_run,
                )
                .optional()
                .map_err(|e| MortenxError::Storage(e.to_string()))?
            {
                if &existing.input != input {
                    return Err(MortenxError::Conflict(
                        "Idempotency-Key reused with different input".into(),
                    ));
                }
                return Ok(existing);
            }
        }
        let record = RunRecord {
            id: new_id("run"),
            thread_id: thread_id.to_string(),
            status: RunStatus::Pending,
            input: input.clone(),
            output: None,
            error: None,
            stop_reason: None,
            model_name: model_name.map(String::from),
            created_at: now_rfc3339(),
            started_at: None,
            finished_at: None,
            metadata: if metadata.is_null() {
                serde_json::json!({})
            } else {
                metadata.clone()
            },
            idempotency_key: idempotency_key.map(String::from),
        };
        conn.execute(
            "INSERT INTO runs (id, thread_id, status, input_json, model_name, created_at, metadata_json, idempotency_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.id,
                record.thread_id,
                record.status.as_str(),
                record.input.to_string(),
                record.model_name,
                record.created_at,
                record.metadata.to_string(),
                record.idempotency_key
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn get_run(&self, run_id: &str) -> Result<RunRecord> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, thread_id, status, input_json, output_json, error, stop_reason, model_name,
                        created_at, started_at, finished_at, metadata_json, idempotency_key
                 FROM runs WHERE id = ?1",
                params![run_id],
                row_to_run,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        row.ok_or_else(|| MortenxError::NotFound(format!("run `{run_id}`")))
    }

    pub fn get_run_in_thread(&self, thread_id: &str, run_id: &str) -> Result<RunRecord> {
        let run = self.get_run(run_id)?;
        if run.thread_id != thread_id {
            return Err(MortenxError::NotFound(format!(
                "run `{run_id}` in thread `{thread_id}`"
            )));
        }
        Ok(run)
    }

    pub fn list_runs(&self, thread_id: &str, limit: usize) -> Result<Vec<RunRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, thread_id, status, input_json, output_json, error, stop_reason, model_name,
                        created_at, started_at, finished_at, metadata_json, idempotency_key
                 FROM runs WHERE thread_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT ?2",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![thread_id, limit as i64], row_to_run)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn active_run_for_thread(&self, thread_id: &str) -> Result<Option<RunRecord>> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, thread_id, status, input_json, output_json, error, stop_reason, model_name,
                        created_at, started_at, finished_at, metadata_json, idempotency_key
                 FROM runs WHERE thread_id = ?1 AND status IN ('pending','running')
                 ORDER BY created_at DESC LIMIT 1",
                params![thread_id],
                row_to_run,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(row)
    }

    pub fn mark_run_running(&self, run_id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE runs SET status = 'running', started_at = ?2 WHERE id = ?1",
            params![run_id, now_rfc3339()],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn finish_run(
        &self,
        run_id: &str,
        status: RunStatus,
        output: Option<&Value>,
        error: Option<&str>,
        stop_reason: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE runs SET status = ?2, output_json = ?3, error = ?4, stop_reason = ?5, finished_at = ?6
             WHERE id = ?1",
            params![
                run_id,
                status.as_str(),
                output.map(|v| v.to_string()),
                error,
                stop_reason,
                now_rfc3339()
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    // ------------------------- Events -------------------------

    /// Append an event, allocating the next thread-global `seq`. Returns the stored event.
    pub fn append_event(
        &self,
        thread_id: &str,
        run_id: &str,
        event_type: &str,
        category: EventCategory,
        content: Value,
        metadata: Value,
    ) -> Result<RunEvent> {
        self.append_event_with_raw(
            thread_id, run_id, event_type, category, content, metadata, None,
        )
    }

    /// Append an event while persisting the verbatim source payload for audit.
    #[allow(clippy::too_many_arguments)]
    pub fn append_event_with_raw(
        &self,
        thread_id: &str,
        run_id: &str,
        event_type: &str,
        category: EventCategory,
        content: Value,
        metadata: Value,
        raw_payload: Option<String>,
    ) -> Result<RunEvent> {
        let mut conn = self.conn.lock();
        let tx = conn
            .transaction()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let current: i64 = tx
            .query_row(
                "SELECT seq FROM run_event_thread_seq WHERE thread_id = ?1",
                params![thread_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?
            .unwrap_or(0);
        let seq = current + 1;
        tx.execute(
            "INSERT INTO run_event_thread_seq (thread_id, seq) VALUES (?1, ?2)
             ON CONFLICT(thread_id) DO UPDATE SET seq = excluded.seq",
            params![thread_id, seq],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let created_at = now_rfc3339();
        let content_json = content.to_string();
        let metadata = if metadata.is_null() {
            serde_json::json!({})
        } else {
            metadata
        };
        let metadata_json = metadata.to_string();
        let raw_json = raw_payload
            .filter(|raw| !raw.trim().is_empty())
            .unwrap_or_else(|| {
                serde_json::json!({
                    "event_type": event_type,
                    "category": category.as_str(),
                    "content": content,
                    "metadata": metadata,
                })
                .to_string()
            });
        tx.execute(
            "INSERT INTO run_events (thread_id, run_id, seq, event_type, category, content_json, metadata_json, raw_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                thread_id,
                run_id,
                seq,
                event_type,
                category.as_str(),
                content_json,
                metadata_json,
                raw_json,
                created_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(RunEvent {
            thread_id: thread_id.to_string(),
            run_id: run_id.to_string(),
            seq,
            event_type: event_type.to_string(),
            category,
            content,
            metadata,
            created_at,
            raw_json: Some(raw_json),
        })
    }

    pub fn list_events(
        &self,
        thread_id: &str,
        run_id: Option<&str>,
        after_seq: i64,
        limit: usize,
    ) -> Result<Vec<RunEvent>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT thread_id, run_id, seq, event_type, category, content_json, metadata_json, created_at, raw_json
                 FROM run_events
                 WHERE thread_id = ?1 AND seq > ?2 AND (?3 IS NULL OR run_id = ?3)
                 ORDER BY seq ASC LIMIT ?4",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![thread_id, after_seq, run_id, limit as i64], |row| {
                let category_str: String = row.get(4)?;
                let content_str: String = row.get(5)?;
                let metadata_str: String = row.get(6)?;
                let created_at: String = row.get(7)?;
                let raw_str: String = row.get(8)?;
                let raw_json = if raw_str.trim().is_empty() || raw_str == "{}" {
                    None
                } else {
                    Some(raw_str)
                };
                Ok(RunEvent {
                    thread_id: row.get(0)?,
                    run_id: row.get(1)?,
                    seq: row.get(2)?,
                    event_type: row.get(3)?,
                    category: parse_category(&category_str),
                    content: serde_json::from_str(&content_str).unwrap_or(Value::Null),
                    metadata: serde_json::from_str(&metadata_str).unwrap_or(Value::Null),
                    created_at,
                    raw_json,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// List every persisted event for a thread, newest first (for audit/activity).
    pub fn list_thread_events(&self, thread_id: &str) -> Result<Vec<RunEvent>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT thread_id, run_id, seq, event_type, category, content_json, metadata_json, created_at, raw_json
                 FROM run_events
                 WHERE thread_id = ?1
                 ORDER BY created_at DESC, seq DESC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![thread_id], |row| {
                let category_str: String = row.get(4)?;
                let content_str: String = row.get(5)?;
                let metadata_str: String = row.get(6)?;
                let created_at: String = row.get(7)?;
                let raw_str: String = row.get(8)?;
                let raw_json = if raw_str.trim().is_empty() || raw_str == "{}" {
                    None
                } else {
                    Some(raw_str)
                };
                Ok(RunEvent {
                    thread_id: row.get(0)?,
                    run_id: row.get(1)?,
                    seq: row.get(2)?,
                    event_type: row.get(3)?,
                    category: parse_category(&category_str),
                    content: serde_json::from_str(&content_str).unwrap_or(Value::Null),
                    metadata: serde_json::from_str(&metadata_str).unwrap_or(Value::Null),
                    created_at,
                    raw_json,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    // ------------------------- Checkpoints -------------------------

    pub fn save_checkpoint(&self, thread_id: &str, state: Value) -> Result<CheckpointRecord> {
        let conn = self.conn.lock();
        let step: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(step), 0) + 1 FROM checkpoints WHERE thread_id = ?1",
                params![thread_id],
                |row| row.get(0),
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let record = CheckpointRecord {
            thread_id: thread_id.to_string(),
            checkpoint_id: new_id("cp"),
            step,
            state,
            created_at: now_rfc3339(),
        };
        conn.execute(
            "INSERT INTO checkpoints (thread_id, checkpoint_id, step, state_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                record.thread_id,
                record.checkpoint_id,
                record.step,
                record.state.to_string(),
                record.created_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn latest_checkpoint(&self, thread_id: &str) -> Result<Option<CheckpointRecord>> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT thread_id, checkpoint_id, step, state_json, created_at
                 FROM checkpoints WHERE thread_id = ?1 ORDER BY step DESC, created_at DESC LIMIT 1",
                params![thread_id],
                row_to_checkpoint,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(row)
    }

    pub fn list_checkpoints(
        &self,
        thread_id: &str,
        limit: usize,
        before: Option<&str>,
    ) -> Result<Vec<CheckpointRecord>> {
        let conn = self.conn.lock();
        let before_step: Option<i64> = match before {
            Some(id) => conn
                .query_row(
                    "SELECT step FROM checkpoints WHERE thread_id = ?1 AND checkpoint_id = ?2",
                    params![thread_id, id],
                    |row| row.get(0),
                )
                .optional()
                .ok()
                .flatten(),
            None => None,
        };
        let mut stmt = conn
            .prepare(
                "SELECT thread_id, checkpoint_id, step, state_json, created_at
                 FROM checkpoints WHERE thread_id = ?1 AND (?2 IS NULL OR step <= ?2)
                 ORDER BY step DESC, created_at DESC LIMIT ?3",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(
                params![thread_id, before_step, limit as i64],
                row_to_checkpoint,
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    // ------------------------- Agents -------------------------

    fn validate_agent(kind: &str, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "agent name must not be empty".into(),
            ));
        }
        if !matches!(kind, "managed" | "proxy") {
            return Err(MortenxError::InvalidInput(
                "agent kind must be managed or proxy".into(),
            ));
        }
        Ok(())
    }

    pub fn create_agent(
        &self,
        name: &str,
        description: &str,
        kind: &str,
        config: Value,
    ) -> Result<AgentRecord> {
        let name = name.trim();
        Self::validate_agent(kind, name)?;
        let now = now_rfc3339();
        let record = AgentRecord {
            id: new_id("agent"),
            name: name.to_string(),
            description: description.to_string(),
            kind: kind.to_string(),
            config,
            created_at: now.clone(),
            updated_at: now,
        };
        let config_json = serde_json::to_string(&record.config)
            .map_err(|e| MortenxError::Internal(e.to_string()))?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO agents (id, name, description, kind, config_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                record.id,
                record.name,
                record.description,
                record.kind,
                config_json,
                record.created_at,
                record.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn get_agent(&self, id: &str) -> Result<AgentRecord> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, name, description, kind, config_json, created_at, updated_at
                 FROM agents WHERE id = ?1",
                params![id],
                row_to_agent,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        row.ok_or_else(|| MortenxError::NotFound(format!("agent `{id}`")))
    }

    pub fn list_agents(&self) -> Result<Vec<AgentRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, kind, config_json, created_at, updated_at
                 FROM agents ORDER BY updated_at DESC, created_at DESC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], row_to_agent)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn update_agent(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        kind: Option<&str>,
        config: Option<Value>,
    ) -> Result<AgentRecord> {
        if id == BUILTIN_AGENT_ID {
            return Err(MortenxError::InvalidInput(
                "built-in agent cannot be modified".into(),
            ));
        }
        let existing = self.get_agent(id)?;
        let name = name.map(|s| s.trim().to_string()).unwrap_or(existing.name);
        let kind = kind.map(String::from).unwrap_or(existing.kind);
        Self::validate_agent(&kind, &name)?;
        let description = description
            .map(String::from)
            .unwrap_or(existing.description);
        let config = config.unwrap_or(existing.config);
        let config_json =
            serde_json::to_string(&config).map_err(|e| MortenxError::Internal(e.to_string()))?;
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            conn.execute(
                "UPDATE agents SET name = ?2, description = ?3, kind = ?4, config_json = ?5, updated_at = ?6 WHERE id = ?1",
                params![id, name, description, kind, config_json, now],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        }
        self.get_agent(id)
    }

    pub fn delete_agent(&self, id: &str) -> Result<()> {
        if id == BUILTIN_AGENT_ID {
            return Err(MortenxError::InvalidInput(
                "built-in agent cannot be deleted".into(),
            ));
        }
        let conn = self.conn.lock();
        let changed = conn
            .execute("DELETE FROM agents WHERE id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("agent `{id}`")));
        }
        conn.execute("DELETE FROM agent_skills WHERE agent_id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "DELETE FROM agent_memories WHERE agent_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "DELETE FROM agent_mcp_servers WHERE agent_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "DELETE FROM project_agents WHERE agent_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    // ------------------------- Agent resources -------------------------

    pub fn list_agent_skills(&self, agent_id: &str) -> Result<Vec<AgentSkillRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT agent_id, name, description, body, allowed_tools_json, created_at, updated_at
                 FROM agent_skills WHERE agent_id = ?1 ORDER BY name",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![agent_id], |row| {
                let allowed_json: String = row.get(4)?;
                let allowed_tools = serde_json::from_str(&allowed_json).unwrap_or_default();
                Ok(AgentSkillRecord {
                    agent_id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    body: row.get(3)?,
                    allowed_tools,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn create_agent_skill(
        &self,
        agent_id: &str,
        name: &str,
        description: &str,
        body: &str,
        allowed_tools: &[String],
    ) -> Result<AgentSkillRecord> {
        if self
            .list_agent_skills(agent_id)?
            .iter()
            .any(|s| s.name == name)
        {
            return Err(MortenxError::Conflict(format!(
                "skill `{name}` already exists for agent `{agent_id}`"
            )));
        }
        let now = now_rfc3339();
        let record = AgentSkillRecord {
            agent_id: agent_id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            body: body.to_string(),
            allowed_tools: allowed_tools.to_vec(),
            created_at: now.clone(),
            updated_at: now,
        };
        let tools_json = serde_json::to_string(&record.allowed_tools)
            .map_err(|e| MortenxError::Internal(e.to_string()))?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO agent_skills (agent_id, name, description, body, allowed_tools_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                record.agent_id,
                record.name,
                record.description,
                record.body,
                tools_json,
                record.created_at,
                record.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn delete_agent_skill(&self, agent_id: &str, name: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "DELETE FROM agent_skills WHERE agent_id = ?1 AND name = ?2",
                params![agent_id, name],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("skill `{name}`")));
        }
        Ok(())
    }

    pub fn list_agent_memories(&self, agent_id: &str) -> Result<Vec<AgentMemoryRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, agent_id, content, category, created_at, updated_at
                 FROM agent_memories WHERE agent_id = ?1 ORDER BY updated_at DESC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![agent_id], |row| {
                Ok(AgentMemoryRecord {
                    id: row.get(0)?,
                    agent_id: row.get(1)?,
                    content: row.get(2)?,
                    category: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn add_agent_memory(
        &self,
        agent_id: &str,
        content: &str,
        category: Option<String>,
    ) -> Result<AgentMemoryRecord> {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(MortenxError::InvalidInput(
                "memory content must not be empty".into(),
            ));
        }
        let bounded: String = trimmed.chars().take(1000).collect();
        if let Some(existing) = self
            .list_agent_memories(agent_id)?
            .into_iter()
            .find(|m| m.content == bounded)
        {
            return Ok(existing);
        }
        let now = now_rfc3339();
        let record = AgentMemoryRecord {
            id: new_id("mem"),
            agent_id: agent_id.to_string(),
            content: bounded,
            category: category.filter(|c| !c.trim().is_empty()),
            created_at: now.clone(),
            updated_at: now,
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO agent_memories (id, agent_id, content, category, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                record.id,
                record.agent_id,
                record.content,
                record.category,
                record.created_at,
                record.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn delete_agent_memory(&self, agent_id: &str, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "DELETE FROM agent_memories WHERE agent_id = ?1 AND id = ?2",
                params![agent_id, id],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("memory `{id}`")));
        }
        Ok(())
    }

    pub fn list_agent_mcp_servers(&self, agent_id: &str) -> Result<Vec<AgentMcpRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT agent_id, name, command, args_json, env_json, enabled, created_at, updated_at
                 FROM agent_mcp_servers WHERE agent_id = ?1 ORDER BY name",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![agent_id], |row| {
                let args_json: String = row.get(3)?;
                let env_json: String = row.get(4)?;
                Ok(AgentMcpRecord {
                    agent_id: row.get(0)?,
                    name: row.get(1)?,
                    command: row.get(2)?,
                    args: serde_json::from_str(&args_json).unwrap_or_default(),
                    env: serde_json::from_str(&env_json).unwrap_or_default(),
                    enabled: row.get::<_, i64>(5)? != 0,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_agent_mcp_server(
        &self,
        agent_id: &str,
        name: &str,
        command: &str,
        args: &[String],
        env: &HashMap<String, String>,
        enabled: bool,
    ) -> Result<AgentMcpRecord> {
        let now = now_rfc3339();
        let args_json =
            serde_json::to_string(args).map_err(|e| MortenxError::Internal(e.to_string()))?;
        let env_json =
            serde_json::to_string(env).map_err(|e| MortenxError::Internal(e.to_string()))?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO agent_mcp_servers (agent_id, name, command, args_json, env_json, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT(agent_id, name) DO UPDATE SET
                command = excluded.command,
                args_json = excluded.args_json,
                env_json = excluded.env_json,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
            params![
                agent_id,
                name,
                command,
                args_json,
                env_json,
                if enabled { 1_i64 } else { 0_i64 },
                now
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(AgentMcpRecord {
            agent_id: agent_id.to_string(),
            name: name.to_string(),
            command: command.to_string(),
            args: args.to_vec(),
            env: env.clone(),
            enabled,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn delete_agent_mcp_server(&self, agent_id: &str, name: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "DELETE FROM agent_mcp_servers WHERE agent_id = ?1 AND name = ?2",
                params![agent_id, name],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!(
                "mcp server `{name}` for agent `{agent_id}`"
            )));
        }
        Ok(())
    }

    // ------------------------- Projects -------------------------

    pub fn create_project(
        &self,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<Project> {
        let name = name.trim();
        if name.is_empty() {
            return Err(MortenxError::InvalidInput(
                "project name must not be empty".into(),
            ));
        }
        let now = now_rfc3339();
        let project = Project {
            id: new_id("proj"),
            name: name.to_string(),
            description: description.to_string(),
            instructions: instructions.to_string(),
            status: "active".into(),
            created_at: now.clone(),
            updated_at: now,
            trashed_at: None,
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO projects (id, name, description, instructions, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                project.id,
                project.name,
                project.description,
                project.instructions,
                project.status,
                project.created_at,
                project.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "INSERT OR IGNORE INTO project_agents (project_id, agent_id, created_at)
             VALUES (?1, ?2, ?3)",
            params![project.id, BUILTIN_AGENT_ID, project.created_at],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(project)
    }

    pub fn get_project(&self, id: &str) -> Result<Project> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, name, description, instructions, status, created_at, updated_at, trashed_at
                 FROM projects WHERE id = ?1",
                params![id],
                row_to_project,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        row.ok_or_else(|| MortenxError::NotFound(format!("project `{id}`")))
    }

    pub fn list_projects(
        &self,
        include_archived: bool,
        include_trashed: bool,
    ) -> Result<Vec<Project>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, instructions, status, created_at, updated_at, trashed_at
                 FROM projects
                 WHERE (?1 = 1 OR status = 'active')
                   AND (?2 = 1 OR trashed_at IS NULL)
                 ORDER BY updated_at DESC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![include_archived, include_trashed], row_to_project)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn update_project(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        instructions: Option<&str>,
    ) -> Result<Project> {
        let existing = self.get_project(id)?;
        if existing.trashed_at.is_some() {
            return Err(MortenxError::NotFound(format!("project `{id}`")));
        }
        let name = name.map(|s| s.trim().to_string()).unwrap_or(existing.name);
        if name.is_empty() {
            return Err(MortenxError::InvalidInput(
                "project name must not be empty".into(),
            ));
        }
        let description = description
            .map(String::from)
            .unwrap_or(existing.description);
        let instructions = instructions
            .map(String::from)
            .unwrap_or(existing.instructions);
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            conn.execute(
                "UPDATE projects SET name = ?2, description = ?3, instructions = ?4, updated_at = ?5 WHERE id = ?1",
                params![id, name, description, instructions, now],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        }
        self.get_project(id)
    }

    pub fn set_project_status(&self, id: &str, status: &str) -> Result<Project> {
        if !matches!(status, "active" | "archived") {
            return Err(MortenxError::InvalidInput(
                "status must be active or archived".into(),
            ));
        }
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            let changed = conn
                .execute(
                    "UPDATE projects SET status = ?2, updated_at = ?3 WHERE id = ?1 AND trashed_at IS NULL",
                    params![id, status, now],
                )
                .map_err(|e| MortenxError::Storage(e.to_string()))?;
            if changed == 0 {
                return Err(MortenxError::NotFound(format!("project `{id}`")));
            }
        }
        self.get_project(id)
    }

    /// Soft-delete (move to trash) a project.
    pub fn trash_project(&self, id: &str) -> Result<Project> {
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            let changed = conn
                .execute(
                    "UPDATE projects SET trashed_at = ?2, status = 'active', updated_at = ?2
                     WHERE id = ?1 AND trashed_at IS NULL",
                    params![id, now],
                )
                .map_err(|e| MortenxError::Storage(e.to_string()))?;
            if changed == 0 {
                return Err(MortenxError::NotFound(format!("project `{id}`")));
            }
        }
        self.get_project(id)
    }

    pub fn restore_project(&self, id: &str) -> Result<Project> {
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            let changed = conn
                .execute(
                    "UPDATE projects SET trashed_at = NULL, updated_at = ?2 WHERE id = ?1 AND trashed_at IS NOT NULL",
                    params![id, now],
                )
                .map_err(|e| MortenxError::Storage(e.to_string()))?;
            if changed == 0 {
                return Err(MortenxError::NotFound(format!("trashed project `{id}`")));
            }
        }
        self.get_project(id)
    }

    pub fn purge_project(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "DELETE FROM projects WHERE id = ?1 AND trashed_at IS NOT NULL",
                params![id],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("trashed project `{id}`")));
        }
        conn.execute(
            "DELETE FROM project_documents WHERE project_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "DELETE FROM project_uploads WHERE project_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "DELETE FROM project_agents WHERE project_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        conn.execute(
            "UPDATE threads SET project_id = NULL WHERE project_id = ?1",
            params![id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    /// List threads assigned to a project (most recently updated first).
    pub fn list_project_threads(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<ThreadRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, metadata_json, project_id, created_at, updated_at, deleted_at
                 FROM threads
                 WHERE project_id = ?1 AND deleted_at IS NULL
                 ORDER BY updated_at DESC, created_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![project_id, limit as i64], row_to_thread)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_project_agents(&self, project_id: &str) -> Result<Vec<AgentRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT a.id, a.name, a.description, a.kind, a.config_json, a.created_at, a.updated_at
                 FROM agents a
                 JOIN project_agents pa ON pa.agent_id = a.id
                 WHERE pa.project_id = ?1
                 ORDER BY pa.created_at ASC, a.name ASC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![project_id], row_to_agent)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn add_project_agent(&self, project_id: &str, agent_id: &str) -> Result<()> {
        let _ = self.get_project(project_id)?;
        let _ = self.get_agent(agent_id)?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR IGNORE INTO project_agents (project_id, agent_id, created_at)
             VALUES (?1, ?2, ?3)",
            params![project_id, agent_id, now_rfc3339()],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn remove_project_agent(&self, project_id: &str, agent_id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "DELETE FROM project_agents WHERE project_id = ?1 AND agent_id = ?2",
                params![project_id, agent_id],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!(
                "agent `{agent_id}` in project `{project_id}`"
            )));
        }
        Ok(())
    }

    // ------------------------- Project documents -------------------------

    pub fn add_project_document(
        &self,
        project_id: &str,
        name: &str,
        content: &str,
    ) -> Result<ProjectDocument> {
        let project = self.get_project(project_id)?;
        if project.trashed_at.is_some() {
            return Err(MortenxError::NotFound(format!("project `{project_id}`")));
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(MortenxError::InvalidInput(
                "document name must not be empty".into(),
            ));
        }
        let now = now_rfc3339();
        let summary: Option<String> = {
            let first_line = content
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            if first_line.is_empty() {
                None
            } else {
                Some(first_line.chars().take(120).collect())
            }
        };
        let doc = ProjectDocument {
            id: new_id("doc"),
            project_id: project_id.to_string(),
            name: name.to_string(),
            content: content.to_string(),
            summary,
            created_at: now.clone(),
            updated_at: now,
            trashed_at: None,
            trash_origin: None,
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO project_documents (id, project_id, name, content, summary, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                doc.id,
                doc.project_id,
                doc.name,
                doc.content,
                doc.summary,
                doc.created_at,
                doc.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(doc)
    }

    pub fn get_project_document(&self, id: &str) -> Result<ProjectDocument> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, project_id, name, content, summary, created_at, updated_at, trashed_at, trash_origin
                 FROM project_documents WHERE id = ?1 AND trashed_at IS NULL",
                params![id],
                row_to_document,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        row.ok_or_else(|| MortenxError::NotFound(format!("document `{id}`")))
    }

    pub fn list_project_documents(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<ProjectDocument>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, name, content, summary, created_at, updated_at, trashed_at, trash_origin
                 FROM project_documents WHERE project_id = ?1 AND trashed_at IS NULL
                 ORDER BY created_at ASC LIMIT ?2",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![project_id, limit as i64], row_to_document)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn trash_project_document(&self, id: &str) -> Result<ProjectDocument> {
        let doc = self.get_project_document(id)?;
        let now = now_rfc3339();
        let origin =
            serde_json::json!({"project_id": doc.project_id, "name": doc.name}).to_string();
        {
            let conn = self.conn.lock();
            conn.execute(
                "UPDATE project_documents SET trashed_at = ?2, trash_origin = ?3, updated_at = ?2 WHERE id = ?1",
                params![id, now, origin],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        }
        Ok(ProjectDocument {
            trashed_at: Some(now),
            trash_origin: Some(origin),
            ..doc
        })
    }

    pub fn trashed_documents(&self) -> Result<Vec<ProjectDocument>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, name, content, summary, created_at, updated_at, trashed_at, trash_origin
                 FROM project_documents WHERE trashed_at IS NOT NULL ORDER BY trashed_at DESC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], row_to_document)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn restore_project_document(&self, id: &str) -> Result<ProjectDocument> {
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            let changed = conn
                .execute(
                    "UPDATE project_documents SET trashed_at = NULL, trash_origin = NULL, updated_at = ?2
                     WHERE id = ?1 AND trashed_at IS NOT NULL",
                    params![id, now],
                )
                .map_err(|e| MortenxError::Storage(e.to_string()))?;
            if changed == 0 {
                return Err(MortenxError::NotFound(format!("trashed document `{id}`")));
            }
        }
        self.get_project_document(id)
    }

    pub fn purge_project_document(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "DELETE FROM project_documents WHERE id = ?1 AND trashed_at IS NOT NULL",
                params![id],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("trashed document `{id}`")));
        }
        Ok(())
    }

    // ------------------------- Uploads -------------------------

    pub fn add_upload(
        &self,
        thread_id: &str,
        name: &str,
        stored_path: &str,
        size: i64,
    ) -> Result<UploadRecord> {
        let record = UploadRecord {
            id: new_id("upl"),
            thread_id: thread_id.to_string(),
            name: name.to_string(),
            stored_path: stored_path.to_string(),
            size,
            created_at: now_rfc3339(),
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO uploads (id, thread_id, name, stored_path, size, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![record.id, record.thread_id, record.name, record.stored_path, record.size, record.created_at],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn list_uploads(&self, thread_id: &str) -> Result<Vec<UploadRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, thread_id, name, stored_path, size, created_at FROM uploads
                 WHERE thread_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![thread_id], |row| {
                Ok(UploadRecord {
                    id: row.get(0)?,
                    thread_id: row.get(1)?,
                    name: row.get(2)?,
                    stored_path: row.get(3)?,
                    size: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Aggregate workspace statistics for dashboards and CLI reporting.
    pub fn stats(&self) -> Result<Value> {
        let conn = self.conn.lock();
        let scalar = |sql: &str| -> Result<i64> {
            conn.query_row(sql, [], |row| row.get(0))
                .map_err(|e| MortenxError::Storage(e.to_string()))
        };
        let threads = scalar("SELECT COUNT(*) FROM threads WHERE deleted_at IS NULL")?;
        let events = scalar("SELECT COUNT(*) FROM run_events")?;
        let checkpoints = scalar("SELECT COUNT(*) FROM checkpoints")?;
        let active_projects = scalar(
            "SELECT COUNT(*) FROM projects WHERE trashed_at IS NULL AND status != 'archived'",
        )?;
        let archived_projects = scalar(
            "SELECT COUNT(*) FROM projects WHERE trashed_at IS NULL AND status = 'archived'",
        )?;
        let trashed_projects =
            scalar("SELECT COUNT(*) FROM projects WHERE trashed_at IS NOT NULL")?;
        let scheduled_total = scalar("SELECT COUNT(*) FROM scheduled_tasks")?;
        let scheduled_enabled = scalar("SELECT COUNT(*) FROM scheduled_tasks WHERE enabled = 1")?;

        let mut stmt = conn
            .prepare("SELECT status, model_name, output_json FROM runs")
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut by_status: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        let mut runs_total = 0i64;
        let mut input_tokens = 0u64;
        let mut output_tokens = 0u64;
        let mut total_tokens = 0u64;
        let mut models: std::collections::BTreeMap<String, (i64, u64, u64, u64)> =
            std::collections::BTreeMap::new();
        for row in rows {
            let (status, model_name, output_json) =
                row.map_err(|e| MortenxError::Storage(e.to_string()))?;
            runs_total += 1;
            *by_status.entry(status).or_insert(0) += 1;
            let usage = output_json
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
                .and_then(|v| v.get("usage").cloned())
                .unwrap_or(Value::Null);
            let input = usage
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let output = usage
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let total = usage
                .get("total_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(input + output);
            input_tokens += input;
            output_tokens += output;
            total_tokens += total;
            let entry = models
                .entry(model_name.unwrap_or_else(|| "(unknown)".into()))
                .or_insert((0, 0, 0, 0));
            entry.0 += 1;
            entry.1 += input;
            entry.2 += output;
            entry.3 += total;
        }
        let model_list: Vec<Value> = models
            .into_iter()
            .map(|(name, (runs, input, output, total))| {
                serde_json::json!({
                    "model_name": name,
                    "runs": runs,
                    "input_tokens": input,
                    "output_tokens": output,
                    "total_tokens": total,
                })
            })
            .collect();
        Ok(serde_json::json!({
            "threads": threads,
            "runs": {
                "total": runs_total,
                "by_status": by_status,
                "active": by_status.get("pending").copied().unwrap_or(0)
                    + by_status.get("running").copied().unwrap_or(0),
            },
            "tokens": {
                "input": input_tokens,
                "output": output_tokens,
                "total": total_tokens,
            },
            "models": model_list,
            "events": events,
            "checkpoints": checkpoints,
            "projects": {
                "active": active_projects,
                "archived": archived_projects,
                "trashed": trashed_projects,
            },
            "scheduled_tasks": {
                "total": scheduled_total,
                "enabled": scheduled_enabled,
            },
        }))
    }

    // ------------------------- Project uploads -------------------------

    pub fn add_project_upload(
        &self,
        project_id: &str,
        name: &str,
        stored_path: &str,
        size: i64,
    ) -> Result<ProjectUpload> {
        let project = self.get_project(project_id)?;
        if project.trashed_at.is_some() {
            return Err(MortenxError::NotFound(format!("project `{project_id}`")));
        }
        let record = ProjectUpload {
            id: new_id("pupl"),
            project_id: project_id.to_string(),
            name: name.to_string(),
            stored_path: stored_path.to_string(),
            size,
            created_at: now_rfc3339(),
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO project_uploads (id, project_id, name, stored_path, size, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                record.id,
                record.project_id,
                record.name,
                record.stored_path,
                record.size,
                record.created_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    pub fn list_project_uploads(&self, project_id: &str) -> Result<Vec<ProjectUpload>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, name, stored_path, size, created_at FROM project_uploads
                 WHERE project_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok(ProjectUpload {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    name: row.get(2)?,
                    stored_path: row.get(3)?,
                    size: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_project_upload(&self, project_id: &str, upload_id: &str) -> Result<ProjectUpload> {
        self.list_project_uploads(project_id)?
            .into_iter()
            .find(|u| u.id == upload_id)
            .ok_or_else(|| MortenxError::NotFound(format!("project upload `{upload_id}`")))
    }

    pub fn delete_project_upload(
        &self,
        project_id: &str,
        upload_id: &str,
    ) -> Result<ProjectUpload> {
        let record = self.get_project_upload(project_id, upload_id)?;
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM project_uploads WHERE id = ?1 AND project_id = ?2",
            params![upload_id, project_id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(record)
    }

    // ------------------------- Scheduled tasks -------------------------

    pub fn create_scheduled_task(&self, input: NewScheduledTask) -> Result<ScheduledTask> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(MortenxError::InvalidInput(
                "scheduled task name must not be empty".into(),
            ));
        }
        if input.schedule.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "schedule must not be empty".into(),
            ));
        }
        let now = now_rfc3339();
        let task = ScheduledTask {
            id: new_id("task"),
            name: name.to_string(),
            description: input.description,
            schedule: input.schedule,
            timezone: input.timezone,
            enabled: input.enabled,
            prompt: input.prompt,
            thread_id: input.thread_id,
            model_name: input.model_name,
            next_run_at: input.next_run_at,
            last_run_at: None,
            last_status: None,
            created_at: now.clone(),
            updated_at: now,
        };
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO scheduled_tasks (id, name, description, schedule, timezone, enabled, prompt, thread_id,
                model_name, next_run_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                task.id,
                task.name,
                task.description,
                task.schedule,
                task.timezone,
                task.enabled as i64,
                task.prompt,
                task.thread_id,
                task.model_name,
                task.next_run_at,
                task.created_at,
                task.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(task)
    }

    pub fn get_scheduled_task(&self, id: &str) -> Result<ScheduledTask> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT id, name, description, schedule, timezone, enabled, prompt, thread_id, model_name,
                        next_run_at, last_run_at, last_status, created_at, updated_at
                 FROM scheduled_tasks WHERE id = ?1",
                params![id],
                row_to_scheduled_task,
            )
            .optional()
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        row.ok_or_else(|| MortenxError::NotFound(format!("scheduled task `{id}`")))
    }

    pub fn list_scheduled_tasks(&self) -> Result<Vec<ScheduledTask>> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, schedule, timezone, enabled, prompt, thread_id, model_name,
                        next_run_at, last_run_at, last_status, created_at, updated_at
                 FROM scheduled_tasks ORDER BY created_at DESC",
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], row_to_scheduled_task)
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MortenxError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn update_scheduled_task(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        schedule: Option<&str>,
        enabled: Option<bool>,
        prompt: Option<&str>,
    ) -> Result<ScheduledTask> {
        let existing = self.get_scheduled_task(id)?;
        let name = name.map(|s| s.trim().to_string()).unwrap_or(existing.name);
        if name.is_empty() {
            return Err(MortenxError::InvalidInput(
                "scheduled task name must not be empty".into(),
            ));
        }
        let schedule = schedule.map(String::from).unwrap_or(existing.schedule);
        if schedule.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "schedule must not be empty".into(),
            ));
        }
        let description = description
            .map(String::from)
            .unwrap_or(existing.description);
        let enabled = enabled.unwrap_or(existing.enabled);
        let prompt = prompt.map(String::from).unwrap_or(existing.prompt);
        let now = now_rfc3339();
        {
            let conn = self.conn.lock();
            conn.execute(
                "UPDATE scheduled_tasks SET name = ?2, description = ?3, schedule = ?4, enabled = ?5,
                    prompt = ?6, updated_at = ?7 WHERE id = ?1",
                params![id, name, description, schedule, enabled as i64, prompt, now],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        }
        self.get_scheduled_task(id)
    }

    /// Just set next_run_at (used when initializing interval schedules).
    pub fn set_scheduled_next_run(&self, id: &str, next_run_at: Option<&str>) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "UPDATE scheduled_tasks SET next_run_at = ?2 WHERE id = ?1",
                params![id, next_run_at],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("scheduled task `{id}`")));
        }
        Ok(())
    }

    /// Record a scheduler/manual trigger result without touching the definition.
    pub fn record_scheduled_run(
        &self,
        id: &str,
        last_run_at: &str,
        last_status: &str,
        next_run_at: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute(
                "UPDATE scheduled_tasks SET last_run_at = ?2, last_status = ?3, next_run_at = ?4, updated_at = ?5 WHERE id = ?1",
                params![id, last_run_at, last_status, next_run_at, now_rfc3339()],
            )
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("scheduled task `{id}`")));
        }
        Ok(())
    }

    pub fn delete_scheduled_task(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        let changed = conn
            .execute("DELETE FROM scheduled_tasks WHERE id = ?1", params![id])
            .map_err(|e| MortenxError::Storage(e.to_string()))?;
        if changed == 0 {
            return Err(MortenxError::NotFound(format!("scheduled task `{id}`")));
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl crate::users::UserRepository for SqliteStore {
    async fn insert_user(
        &self,
        user: crate::users::UserRecord,
    ) -> Result<crate::users::UserRecord> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO users (id, username, email, display_name, password_hash, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                user.id,
                user.username,
                user.email,
                user.display_name,
                user.password_hash,
                user.created_at,
                user.updated_at
            ],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(user)
    }

    async fn find_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<crate::users::UserRecord>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT id, username, email, display_name, password_hash, created_at, updated_at
             FROM users WHERE username = ?1",
            params![username],
            row_to_user,
        )
        .optional()
        .map_err(|e| MortenxError::Storage(e.to_string()))
    }

    async fn find_user_by_email(&self, email: &str) -> Result<Option<crate::users::UserRecord>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT id, username, email, display_name, password_hash, created_at, updated_at
             FROM users WHERE email = ?1",
            params![email],
            row_to_user,
        )
        .optional()
        .map_err(|e| MortenxError::Storage(e.to_string()))
    }

    async fn find_user_by_id(&self, id: &str) -> Result<Option<crate::users::UserRecord>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT id, username, email, display_name, password_hash, created_at, updated_at
             FROM users WHERE id = ?1",
            params![id],
            row_to_user,
        )
        .optional()
        .map_err(|e| MortenxError::Storage(e.to_string()))
    }

    async fn insert_session(
        &self,
        token_hash: &str,
        user_id: &str,
        expires_at: &str,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO user_sessions (token_hash, user_id, expires_at, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![token_hash, user_id, expires_at, now_rfc3339()],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    async fn find_session_user(
        &self,
        token_hash: &str,
        now: &str,
    ) -> Result<Option<crate::users::UserRecord>> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT u.id, u.username, u.email, u.display_name, u.password_hash, u.created_at, u.updated_at
             FROM user_sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.expires_at > ?2",
            params![token_hash, now],
            row_to_user,
        )
        .optional()
        .map_err(|e| MortenxError::Storage(e.to_string()))
    }

    async fn delete_session(&self, token_hash: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM user_sessions WHERE token_hash = ?1",
            params![token_hash],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }

    async fn delete_user_sessions(&self, user_id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![user_id],
        )
        .map_err(|e| MortenxError::Storage(e.to_string()))?;
        Ok(())
    }
}

fn row_to_user(row: &rusqlite::Row<'_>) -> rusqlite::Result<crate::users::UserRecord> {
    Ok(crate::users::UserRecord {
        id: row.get(0)?,
        username: row.get(1)?,
        email: row.get(2)?,
        display_name: row.get(3)?,
        password_hash: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn parse_category(s: &str) -> EventCategory {
    match s {
        "message" => EventCategory::Message,
        "trace" => EventCategory::Trace,
        "outputs" => EventCategory::Outputs,
        "error" => EventCategory::Error,
        "middleware" => EventCategory::Middleware,
        "context" => EventCategory::Context,
        "subagent" => EventCategory::Subagent,
        "workspace" => EventCategory::Workspace,
        _ => EventCategory::Custom,
    }
}

fn row_to_thread(row: &rusqlite::Row<'_>) -> rusqlite::Result<ThreadRecord> {
    let metadata_str: String = row.get(2)?;
    Ok(ThreadRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        metadata: serde_json::from_str(&metadata_str).unwrap_or(Value::Null),
        project_id: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        deleted_at: row.get(6)?,
    })
}

fn row_to_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    let status: String = row.get(2)?;
    let input_str: String = row.get(3)?;
    let output_str: Option<String> = row.get(4)?;
    let metadata_str: String = row.get(11)?;
    Ok(RunRecord {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        status: RunStatus::from_str_lossy(&status),
        input: serde_json::from_str(&input_str).unwrap_or(Value::Null),
        output: output_str.and_then(|s| serde_json::from_str(&s).ok()),
        error: row.get(5)?,
        stop_reason: row.get(6)?,
        model_name: row.get(7)?,
        created_at: row.get(8)?,
        started_at: row.get(9)?,
        finished_at: row.get(10)?,
        metadata: serde_json::from_str(&metadata_str).unwrap_or(Value::Null),
        idempotency_key: row.get(12)?,
    })
}

fn row_to_checkpoint(row: &rusqlite::Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    let state_str: String = row.get(3)?;
    Ok(CheckpointRecord {
        thread_id: row.get(0)?,
        checkpoint_id: row.get(1)?,
        step: row.get(2)?,
        state: serde_json::from_str(&state_str).unwrap_or(Value::Null),
        created_at: row.get(4)?,
    })
}

fn row_to_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        instructions: row.get(3)?,
        status: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        trashed_at: row.get(7)?,
    })
}

fn row_to_agent(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRecord> {
    let config_str: String = row.get(4)?;
    Ok(AgentRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        kind: row.get(3)?,
        config: serde_json::from_str(&config_str).unwrap_or(Value::Null),
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn row_to_document(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectDocument> {
    Ok(ProjectDocument {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        content: row.get(3)?,
        summary: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        trashed_at: row.get(7)?,
        trash_origin: row.get(8)?,
    })
}

fn row_to_scheduled_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<ScheduledTask> {
    let enabled: i64 = row.get(5)?;
    Ok(ScheduledTask {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        schedule: row.get(3)?,
        timezone: row.get(4)?,
        enabled: enabled != 0,
        prompt: row.get(6)?,
        thread_id: row.get(7)?,
        model_name: row.get(8)?,
        next_run_at: row.get(9)?,
        last_run_at: row.get(10)?,
        last_status: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_crud_and_search() {
        let store = SqliteStore::open_in_memory().unwrap();
        let t = store
            .create_thread(NewThread {
                title: Some("Hello".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            store.get_thread(&t.id).unwrap().title.as_deref(),
            Some("Hello")
        );
        let t2 = store
            .create_thread(NewThread {
                metadata: serde_json::json!({"k":1}),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(store.list_threads(10, 0, None).unwrap().len(), 2);
        assert_eq!(store.list_threads(10, 0, Some("Hello")).unwrap().len(), 1);
        let updated = store
            .update_thread(&t2.id, Some("Renamed"), None, None)
            .unwrap();
        assert_eq!(updated.title.as_deref(), Some("Renamed"));
        store.delete_thread(&t.id).unwrap();
        assert!(store.get_thread(&t.id).is_err());
        assert_eq!(store.list_threads(10, 0, None).unwrap().len(), 1);
        assert!(store.delete_thread(&t.id).is_err());
    }

    #[test]
    fn runs_idempotency_and_status() {
        let store = SqliteStore::open_in_memory().unwrap();
        let t = store.create_thread(NewThread::default()).unwrap();
        let input = serde_json::json!({"messages":[{"role":"user","content":"hi"}]});
        let r1 = store
            .create_run(
                &t.id,
                &input,
                Some("mock"),
                &serde_json::json!({}),
                Some("key-1"),
            )
            .unwrap();
        let r2 = store
            .create_run(
                &t.id,
                &input,
                Some("mock"),
                &serde_json::json!({}),
                Some("key-1"),
            )
            .unwrap();
        assert_eq!(r1.id, r2.id);
        let conflict = store.create_run(
            &t.id,
            &serde_json::json!({"messages":[]}),
            Some("mock"),
            &serde_json::json!({}),
            Some("key-1"),
        );
        assert!(matches!(conflict, Err(MortenxError::Conflict(_))));
        store.mark_run_running(&r1.id).unwrap();
        let active = store.active_run_for_thread(&t.id).unwrap();
        assert_eq!(active.unwrap().status, RunStatus::Running);
        store
            .finish_run(
                &r1.id,
                RunStatus::Success,
                Some(&serde_json::json!({"ok":true})),
                None,
                None,
            )
            .unwrap();
        let done = store.get_run(&r1.id).unwrap();
        assert_eq!(done.status, RunStatus::Success);
        assert!(done.finished_at.is_some());
        assert!(store.active_run_for_thread(&t.id).unwrap().is_none());
        assert_eq!(store.list_runs(&t.id, 10).unwrap().len(), 1);
    }

    #[test]
    fn events_seq_is_thread_global_and_monotonic() {
        let store = SqliteStore::open_in_memory().unwrap();
        let t = store.create_thread(NewThread::default()).unwrap();
        let e1 = store
            .append_event(
                &t.id,
                "r1",
                "run.start",
                EventCategory::Trace,
                serde_json::json!({}),
                serde_json::json!({}),
            )
            .unwrap();
        let e2 = store
            .append_event(
                &t.id,
                "r1",
                "message.assistant",
                EventCategory::Message,
                serde_json::json!({"x":1}),
                serde_json::json!({}),
            )
            .unwrap();
        let e3 = store
            .append_event(
                &t.id,
                "r2",
                "run.start",
                EventCategory::Trace,
                serde_json::json!({}),
                serde_json::json!({}),
            )
            .unwrap();
        assert_eq!((e1.seq, e2.seq, e3.seq), (1, 2, 3));
        let all = store.list_events(&t.id, None, 0, 100).unwrap();
        assert_eq!(all.len(), 3);
        let only_r1 = store.list_events(&t.id, Some("r1"), 0, 100).unwrap();
        assert_eq!(only_r1.len(), 2);
        let after = store.list_events(&t.id, None, 1, 100).unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].seq, 2);
    }

    #[test]
    fn thread_events_preserve_raw_payload_and_desc_order() {
        let store = SqliteStore::open_in_memory().unwrap();
        let t = store.create_thread(NewThread::default()).unwrap();
        let raw = r#"{"kind":"custom","name":"tool_start","data":{"name":"read_file"}}"#;
        let first = store
            .append_event_with_raw(
                &t.id,
                "r1",
                "custom.tool_start",
                EventCategory::Middleware,
                serde_json::json!({"name": "tool_start", "data": {"name": "read_file"}}),
                serde_json::json!({}),
                Some(raw.to_string()),
            )
            .unwrap();
        assert_eq!(first.raw_json.as_deref(), Some(raw));
        let second = store
            .append_event(
                &t.id,
                "r1",
                "run.end",
                EventCategory::Trace,
                serde_json::json!({"status": "success"}),
                serde_json::json!({}),
            )
            .unwrap();
        assert!(second.raw_json.as_deref().unwrap().contains("run.end"));
        let all = store.list_thread_events(&t.id).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].seq, second.seq);
        assert_eq!(all[1].seq, first.seq);
        assert_eq!(all[1].raw_json.as_deref(), Some(raw));
        let asc = store.list_events(&t.id, None, 0, 100).unwrap();
        assert_eq!(asc.len(), 2);
        assert_eq!(asc[0].raw_json.as_deref(), Some(raw));
    }

    #[test]
    fn checkpoints_order_and_latest() {
        let store = SqliteStore::open_in_memory().unwrap();
        let t = store.create_thread(NewThread::default()).unwrap();
        assert!(store.latest_checkpoint(&t.id).unwrap().is_none());
        let c1 = store
            .save_checkpoint(&t.id, serde_json::json!({"messages":[1]}))
            .unwrap();
        let c2 = store
            .save_checkpoint(&t.id, serde_json::json!({"messages":[1,2]}))
            .unwrap();
        assert_eq!(c1.step, 1);
        assert_eq!(c2.step, 2);
        let latest = store.latest_checkpoint(&t.id).unwrap().unwrap();
        assert_eq!(latest.step, 2);
        let history = store.list_checkpoints(&t.id, 10, None).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].step, 2);
        let older = store
            .list_checkpoints(&t.id, 10, Some(&c2.checkpoint_id))
            .unwrap();
        assert_eq!(older.len(), 2);
    }

    #[test]
    fn projects_documents_trash_flow() {
        let store = SqliteStore::open_in_memory().unwrap();
        let p = store.create_project("Research", "desc", "rules").unwrap();
        assert_eq!(store.list_projects(false, false).unwrap().len(), 1);
        let project_agents = store.list_project_agents(&p.id).unwrap();
        assert_eq!(project_agents.len(), 1);
        assert_eq!(project_agents[0].id, BUILTIN_AGENT_ID);
        let custom_agent = store
            .create_agent("Helper", "test", "managed", serde_json::json!({}))
            .unwrap();
        store.add_project_agent(&p.id, &custom_agent.id).unwrap();
        assert_eq!(store.list_project_agents(&p.id).unwrap().len(), 2);
        store.remove_project_agent(&p.id, &custom_agent.id).unwrap();
        assert_eq!(store.list_project_agents(&p.id).unwrap().len(), 1);
        let archived = store.set_project_status(&p.id, "archived").unwrap();
        assert_eq!(archived.status, "archived");
        assert!(store.list_projects(false, false).unwrap().is_empty());
        assert_eq!(store.list_projects(true, false).unwrap().len(), 1);
        let doc = store
            .add_project_document(&p.id, "notes.md", "first line\nsecond")
            .unwrap();
        assert_eq!(doc.summary.as_deref(), Some("first line"));
        assert_eq!(store.list_project_documents(&p.id, 10).unwrap().len(), 1);
        let trashed = store.trash_project_document(&doc.id).unwrap();
        assert!(trashed.trashed_at.is_some());
        assert!(store.list_project_documents(&p.id, 10).unwrap().is_empty());
        assert_eq!(store.trashed_documents().unwrap().len(), 1);
        store.restore_project_document(&doc.id).unwrap();
        assert_eq!(store.list_project_documents(&p.id, 10).unwrap().len(), 1);
        store.trash_project_document(&doc.id).unwrap();
        store.purge_project_document(&doc.id).unwrap();
        assert!(store.get_project_document(&doc.id).is_err());
        store.trash_project(&p.id).unwrap();
        assert_eq!(store.list_projects(true, true).unwrap().len(), 1);
        store.restore_project(&p.id).unwrap();
        assert!(store.get_project(&p.id).unwrap().trashed_at.is_none());
        store.trash_project(&p.id).unwrap();
        store.purge_project(&p.id).unwrap();
        assert!(store.get_project(&p.id).is_err());
    }

    #[test]
    fn agents_crud_roundtrip() {
        let store = SqliteStore::open_in_memory().unwrap();
        let managed = store
            .create_agent(
                "Local Helper",
                "Managed agent",
                "managed",
                serde_json::json!({"model": "mock", "max_turns": 20}),
            )
            .unwrap();
        let proxy = store
            .create_agent(
                "Remote Reviewer",
                "Proxy agent",
                "proxy",
                serde_json::json!({"endpoint": "https://example.com/agent"}),
            )
            .unwrap();
        // Built-in default agent is seeded automatically.
        assert_eq!(store.list_agents().unwrap().len(), 3);
        assert!(store.get_agent(BUILTIN_AGENT_ID).is_ok());
        assert!(store.delete_agent(BUILTIN_AGENT_ID).is_err());
        assert!(store
            .update_agent(BUILTIN_AGENT_ID, Some("x"), None, None, None)
            .is_err());
        assert_eq!(store.get_agent(&managed.id).unwrap().kind, "managed");
        let updated = store
            .update_agent(
                &proxy.id,
                Some("Remote Reviewer v2"),
                Some("Updated proxy"),
                Some("proxy"),
                Some(serde_json::json!({"endpoint": "https://example.com/v2"})),
            )
            .unwrap();
        assert_eq!(updated.name, "Remote Reviewer v2");
        assert_eq!(updated.config["endpoint"], "https://example.com/v2");
        assert!(store
            .create_agent("Bad", "", "unknown", serde_json::json!({}))
            .is_err());
        assert!(store
            .create_agent("", "", "managed", serde_json::json!({}))
            .is_err());
        store.delete_agent(&managed.id).unwrap();
        assert!(store.get_agent(&managed.id).is_err());
        assert_eq!(store.list_agents().unwrap().len(), 2);
        assert!(store.delete_agent(&managed.id).is_err());
    }

    #[test]
    fn agent_resources_are_isolated_per_agent() {
        let store = SqliteStore::open_in_memory().unwrap();
        let a = store
            .create_agent("Alpha", "", "managed", serde_json::json!({}))
            .unwrap();
        let b = store
            .create_agent("Beta", "", "managed", serde_json::json!({}))
            .unwrap();

        store
            .create_agent_skill(&a.id, "alpha-skill", "a", "body a", &[])
            .unwrap();
        store
            .create_agent_skill(&b.id, "beta-skill", "b", "body b", &[])
            .unwrap();
        assert_eq!(store.list_agent_skills(&a.id).unwrap().len(), 1);
        assert_eq!(
            store.list_agent_skills(&a.id).unwrap()[0].name,
            "alpha-skill"
        );
        assert_eq!(
            store.list_agent_skills(&b.id).unwrap()[0].name,
            "beta-skill"
        );
        assert!(store.delete_agent_skill(&a.id, "beta-skill").is_err());
        store.delete_agent_skill(&a.id, "alpha-skill").unwrap();
        assert!(store.list_agent_skills(&a.id).unwrap().is_empty());

        let mem_a = store
            .add_agent_memory(&a.id, "alpha memory", Some("pref".into()))
            .unwrap();
        store.add_agent_memory(&b.id, "beta memory", None).unwrap();
        assert_eq!(store.list_agent_memories(&a.id).unwrap().len(), 1);
        assert_eq!(store.list_agent_memories(&b.id).unwrap().len(), 1);
        assert!(store.delete_agent_memory(&b.id, &mem_a.id).is_err());
        store.delete_agent_memory(&a.id, &mem_a.id).unwrap();
        assert!(store.list_agent_memories(&a.id).unwrap().is_empty());

        let mut env = HashMap::new();
        env.insert("KEY".to_string(), "value".to_string());
        store
            .save_agent_mcp_server(&a.id, "files", "npx", &["fs".into()], &env, true)
            .unwrap();
        assert_eq!(store.list_agent_mcp_servers(&a.id).unwrap().len(), 1);
        assert!(store.list_agent_mcp_servers(&b.id).unwrap().is_empty());
        assert!(store.delete_agent_mcp_server(&b.id, "files").is_err());
        store.delete_agent_mcp_server(&a.id, "files").unwrap();
        assert!(store.list_agent_mcp_servers(&a.id).unwrap().is_empty());

        store
            .create_agent_skill(&a.id, "cleanup-skill", "", "", &[])
            .unwrap();
        store
            .add_agent_memory(&a.id, "cleanup memory", None)
            .unwrap();
        store
            .save_agent_mcp_server(&a.id, "m", "cmd", &[], &HashMap::new(), true)
            .unwrap();
        store.delete_agent(&a.id).unwrap();
        assert!(store.list_agent_skills(&a.id).unwrap().is_empty());
        assert!(store.list_agent_memories(&a.id).unwrap().is_empty());
        assert!(store.list_agent_mcp_servers(&a.id).unwrap().is_empty());
        assert_eq!(store.list_agent_skills(&b.id).unwrap().len(), 1);
    }

    #[test]
    fn scheduled_task_crud() {
        let store = SqliteStore::open_in_memory().unwrap();
        let task = store
            .create_scheduled_task(NewScheduledTask {
                name: "daily".into(),
                schedule: "0 9 * * *".into(),
                prompt: "summarize".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(store.list_scheduled_tasks().unwrap().len(), 1);
        let updated = store
            .update_scheduled_task(
                &task.id,
                Some("weekly"),
                None,
                Some("0 9 * * 1"),
                Some(false),
                None,
            )
            .unwrap();
        assert_eq!(updated.name, "weekly");
        assert!(!updated.enabled);
        store.delete_scheduled_task(&task.id).unwrap();
        assert!(store.get_scheduled_task(&task.id).is_err());
        assert!(store
            .create_scheduled_task(NewScheduledTask::default())
            .is_err());
    }

    #[test]
    fn stats_aggregates_runs_and_usage() {
        let store = SqliteStore::open_in_memory().unwrap();
        let t = store.create_thread(NewThread::default()).unwrap();
        let run = store
            .create_run(
                &t.id,
                &serde_json::json!({"input":"x"}),
                Some("mock"),
                &serde_json::json!({}),
                None,
            )
            .unwrap();
        store.mark_run_running(&run.id).unwrap();
        store
            .finish_run(
                &run.id,
                RunStatus::Success,
                Some(&serde_json::json!({
                    "usage": {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15}
                })),
                None,
                None,
            )
            .unwrap();
        store
            .create_scheduled_task(NewScheduledTask {
                name: "t".into(),
                schedule: "every 60s".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap();
        let stats = store.stats().unwrap();
        assert_eq!(stats["threads"], 1);
        assert_eq!(stats["runs"]["total"], 1);
        assert_eq!(stats["runs"]["by_status"]["success"], 1);
        assert_eq!(stats["tokens"]["total"], 15);
        assert_eq!(stats["models"][0]["model_name"], "mock");
        assert_eq!(stats["scheduled_tasks"]["total"], 1);
    }
}
