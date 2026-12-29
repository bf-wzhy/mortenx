use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

fn parse_bool(v: Option<&String>) -> bool {
    matches!(v.map(|s| s.as_str()), Some("1" | "true" | "yes"))
}

/// `POST /api/projects`
pub async fn create_project(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError(MortenxError::InvalidInput("name is required".into())))?;
    let description = body
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let instructions = body
        .get("instructions")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let project = state
        .store()
        .create_project(name, description, instructions)?;
    Ok(Json(json!(project)))
}

/// `GET /api/projects`
pub async fn list_projects(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let include_archived = parse_bool(query.get("include_archived"));
    let include_trashed = parse_bool(query.get("include_trashed"));
    let projects = state
        .store()
        .list_projects(include_archived, include_trashed)?;
    Ok(Json(json!({"projects": projects})))
}

/// `GET /api/projects/{id}`
pub async fn get_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    Ok(Json(json!(project)))
}

/// `PATCH /api/projects/{id}`
pub async fn update_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let project = state.store().update_project(
        &id,
        body.get("name").and_then(|v| v.as_str()),
        body.get("description").and_then(|v| v.as_str()),
        body.get("instructions").and_then(|v| v.as_str()),
    )?;
    Ok(Json(json!(project)))
}

/// `DELETE /api/projects/{id}` (soft delete to trash)
pub async fn delete_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().trash_project(&id)?;
    Ok(Json(json!({"deleted": true, "project": project})))
}

/// `POST /api/projects/{id}/archive`
pub async fn archive_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().set_project_status(&id, "archived")?;
    Ok(Json(json!(project)))
}

/// `POST /api/projects/{id}/restore`
pub async fn restore_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().set_project_status(&id, "active")?;
    Ok(Json(json!(project)))
}

/// `POST /api/projects/{id}/documents`
pub async fn add_document(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let name = body.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
        ApiError(MortenxError::InvalidInput(
            "document name is required".into(),
        ))
    })?;
    let content = body.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let doc = state.store().add_project_document(&id, name, content)?;
    Ok(Json(json!(doc)))
}

/// `GET /api/projects/{id}/documents`
pub async fn list_documents(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let docs = state.store().list_project_documents(&id, 500)?;
    let summary: Value = docs
        .iter()
        .map(|d| {
            json!({
                "id": d.id,
                "project_id": d.project_id,
                "name": d.name,
                "summary": d.summary,
                "size": d.content.len(),
                "created_at": d.created_at,
                "updated_at": d.updated_at,
            })
        })
        .collect();
    let _ = summary;
    Ok(Json(json!({"documents": docs})))
}

/// `GET /api/projects/{id}/documents/{doc_id}`
pub async fn get_document(
    State(state): State<AppState>,
    Path((project_id, doc_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let doc = state.store().get_project_document(&doc_id)?;
    if doc.project_id != project_id {
        return Err(ApiError(MortenxError::NotFound(format!(
            "document `{doc_id}`"
        ))));
    }
    Ok(Json(json!(doc)))
}

/// `DELETE /api/projects/{id}/documents/{doc_id}` (move to trash)
pub async fn delete_document(
    State(state): State<AppState>,
    Path((project_id, doc_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let doc = state.store().get_project_document(&doc_id)?;
    if doc.project_id != project_id {
        return Err(ApiError(MortenxError::NotFound(format!(
            "document `{doc_id}`"
        ))));
    }
    let trashed = state.store().trash_project_document(&doc_id)?;
    Ok(Json(json!({"deleted": true, "document": trashed})))
}

/// `GET /api/trash`
pub async fn list_trash(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let projects: Vec<_> = state
        .store()
        .list_projects(true, true)?
        .into_iter()
        .filter(|p| p.trashed_at.is_some())
        .collect();
    let documents = state.store().trashed_documents()?;
    Ok(Json(json!({"projects": projects, "documents": documents})))
}

/// `POST /api/trash/purge` — permanently remove all trashed items.
pub async fn purge_trash(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut purged_projects = 0;
    for p in state.store().list_projects(true, true)? {
        if p.trashed_at.is_some() && state.store().purge_project(&p.id).is_ok() {
            purged_projects += 1;
        }
    }
    let mut purged_documents = 0;
    for d in state.store().trashed_documents()? {
        if state.store().purge_project_document(&d.id).is_ok() {
            purged_documents += 1;
        }
    }
    Ok(Json(json!({
        "purged_projects": purged_projects,
        "purged_documents": purged_documents,
    })))
}

/// `POST /api/trash/{kind}/{id}/restore`
pub async fn restore_trash_item(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    match kind.as_str() {
        "projects" | "project" => {
            let p = state.store().restore_project(&id)?;
            Ok(Json(
                json!({"restored": true, "kind": "project", "project": p}),
            ))
        }
        "documents" | "document" => {
            let d = state.store().restore_project_document(&id)?;
            Ok(Json(
                json!({"restored": true, "kind": "document", "document": d}),
            ))
        }
        other => Err(ApiError(MortenxError::InvalidInput(format!(
            "unknown trash kind `{other}`"
        )))),
    }
}

/// `POST /api/trash/{kind}/{id}/purge`
pub async fn purge_trash_item(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    match kind.as_str() {
        "projects" | "project" => state.store().purge_project(&id)?,
        "documents" | "document" => state.store().purge_project_document(&id)?,
        other => {
            return Err(ApiError(MortenxError::InvalidInput(format!(
                "unknown trash kind `{other}`"
            ))))
        }
    }
    Ok(Json(json!({"purged": true, "kind": kind, "id": id})))
}
