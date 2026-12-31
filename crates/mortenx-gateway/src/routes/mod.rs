pub mod agents;
pub mod artifacts;
pub mod auth;
pub mod knowledge;
pub mod memory;
pub mod models;
pub mod projects;
pub mod runs;
pub mod scheduled;
pub mod skills;
pub mod threads;
pub mod uploads;

use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::state::AppState;

/// Assemble all `/api/*` routes (including LangGraph-compatible aliases).
pub fn api_router() -> Router<AppState> {
    Router::new()
        // Platform / models
        .route("/api/models", get(models::list_models))
        .route("/api/models/{name}", get(models::get_model))
        .route("/api/search", get(search))
        .route("/api/stats", get(stats))
        .route("/api/info", get(info))
        .route("/api/features", get(features))
        // Auth / users
        .route("/api/auth/register", post(auth::register))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/logout", post(auth::logout))
        // Agents (managed / proxy / ACP)
        .route(
            "/api/agents",
            get(agents::list_agents).post(agents::create_agent),
        )
        .route("/api/agents/discover-acp", get(agents::discover_acp))
        .route(
            "/api/agents/{id}",
            get(agents::get_agent)
                .patch(agents::update_agent)
                .delete(agents::delete_agent),
        )
        .route("/api/agents/{id}/prompt", post(agents::prompt_acp_agent))
        // Threads
        .route("/api/threads", post(threads::create_thread))
        .route("/api/threads/search", post(threads::search_threads))
        .route(
            "/api/threads/{id}",
            get(threads::get_thread)
                .patch(threads::update_thread)
                .delete(threads::delete_thread),
        )
        .route("/api/threads/{id}/state", get(threads::get_thread_state))
        .route(
            "/api/threads/{id}/history",
            post(threads::get_thread_history),
        )
        .route("/api/threads/{id}/fork", post(threads::fork_thread))
        .route(
            "/api/threads/{id}/messages",
            get(threads::list_thread_messages),
        )
        .route("/api/threads/{id}/export", get(threads::export_thread))
        .route("/api/threads/{id}/goal", get(threads::get_thread_goal))
        .route(
            "/api/threads/{id}/activity",
            get(threads::get_thread_activity),
        )
        // Runs (thread-scoped)
        .route(
            "/api/threads/{id}/runs",
            get(runs::list_runs).post(runs::create_run),
        )
        .route("/api/threads/{id}/runs/wait", post(runs::wait_run))
        .route("/api/threads/{id}/runs/stream", post(runs::stream_run))
        .route("/api/threads/{id}/runs/{run_id}", get(runs::get_run))
        .route(
            "/api/threads/{id}/runs/{run_id}/cancel",
            post(runs::cancel_run),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/pause",
            post(runs::pause_run),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/resume",
            post(runs::resume_run),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/approvals",
            get(runs::list_approvals),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/approvals/approve-all",
            post(runs::approve_all_approvals),
        )
        .route(
            "/api/approvals/{approval_id}/resolve",
            post(runs::resolve_approval),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/stream",
            get(runs::join_run_stream).post(runs::join_run_stream),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/join",
            get(runs::join_run).post(runs::join_run_stream),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/events",
            get(runs::list_run_events),
        )
        .route(
            "/api/threads/{id}/runs/{run_id}/messages",
            get(runs::run_messages),
        )
        // Runs (stateless)
        .route("/api/runs/wait", post(runs::stateless_wait))
        .route("/api/runs/stream", post(runs::stateless_stream))
        .route("/api/runs/{run_id}/cancel", post(runs::cancel_run_global))
        .route(
            "/api/runs/{run_id}/messages",
            get(runs::run_messages_global),
        )
        // LangGraph-compatible aliases
        .route("/api/langgraph/threads", post(threads::create_thread))
        .route(
            "/api/langgraph/threads/search",
            post(threads::search_threads),
        )
        .route(
            "/api/langgraph/threads/{id}",
            get(threads::get_thread)
                .patch(threads::update_thread)
                .delete(threads::delete_thread),
        )
        .route(
            "/api/langgraph/threads/{id}/state",
            get(threads::get_thread_state),
        )
        .route(
            "/api/langgraph/threads/{id}/history",
            post(threads::get_thread_history),
        )
        .route(
            "/api/langgraph/threads/{id}/runs",
            get(runs::list_runs).post(runs::create_run),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/wait",
            post(runs::wait_run),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/stream",
            post(runs::stream_run),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/{run_id}",
            get(runs::get_run),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/{run_id}/cancel",
            post(runs::cancel_run),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/{run_id}/stream",
            get(runs::join_run_stream).post(runs::join_run_stream),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/{run_id}/join",
            get(runs::join_run).post(runs::join_run_stream),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/{run_id}/events",
            get(runs::list_run_events),
        )
        .route(
            "/api/langgraph/threads/{id}/runs/{run_id}/messages",
            get(runs::run_messages),
        )
        .route("/api/langgraph/runs/wait", post(runs::stateless_wait))
        .route("/api/langgraph/runs/stream", post(runs::stateless_stream))
        // Resources: uploads & artifacts
        .route(
            "/api/threads/{id}/uploads",
            get(uploads::list_uploads).post(uploads::upload_files),
        )
        .route(
            "/api/threads/{id}/artifacts",
            get(artifacts::list_artifacts),
        )
        .route(
            "/api/threads/{id}/artifacts/{*path}",
            get(artifacts::get_artifact),
        )
        // Knowledge bases
        .route(
            "/api/knowledge-bases",
            get(knowledge::list_knowledge_bases).post(knowledge::create_knowledge_base),
        )
        .route(
            "/api/knowledge-bases/{id}",
            get(knowledge::get_knowledge_base).delete(knowledge::delete_knowledge_base),
        )
        .route(
            "/api/knowledge-bases/{id}/files",
            get(knowledge::list_knowledge_files).post(knowledge::add_knowledge_file),
        )
        .route(
            "/api/knowledge-bases/{id}/files/{*path}",
            get(knowledge::read_knowledge_file).delete(knowledge::delete_knowledge_file),
        )
        // Skills
        .route(
            "/api/skills",
            get(skills::list_skills).post(skills::create_skill),
        )
        .route(
            "/api/skills/{name}",
            get(skills::get_skill)
                .put(skills::update_skill)
                .patch(skills::update_skill)
                .delete(skills::delete_skill),
        )
        .route("/api/skills/{name}/export", get(skills::export_skill))
        // Memory
        .route(
            "/api/memory",
            get(memory::list_memory)
                .post(memory::add_memory)
                .delete(memory::clear_memory),
        )
        .route("/api/memory/search", get(memory::search_memory))
        .route(
            "/api/memory/{id}",
            axum::routing::delete(memory::delete_memory),
        )
        // Projects & documents
        .route(
            "/api/projects",
            get(projects::list_projects).post(projects::create_project),
        )
        .route(
            "/api/projects/{id}",
            get(projects::get_project)
                .patch(projects::update_project)
                .delete(projects::delete_project),
        )
        .route(
            "/api/projects/{id}/archive",
            post(projects::archive_project),
        )
        .route(
            "/api/projects/{id}/restore",
            post(projects::restore_project),
        )
        // Project threads & shared data area
        .route(
            "/api/projects/{id}/threads",
            get(projects::list_project_threads).post(projects::add_project_thread),
        )
        .route(
            "/api/projects/{id}/threads/{thread_id}",
            axum::routing::delete(projects::remove_project_thread),
        )
        .route(
            "/api/projects/{id}/uploads",
            get(projects::list_project_uploads).post(projects::upload_project_files),
        )
        .route(
            "/api/projects/{id}/uploads/{upload_id}",
            axum::routing::delete(projects::delete_project_upload),
        )
        .route(
            "/api/projects/{id}/documents",
            get(projects::list_documents).post(projects::add_document),
        )
        .route(
            "/api/projects/{id}/documents/{doc_id}",
            get(projects::get_document).delete(projects::delete_document),
        )
        // Trash
        .route("/api/trash", get(projects::list_trash))
        .route("/api/trash/purge", post(projects::purge_trash))
        .route(
            "/api/trash/{kind}/{id}/restore",
            post(projects::restore_trash_item),
        )
        .route(
            "/api/trash/{kind}/{id}/purge",
            post(projects::purge_trash_item),
        )
        // Scheduled tasks
        .route(
            "/api/scheduled-tasks",
            get(scheduled::list_tasks).post(scheduled::create_task),
        )
        .route(
            "/api/scheduled-tasks/{id}",
            get(scheduled::get_task)
                .patch(scheduled::update_task)
                .delete(scheduled::delete_task),
        )
        .route(
            "/api/scheduled-tasks/{id}/trigger",
            post(scheduled::trigger_task),
        )
}

