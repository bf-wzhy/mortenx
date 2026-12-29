use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Path, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

pub fn sanitize_filename(raw: &str) -> Result<String, ApiError> {
    let normalized = raw.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or("").trim();
    if base.is_empty() || base == "." || base == ".." {
        return Err(ApiError(MortenxError::InvalidInput(format!(
            "invalid file name `{raw}`"
        ))));
    }
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || c == '/' || c == '\\' {
                '_'
            } else {
                c
            }
        })
        .take(200)
        .collect();
    if cleaned.is_empty() {
        return Err(ApiError(MortenxError::InvalidInput(format!(
            "invalid file name `{raw}`"
        ))));
    }
    Ok(cleaned)
}

pub(crate) fn unique_name(dir: &std::path::Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let path = std::path::Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|s| s.to_str());
    for i in 1..10_000 {
        let candidate = match ext {
            Some(e) => format!("{stem}-{i}.{e}"),
            None => format!("{stem}-{i}"),
        };
        if !dir.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{stem}-{}", mortenx_core::new_id("f"))
}

fn collect_json_files(body: &Value) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let mut files = Vec::new();
    if let Some(arr) = body.get("files") {
        let arr = arr
            .as_array()
            .ok_or_else(|| ApiError(MortenxError::InvalidInput("files must be an array".into())))?;
        for (idx, f) in arr.iter().enumerate() {
            let name = f.get("name").and_then(|v| v.as_str()).ok_or_else(|| {
                ApiError(MortenxError::InvalidInput(format!(
                    "files[{idx}].name is required"
                )))
            })?;
            let content = f.get("content").and_then(|v| v.as_str()).ok_or_else(|| {
                ApiError(MortenxError::InvalidInput(format!(
                    "files[{idx}].content must be a string"
                )))
            })?;
            files.push((name.to_string(), content.as_bytes().to_vec()));
        }
    } else {
        let name = body
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ApiError(MortenxError::InvalidInput("name is required".into())))?;
        let content = body
            .get("content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                ApiError(MortenxError::InvalidInput(
                    "content must be a string".into(),
                ))
            })?;
        files.push((name.to_string(), content.as_bytes().to_vec()));
    }
    if files.is_empty() {
        return Err(ApiError(MortenxError::InvalidInput(
            "no files provided".into(),
        )));
    }
    Ok(files)
}

/// Parse an upload request (multipart `files` or JSON `{name, content}` /
/// `{files:[...]}`) into `(file_name, bytes)` pairs with size validation.
pub(crate) async fn collect_upload_files(
    state: &AppState,
    req: Request,
) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let max = state.config.server.max_body_bytes;
    let content_type = req
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    if content_type.starts_with("multipart/form-data") {
        let mut multipart = Multipart::from_request(req, state).await.map_err(|e| {
            ApiError(MortenxError::InvalidInput(format!(
                "invalid multipart body: {e}"
            )))
        })?;
        while let Some(field) = multipart.next_field().await.map_err(|e| {
            ApiError(MortenxError::InvalidInput(format!(
                "invalid multipart field: {e}"
            )))
        })? {
            let name = field
                .file_name()
                .map(String::from)
                .or_else(|| field.name().map(String::from))
                .unwrap_or_else(|| "upload.bin".into());
            let data = field.bytes().await.map_err(|e| {
                ApiError(MortenxError::InvalidInput(format!(
                    "failed to read upload: {e}"
                )))
            })?;
            if data.len() > max {
                return Err(ApiError(MortenxError::InvalidInput(
                    "upload exceeds maximum body size".into(),
                )));
            }
            files.push((name, data.to_vec()));
        }
    } else {
        let bytes: Bytes = axum::body::to_bytes(req.into_body(), max)
            .await
            .map_err(|e| {
                ApiError(MortenxError::InvalidInput(format!(
                    "request too large or invalid: {e}"
                )))
            })?;
        let body = parse_json(&bytes)?;
        files = collect_json_files(&body)?;
    }
    if files.is_empty() {
        return Err(ApiError(MortenxError::InvalidInput(
            "no files provided".into(),
        )));
    }
    Ok(files)
}

/// `POST /api/threads/{id}/uploads` — supports multipart `files` or JSON `{name, content}` / `{files:[...]}`.
pub async fn upload_files(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
    req: Request,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&thread_id)?;
    let files = collect_upload_files(&state, req).await?;
    let max = state.config.server.max_body_bytes;
    let (_ws, uploads_dir, _outputs) = state.paths.ensure_thread_dirs(&thread_id)?;
    let mut out = Vec::new();
    for (raw_name, data) in files {
        if data.len() > max {
            return Err(ApiError(MortenxError::InvalidInput(
                "upload exceeds maximum body size".into(),
            )));
        }
        let safe = sanitize_filename(&raw_name)?;
        let final_name = unique_name(&uploads_dir, &safe);
        let target = uploads_dir.join(&final_name);
        std::fs::write(&target, &data)?;
        let record = state.store().add_upload(
            &thread_id,
            &final_name,
            &target.to_string_lossy(),
            data.len() as i64,
        )?;
        out.push(json!({
            "id": record.id,
            "thread_id": record.thread_id,
            "name": record.name,
            "size": record.size,
            "created_at": record.created_at,
        }));
    }
    Ok(Json(json!({"files": out, "uploads": out})))
}

/// `GET /api/threads/{id}/uploads`
pub async fn list_uploads(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&thread_id)?;
    let uploads = state.store().list_uploads(&thread_id)?;
    Ok(Json(json!({"uploads": uploads})))
}
