use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use mortenx_core::MortenxError;
use mortenx_harness::fs as fsw;
use mortenx_harness::Workspace;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

fn thread_workspace(state: &AppState, thread_id: &str) -> Result<Option<Workspace>, ApiError> {
    state.store().get_thread(thread_id)?;
    let dir = state.manager.thread_workspace_dir(thread_id)?;
    if !dir.exists() {
        return Ok(None);
    }
    let ws = Workspace::new(&dir)?.with_allow_symlinks(state.config.sandbox.allow_symlinks);
    Ok(Some(ws))
}

fn content_type_for(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".txt") || lower.ends_with(".log") {
        "text/plain; charset=utf-8"
    } else if lower.ends_with(".md") {
        "text/markdown; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".csv") {
        "text/csv; charset=utf-8"
    } else if lower.ends_with(".rs")
        || lower.ends_with(".py")
        || lower.ends_with(".ts")
        || lower.ends_with(".js")
    {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    }
}

/// `GET /api/threads/{id}/artifacts`
pub async fn list_artifacts(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let Some(ws) = thread_workspace(&state, &thread_id)? else {
        return Ok(Json(json!({"artifacts": []})));
    };
    let entries = fsw::list_dir(&ws, ".", true)?;
    let artifacts: Vec<Value> = entries
        .into_iter()
        .filter(|e| !e.is_dir)
        .filter(|e| !e.path.starts_with('.'))
        .map(|e| json!({"path": e.path, "size": e.size}))
        .collect();
    Ok(Json(json!({"artifacts": artifacts})))
}

fn read_artifact(
    state: &AppState,
    thread_id: &str,
    rel_path: &str,
    download: bool,
) -> Result<Response, ApiError> {
    let Some(ws) = thread_workspace(state, thread_id)? else {
        return Err(ApiError(MortenxError::NotFound(format!(
            "artifact `{rel_path}`"
        ))));
    };
    let resolved = ws.resolve_existing(rel_path)?;
    if resolved.is_dir() {
        return Err(ApiError(MortenxError::InvalidInput(
            "artifact path is a directory".into(),
        )));
    }
    let bytes = std::fs::read(&resolved)?;
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type_for(rel_path)),
    );
    if download {
        let filename = resolved
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("artifact");
        let safe: String = filename
            .chars()
            .filter(|c| *c != '"' && !c.is_control())
            .collect();
        if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{safe}\"")) {
            headers.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    Ok(resp)
}

/// `GET /api/threads/{id}/artifacts/{*path}` (append `/download` for attachment header)
pub async fn get_artifact(
    State(state): State<AppState>,
    Path((thread_id, path)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    if let Some(inner) = path.strip_suffix("/download") {
        return read_artifact(&state, &thread_id, inner, true);
    }
    read_artifact(&state, &thread_id, &path, false)
}

/// Convenience handler for HEAD-like metadata (not routed by default).
#[allow(dead_code)]
pub async fn artifact_headers_only(
    State(state): State<AppState>,
    Path((thread_id, path)): Path<(String, String)>,
) -> Result<(StatusCode, HeaderMap), ApiError> {
    let Some(ws) = thread_workspace(&state, &thread_id)? else {
        return Err(ApiError(MortenxError::NotFound(format!(
            "artifact `{path}`"
        ))));
    };
    let resolved = ws.resolve_existing(&path)?;
    let mut headers = HeaderMap::new();
    let len = resolved
        .metadata()
        .map(|m| m.len())
        .map_err(|e| ApiError(MortenxError::Io(e)))?;
    if let Ok(v) = HeaderValue::from_str(&format!("{len}")) {
        headers.insert(header::CONTENT_LENGTH, v);
    }
    Ok((StatusCode::OK, headers))
}

#[allow(dead_code)]
fn _assert_into_response(resp: Response) -> Response {
    resp.into_response()
}