async fn stats(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Result<Json<Value>, crate::error::ApiError> {
    Ok(Json(state.store().stats()?))
}

async fn search(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, crate::error::ApiError> {
    let q = query.get("q").cloned().unwrap_or_default();
    let limit = query
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(20);
    let results = mortenx_runtime::search_threads(state.store(), &q, limit)?;
    Ok(Json(json!({
        "query": q.trim(),
        "results": results,
        "total": results.len(),
    })))
}

async fn info(axum::extract::State(state): axum::extract::State<AppState>) -> Json<Value> {
    Json(json!({
        "name": "mortenx",
        "version": env!("CARGO_PKG_VERSION"),
        "default_model": state.config.default_model_name(),
        "agent": state.config.agent.name,
        "tools": {
            "shell_enabled": state.config.tools.shell_enabled,
            "approval_mode": state.config.tools.approval_mode,
        },
        "sandbox": {
            "root": state.config.sandbox.root,
        },
        "storage": state.config.storage.backend,
    }))
}

async fn features() -> Json<Value> {
    Json(json!({
        "features": [
            "threads",
            "runs",
            "sse-streaming",
            "checkpoints",
            "skills",
            "memory",
            "uploads",
            "artifacts",
            "projects",
            "project-shared-data",
            "trash",
            "scheduled-tasks",
            "mcp-stdio",
            "subagents",
        ]
    }))
}
