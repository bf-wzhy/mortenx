use axum::extract::{Path, State};
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

/// `GET /api/knowledge-bases`
pub async fn list_knowledge_bases(State(state): State<AppState>) -> Json<Value> {
    let items = state.knowledge_store.list();
    Json(json!({"knowledge_bases": items}))
}

/// `POST /api/knowledge-bases`
pub async fn create_knowledge_base(
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let value = parse_json(&body)?;
    let name = value.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let description = value
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let kb = state.knowledge_store.create(name, description)?;
    Ok(Json(json!(kb)))
}

/// `GET /api/knowledge-bases/{id}`
pub async fn get_knowledge_base(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let kb = state.knowledge_store.get(&id)?;
    let files = state.knowledge_store.list_files(&id);
    Ok(Json(json!({"knowledge_base": kb, "files": files})))
}

/// `DELETE /api/knowledge-bases/{id}`
pub async fn delete_knowledge_base(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.knowledge_store.delete(&id)?;
    Ok(Json(json!({"deleted": true, "id": id})))
}

/// `GET /api/knowledge-bases/{id}/files`
pub async fn list_knowledge_files(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.knowledge_store.get(&id)?;
    let files = state.knowledge_store.list_files(&id);
    Ok(Json(json!({"knowledge_base_id": id, "files": files})))
}

/// `POST /api/knowledge-bases/{id}/files`
pub async fn add_knowledge_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let value = parse_json(&body)?;
    let path = value
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if path.is_empty() {
        return Err(ApiError(MortenxError::InvalidInput(
            "file path is required".into(),
        )));
    }
    let content = value.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let file = state.knowledge_store.add_file(&id, &path, content)?;
    Ok(Json(json!(file)))
}

/// `GET /api/knowledge-bases/{id}/files/{*path}`
pub async fn read_knowledge_file(
    State(state): State<AppState>,
    Path((id, path)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let content = state.knowledge_store.read_file(&id, &path)?;
    Ok(Json(
        json!({"knowledge_base_id": id, "path": path, "content": content}),
    ))
}

/// `DELETE /api/knowledge-bases/{id}/files/{*path}`
pub async fn delete_knowledge_file(
    State(state): State<AppState>,
    Path((id, path)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.knowledge_store.delete_file(&id, &path)?;
    Ok(Json(json!({"deleted": true, "path": path})))
}
