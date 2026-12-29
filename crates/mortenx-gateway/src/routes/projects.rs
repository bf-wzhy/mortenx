use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Path, Query, Request, State};
use axum::Json;
use mortenx_core::MortenxError;
use mortenx_runtime::{NewThread, ProjectUpload};
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::routes::threads::thread_json;
use crate::routes::uploads::{collect_upload_files, sanitize_filename, unique_name};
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

/// `GET /api/projects/{id}/threads` — conversations assigned to the project.
pub async fn list_project_threads(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let threads = state.store().list_project_threads(&id, 500)?;
    Ok(Json(json!({
        "project_id": id,
        "threads": threads.iter().map(thread_json).collect::<Vec<_>>(),
    })))
}

/// `POST /api/projects/{id}/threads` — assign an existing thread (`thread_id`)
/// or create a new thread in the project (`title`).
pub async fn add_project_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let body = parse_json(&body)?;
    let thread = if let Some(thread_id) = body.get("thread_id").and_then(|v| v.as_str()) {
        state.store().get_thread(thread_id)?;
        state
            .store()
            .update_thread(thread_id, None, None, Some(Some(&id)))?
    } else {
        let title = body.get("title").and_then(|v| v.as_str()).map(String::from);
        let metadata = body.get("metadata").cloned().unwrap_or_else(|| json!({}));
        state.store().create_thread(NewThread {
            title,
            metadata,
            project_id: Some(id.clone()),
        })?
    };
    Ok(Json(json!({
        "project_id": id,
        "thread_id": thread.id,
        "thread": thread_json(&thread),
    })))
}

/// `DELETE /api/projects/{id}/threads/{thread_id}` — remove a thread from the project.
pub async fn remove_project_thread(
    State(state): State<AppState>,
    Path((id, thread_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let existing = state.store().get_thread(&thread_id)?;
    if existing.project_id.as_deref() != Some(id.as_str()) {
        return Err(ApiError(MortenxError::NotFound(format!(
            "thread `{thread_id}` in project `{id}`"
        ))));
    }
    let thread = state
        .store()
        .update_thread(&thread_id, None, None, Some(None))?;
    Ok(Json(json!({
        "removed": true,
        "project_id": id,
        "thread_id": thread.id,
        "thread": thread_json(&thread),
    })))
}

fn project_upload_json(u: &ProjectUpload) -> Value {
    json!({
        "id": u.id,
        "project_id": u.project_id,
        "name": u.name,
        "path": format!("shared/{}", u.name),
        "size": u.size,
        "created_at": u.created_at,
    })
}

/// `POST /api/projects/{id}/uploads` — upload files into the project's shared
/// data area. Supports multipart `files` or JSON `{name, content}` / `{files:[...]}`.
pub async fn upload_project_files(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let files = collect_upload_files(&state, req).await?;
    let max = state.config.server.max_body_bytes;
    let (_ws, shared_dir) = state.paths.ensure_project_dirs(&id)?;
    let mut out = Vec::new();
    for (raw_name, data) in files {
        if data.len() > max {
            return Err(ApiError(MortenxError::InvalidInput(
                "upload exceeds maximum body size".into(),
            )));
        }
        let safe = sanitize_filename(&raw_name)?;
        let final_name = unique_name(&shared_dir, &safe);
        let target = shared_dir.join(&final_name);
        std::fs::write(&target, &data)?;
        let record = state.store().add_project_upload(
            &id,
            &final_name,
            &target.to_string_lossy(),
            data.len() as i64,
        )?;
        out.push(project_upload_json(&record));
    }
    Ok(Json(json!({"files": out, "uploads": out})))
}

/// `GET /api/projects/{id}/uploads` — list files in the project shared data area.
pub async fn list_project_uploads(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let uploads = state.store().list_project_uploads(&id)?;
    Ok(Json(json!({
        "uploads": uploads.iter().map(project_upload_json).collect::<Vec<_>>(),
    })))
}

/// `DELETE /api/projects/{id}/uploads/{upload_id}` — delete a shared file.
pub async fn delete_project_upload(
    State(state): State<AppState>,
    Path((id, upload_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let project = state.store().get_project(&id)?;
    if project.trashed_at.is_some() {
        return Err(ApiError(MortenxError::NotFound(format!("project `{id}`"))));
    }
    let record = state.store().get_project_upload(&id, &upload_id)?;
    let (_ws, shared_dir) = state.paths.ensure_project_dirs(&id)?;
    if let (Ok(shared_canon), Ok(file_canon)) = (
        shared_dir.canonicalize(),
        std::path::Path::new(&record.stored_path).canonicalize(),
    ) {
        if file_canon.starts_with(&shared_canon) {
            let _ = std::fs::remove_file(&file_canon);
        }
    }
    let deleted = state.store().delete_project_upload(&id, &upload_id)?;
    Ok(Json(
        json!({"deleted": true, "upload": project_upload_json(&deleted)}),
    ))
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
            let _ = state.paths.delete_project_dir(&p.id);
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
        "projects" | "project" => {
            state.store().purge_project(&id)?;
            let _ = state.paths.delete_project_dir(&id);
        }
        "documents" | "document" => state.store().purge_project_document(&id)?,
        other => {
            return Err(ApiError(MortenxError::InvalidInput(format!(
                "unknown trash kind `{other}`"
            ))))
        }
    }
    Ok(Json(json!({"purged": true, "kind": kind, "id": id})))
}
