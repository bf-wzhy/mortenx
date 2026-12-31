use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::Json;
use mortenx_core::MortenxError;
use mortenx_harness::{parse_skill, render_skill, Skill};
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

pub fn skill_json(s: &Skill) -> Value {
    json!({
        "name": s.name,
        "description": s.description,
        "body": s.body,
        "content": s.body,
        "allowed_tools": s.allowed_tools,
        "license": s.license,
        "compatibility": s.compatibility,
        "metadata": s.metadata,
        "path": s.path.as_ref().map(|p| p.to_string_lossy().to_string()),
    })
}

fn parse_allowed_tools(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// `GET /api/skills`
pub async fn list_skills(State(state): State<AppState>) -> Json<Value> {
    let skills = state.skill_store.list();
    Json(json!({
        "skills": skills.iter().map(skill_json).collect::<Vec<_>>(),
        "dirs": state.skill_store.dirs().iter().map(|d| d.to_string_lossy().to_string()).collect::<Vec<_>>(),
    }))
}

/// `GET /api/skills/{name}`
pub async fn get_skill(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let skill = state
        .skill_store
        .get(&name)
        .ok_or_else(|| ApiError(MortenxError::NotFound(format!("skill `{name}`"))))?;
    Ok(Json(skill_json(&skill)))
}

/// `POST /api/skills`
pub async fn create_skill(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError(MortenxError::InvalidInput("name is required".into())))?;
    // Support raw SKILL.md content when provided.
    if let Some(raw) = body
        .get("markdown")
        .or_else(|| body.get("skill_md"))
        .and_then(|v| v.as_str())
    {
        let mut skill = parse_skill(raw)?;
        let saved = state.skill_store.create(&skill)?;
        skill = saved;
        return Ok(Json(skill_json(&skill)));
    }
    let skill = Skill {
        name: name.to_string(),
        description: body
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        body: body
            .get("body")
            .or_else(|| body.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        allowed_tools: parse_allowed_tools(body.get("allowed_tools")),
        license: body
            .get("license")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        compatibility: body
            .get("compatibility")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        metadata: body.get("metadata").cloned().unwrap_or_else(|| json!({})),
        path: None,
    };
    let saved = state.skill_store.create(&skill)?;
    Ok(Json(skill_json(&saved)))
}

/// `PUT|PATCH /api/skills/{name}`
pub async fn update_skill(
    State(state): State<AppState>,
    Path(name): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body = parse_json(&body)?;
    let existing = state
        .skill_store
        .get(&name)
        .ok_or_else(|| ApiError(MortenxError::NotFound(format!("skill `{name}`"))))?;
    let updated = Skill {
        name: existing.name.clone(),
        description: body
            .get("description")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or(existing.description),
        body: body
            .get("body")
            .or_else(|| body.get("content"))
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or(existing.body),
        allowed_tools: body
            .get("allowed_tools")
            .map(|v| parse_allowed_tools(Some(v)))
            .unwrap_or(existing.allowed_tools),
        license: body
            .get("license")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or(existing.license),
        compatibility: body
            .get("compatibility")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or(existing.compatibility),
        metadata: body.get("metadata").cloned().unwrap_or(existing.metadata),
        path: existing.path,
    };
    let saved = state.skill_store.save(&updated)?;
    Ok(Json(skill_json(&saved)))
}

/// `DELETE /api/skills/{name}`
pub async fn delete_skill(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.skill_store.delete(&name)?;
    Ok(Json(json!({"deleted": true, "name": name})))
}

/// Export skill as SKILL.md text (used by GET `/api/skills/{name}/export`).
#[allow(dead_code)]
pub async fn export_skill(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<String, ApiError> {
    let skill = state
        .skill_store
        .get(&name)
        .ok_or_else(|| ApiError(MortenxError::NotFound(format!("skill `{name}`"))))?;
    Ok(render_skill(&skill))
}
