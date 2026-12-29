pub mod models;

use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::state::AppState;

/// Assemble all `/api/*` routes.
pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/api/models", get(models::list_models))
        .route("/api/models/{name}", get(models::get_model))
        .route("/api/info", get(info))
        .route("/api/features", get(features))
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
