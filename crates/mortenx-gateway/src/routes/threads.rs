use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use mortenx_core::MortenxError;
use mortenx_runtime::{NewThread, ThreadRecord};
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

pub fn thread_json(t: &ThreadRecord) -> Value {
    json!({
        "id": t.id,
        "thread_id": t.id,
        "title": t.title,
        "metadata": t.metadata,
        "project_id": t.project_id,
        "created_at": t.created_at,
        "updated_at": t.updated_at,
    })
}

fn optional_project_validation(state: &AppState, project_id: Option<&str>) -> Result<(), ApiError> {
    if let Some(pid) = project_id {
        let project = state.store().get_project(pid)?;
        if project.trashed_at.is_some() {
            return Err(ApiError(MortenxError::NotFound(format!("project `{pid}`"))));
        }
    }
    Ok(())
}

/// `POST /api/threads`
pub async fn create_thread(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let body = parse_json(&body)?;
    let title = body.get("title").and_then(|v| v.as_str()).map(String::from);
    let metadata = body.get("metadata").cloned().unwrap_or_else(|| json!({}));
    if !metadata.is_object() && !metadata.is_null() {
        return Err(ApiError(MortenxError::InvalidInput(
            "metadata must be an object".into(),
        )));
    }
    let project_id = body
        .get("project_id")
        .and_then(|v| v.as_str())
        .map(String::from);
    optional_project_validation(&state, project_id.as_deref())?;
    let thread = state.store().create_thread(NewThread {
        title,
        metadata: if metadata.is_null() {
            json!({})
        } else {
            metadata
        },
        project_id,
    })?;
    Ok((StatusCode::OK, Json(thread_json(&thread))).into_response())
}

/// `POST /api/threads/search`
pub async fn search_threads(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let limit = body
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(1, 100) as usize;
    let offset = body.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let search = body
        .get("search")
        .or_else(|| body.get("query"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());
    let threads = state.store().list_threads(limit, offset, search)?;
    Ok(Json(json!({
        "threads": threads.iter().map(thread_json).collect::<Vec<_>>(),
        "total": threads.len(),
    })))
}

/// `GET /api/threads/{id}`
pub async fn get_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let thread = state.store().get_thread(&id)?;
    Ok(Json(thread_json(&thread)))
}

/// `PATCH /api/threads/{id}`
pub async fn update_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let title = body.get("title").and_then(|v| v.as_str());
    let metadata = body.get("metadata");
    if let Some(m) = metadata {
        if !m.is_object() && !m.is_null() {
            return Err(ApiError(MortenxError::InvalidInput(
                "metadata must be an object".into(),
            )));
        }
    }
    let project_arg: Option<Option<&str>> = match body.get("project_id") {
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.as_str())),
        Some(_) => {
            return Err(ApiError(MortenxError::InvalidInput(
                "project_id must be a string or null".into(),
            )))
        }
        None => None,
    };
    if let Some(Some(pid)) = project_arg {
        let project = state.store().get_project(pid)?;
        if project.trashed_at.is_some() {
            return Err(ApiError(MortenxError::NotFound(format!("project `{pid}`"))));
        }
    }
    let thread = state
        .store()
        .update_thread(&id, title, metadata, project_arg)?;
    Ok(Json(thread_json(&thread)))
}

/// `DELETE /api/threads/{id}`
pub async fn delete_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().delete_thread(&id)?;
    let _ = state.paths.delete_thread_dir(&id);
    Ok(Json(json!({"deleted": true, "thread_id": id})))
}

/// `GET /api/threads/{id}/state`
pub async fn get_thread_state(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&id)?;
    let values = match state.store().latest_checkpoint(&id)? {
        Some(cp) => cp.state,
        None => json!({"messages": [], "title": null}),
    };
    Ok(Json(json!({
        "values": values,
        "next": [],
        "config": {"configurable": {"thread_id": id}},
    })))
}

