pub mod models;
pub mod runs;
pub mod threads;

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
        .route("/api/info", get(info))
        .route("/api/features", get(features))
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
        .route("/api/threads/{id}/history", post(threads::get_thread_history))
        .route("/api/threads/{id}/goal", get(threads::get_thread_goal))
        .route("/api/threads/{id}/activity", get(threads::get_thread_activity))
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
        .route("/api/runs/{run_id}/messages", get(runs::run_messages_global))
        // LangGraph-compatible aliases
        .route("/api/langgraph/threads", post(threads::create_thread))
        .route("/api/langgraph/threads/search", post(threads::search_threads))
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
            "trash",
            "scheduled-tasks",
            "mcp-stdio",
            "subagents",
        ]
    }))
}
