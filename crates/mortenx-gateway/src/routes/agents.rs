use axum::extract::{Path, State};
use axum::Json;
use mortenx_core::MortenxError;
use mortenx_runtime::AgentRecord;
use serde_json::{json, Value};

use crate::error::{parse_json, ApiError};
use crate::state::AppState;

fn agent_json(a: &AgentRecord) -> Value {
    json!({
        "id": a.id,
        "name": a.name,
        "description": a.description,
        "kind": a.kind,
        "config": a.config,
        "created_at": a.created_at,
        "updated_at": a.updated_at,
    })
}

/// `GET /api/agents`
pub async fn list_agents(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let agents = state.store().list_agents()?;
    Ok(Json(json!({
        "agents": agents.iter().map(agent_json).collect::<Vec<_>>(),
    })))
}

/// `POST /api/agents`
pub async fn create_agent(
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let value = parse_json(&body)?;
    let name = value.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let description = value
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let kind = value
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("managed");
    let config = value.get("config").cloned().unwrap_or_else(|| json!({}));
    let agent = state
        .store()
        .create_agent(name, description, kind, config)?;
    Ok(Json(agent_json(&agent)))
}

/// `GET /api/agents/{id}`
pub async fn get_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let agent = state.store().get_agent(&id)?;
    Ok(Json(agent_json(&agent)))
}

/// `PATCH /api/agents/{id}`
pub async fn update_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let value = parse_json(&body)?;
    let name = value.get("name").and_then(|v| v.as_str());
    let description = value.get("description").and_then(|v| v.as_str());
    let kind = value.get("kind").and_then(|v| v.as_str());
    let config = value.get("config").cloned();
    let agent = state
        .store()
        .update_agent(&id, name, description, kind, config)?;
    Ok(Json(agent_json(&agent)))
}

/// `DELETE /api/agents/{id}`
pub async fn delete_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().delete_agent(&id)?;
    Ok(Json(json!({"deleted": true, "id": id})))
}

/// `GET /api/agents/discover-acp` — probe local ACP agent CLIs.
pub async fn discover_acp(State(state): State<AppState>) -> Json<Value> {
    let found = mortenx_harness::acp::discover_and_probe_acp(
        &state.config.acp,
        std::time::Duration::from_secs(2),
    )
    .await;
    Json(json!({"candidates": found}))
}

/// `POST /api/agents/{id}/prompt` — directly invoke an ACP proxy agent CLI.
pub async fn prompt_acp_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let value = parse_json(&body)?;
    let prompt = value
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if prompt.is_empty() {
        return Err(ApiError(MortenxError::InvalidInput(
            "prompt must not be empty".into(),
        )));
    }
    let agent = state.store().get_agent(&id)?;
    if agent.kind != "proxy" {
        return Err(ApiError(MortenxError::InvalidInput(
            "agent is not a proxy agent".into(),
        )));
    }
    let cfg = &agent.config;
    let command = cfg
        .get("command")
        .and_then(|v| v.as_str())
        .or_else(|| cfg.get("acp_command").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    if command.trim().is_empty() {
        return Err(ApiError(MortenxError::InvalidInput(
            "ACP proxy agent requires config.command".into(),
        )));
    }
    let args: Vec<String> = cfg
        .get("args")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let env: std::collections::HashMap<String, String> = cfg
        .get("env")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let spec = mortenx_harness::acp::AcpAgentSpec {
        name: agent.name.clone(),
        command,
        args,
        env,
    };
    let cwd = value
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(|p| {
            let p = std::path::PathBuf::from(p);
            if p.is_absolute() {
                p
            } else {
                state.paths.project_root().join(p)
            }
        })
        .unwrap_or_else(|| state.paths.project_root().to_path_buf());
    let result = mortenx_harness::acp::prompt_acp_agent(&spec, &cwd, &prompt, |_| {})
        .await
        .map_err(ApiError)?;
    Ok(Json(json!({
        "agent_id": agent.id,
        "agent": agent.name,
        "session_id": result.session_id,
        "text": result.text,
        "stop_reason": result.stop_reason,
        "updates": result.updates,
        "usage": result.usage,
    })))
}