/// `POST /api/threads/{id}/history`
pub async fn get_thread_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&id)?;
    let body = parse_json(&body)?;
    let limit = body
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .clamp(1, 100) as usize;
    let before = body.get("before").and_then(|v| v.as_str());
    let checkpoints = state.store().list_checkpoints(&id, limit, before)?;
    let items: Vec<Value> = checkpoints
        .iter()
        .map(|cp| {
            json!({
                "thread_id": cp.thread_id,
                "checkpoint_id": cp.checkpoint_id,
                "step": cp.step,
                "created_at": cp.created_at,
                "values": cp.state,
            })
        })
        .collect();
    Ok(Json(
        json!({"checkpoints": items, "history": items.clone()}),
    ))
}

/// `POST /api/threads/{id}/fork` — branch a thread from its latest checkpoint.
pub async fn fork_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let title = body.get("title").and_then(|v| v.as_str());
    let max_messages = match body.get("max_messages") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().ok_or_else(|| {
            ApiError(MortenxError::InvalidInput(
                "max_messages must be a positive integer".into(),
            ))
        })? as usize),
    };
    let (thread, message_count) =
        mortenx_runtime::fork_thread(state.store(), &id, title, max_messages)?;
    Ok(Json(json!({
        "thread": thread_json(&thread),
        "thread_id": thread.id,
        "source_thread_id": id,
        "message_count": message_count,
    })))
}

/// `GET /api/threads/{id}/messages?limit=&offset=`
pub async fn list_thread_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let all = mortenx_runtime::visible_messages(state.store(), &id)?;
    let total = all.len();
    let limit = query
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(50)
        .clamp(1, 200);
    let offset = query
        .get("offset")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let messages: Vec<_> = all.into_iter().skip(offset).take(limit).collect();
    Ok(Json(json!({
        "thread_id": id,
        "messages": messages,
        "total": total,
        "limit": limit,
        "offset": offset,
    })))
}

/// `GET /api/threads/{id}/export?format=json|markdown`
pub async fn export_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let format = query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "json".to_string());
    let exported_at = mortenx_core::now_rfc3339();
    match format.as_str() {
        "json" => {
            let export = mortenx_runtime::build_thread_export(state.store(), &id, &exported_at)?;
            Ok(Json(export).into_response())
        }
        "markdown" | "md" => {
            let markdown =
                mortenx_runtime::export_thread_markdown(state.store(), &id, &exported_at)?;
            Ok((
                StatusCode::OK,
                [
                    (
                        axum::http::header::CONTENT_TYPE,
                        "text/markdown; charset=utf-8",
                    ),
                    (
                        axum::http::header::CONTENT_DISPOSITION,
                        "attachment; filename=\"thread-export.md\"",
                    ),
                ],
                markdown,
            )
                .into_response())
        }
        other => Err(ApiError(MortenxError::InvalidInput(format!(
            "unsupported export format `{other}`; expected `json` or `markdown`"
        )))),
    }
}

/// `GET /api/threads/{id}/goal`
pub async fn get_thread_goal(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&id)?;
    let goal = state
        .store()
        .latest_checkpoint(&id)?
        .and_then(|cp| cp.state.get("goal").cloned())
        .unwrap_or(Value::Null);
    Ok(Json(json!({"thread_id": id, "goal": goal})))
}

/// `GET /api/threads/{id}/activity`
pub async fn get_thread_activity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&id)?;
    let runs = state.store().list_runs(&id, 20)?;
    let last = runs.first().map(crate::routes::runs::run_json);
    let status = runs.first().map(|r| r.status.as_str()).unwrap_or("idle");
    Ok(Json(json!({
        "thread_id": id,
        "run_count": runs.len(),
        "status": status,
        "last_run": last,
    })))
}

/// `GET /api/threads/{id}/uploads` placeholder for resource module (feature 12)
pub async fn thread_exists(state: &AppState, id: &str) -> Result<ThreadRecord, ApiError> {
    Ok(state.store().get_thread(id)?)
}

/// Helper for query params.
pub fn query_get<'a>(query: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    query.get(key).map(|s| s.as_str())
}

/// Accept `Query` import usage in threads to avoid unused warnings in future route merges.
pub async fn _query_probe(Query(_q): Query<HashMap<String, String>>) {}
