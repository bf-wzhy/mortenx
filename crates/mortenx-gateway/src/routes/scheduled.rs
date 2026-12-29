use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::Json;
use mortenx_core::MortenxError;
use mortenx_runtime::NewScheduledTask;
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

/// `GET /api/scheduled-tasks`
pub async fn list_tasks(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let tasks = state.store().list_scheduled_tasks()?;
    Ok(Json(json!({"tasks": tasks})))
}

/// `POST /api/scheduled-tasks`
pub async fn create_task(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError(MortenxError::InvalidInput("name is required".into())))?;
    let schedule = body
        .get("schedule")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError(MortenxError::InvalidInput("schedule is required".into())))?;
    let task = state.store().create_scheduled_task(NewScheduledTask {
        name: name.to_string(),
        description: body
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        schedule: schedule.to_string(),
        timezone: body
            .get("timezone")
            .and_then(|v| v.as_str())
            .map(String::from),
        enabled: body
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        prompt: body
            .get("prompt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        thread_id: body
            .get("thread_id")
            .and_then(|v| v.as_str())
            .map(String::from),
        model_name: body
            .get("model_name")
            .and_then(|v| v.as_str())
            .map(String::from),
        next_run_at: body
            .get("next_run_at")
            .and_then(|v| v.as_str())
            .map(String::from),
    })?;
    Ok(Json(json!(task)))
}

/// `GET /api/scheduled-tasks/{id}`
pub async fn get_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!(state.store().get_scheduled_task(&id)?)))
}

/// `PATCH /api/scheduled-tasks/{id}`
pub async fn update_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let task = state.store().update_scheduled_task(
        &id,
        body.get("name").and_then(|v| v.as_str()),
        body.get("description").and_then(|v| v.as_str()),
        body.get("schedule").and_then(|v| v.as_str()),
        body.get("enabled").and_then(|v| v.as_bool()),
        body.get("prompt").and_then(|v| v.as_str()),
    )?;
    Ok(Json(json!(task)))
}

/// `DELETE /api/scheduled-tasks/{id}`
pub async fn delete_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().delete_scheduled_task(&id)?;
    Ok(Json(json!({"deleted": true, "id": id})))
}

/// `POST /api/scheduled-tasks/{id}/trigger` — run the task once immediately.
pub async fn trigger_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (thread_id, run) = state.manager.trigger_scheduled_task(&id)?;
    Ok(Json(json!({
        "task_id": id,
        "thread_id": thread_id,
        "run_id": run.id,
        "status": run.status.as_str()
    })))
}
