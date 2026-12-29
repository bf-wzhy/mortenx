use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

fn memory_store(
    state: &AppState,
) -> Result<&std::sync::Arc<mortenx_harness::MemoryStore>, ApiError> {
    state
        .memory_store
        .as_ref()
        .ok_or_else(|| ApiError(MortenxError::Unavailable("memory is disabled".into())))
}

/// `GET /api/memory`
pub async fn list_memory(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let store = memory_store(&state)?;
    Ok(Json(json!({"memories": store.list()})))
}

/// `POST /api/memory`
pub async fn add_memory(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let store = memory_store(&state)?;
    let body = parse_json(&body)?;
    let content = body
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError(MortenxError::InvalidInput("content is required".into())))?;
    let category = body
        .get("category")
        .and_then(|v| v.as_str())
        .map(String::from);
    let entry = store.add(content, category)?;
    Ok(Json(json!(entry)))
}

/// `GET /api/memory/search?q=...&top_k=...`
pub async fn search_memory(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let store = memory_store(&state)?;
    let q = query
        .get("q")
        .or_else(|| query.get("query"))
        .map(|s| s.as_str())
        .unwrap_or("");
    let top_k = query
        .get("top_k")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(1, 100);
    let hits = store.search(q, top_k);
    Ok(Json(json!({"memories": hits, "query": q})))
}

/// `DELETE /api/memory/{id}`
pub async fn delete_memory(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = memory_store(&state)?;
    store.delete(&id)?;
    Ok(Json(json!({"deleted": true, "id": id})))
}

/// `DELETE /api/memory`
pub async fn clear_memory(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let store = memory_store(&state)?;
    store.clear()?;
    Ok(Json(json!({"cleared": true})))
}
