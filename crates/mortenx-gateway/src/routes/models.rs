use axum::extract::{Path, State};
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

pub fn model_json(m: &mortenx_core::ModelConfig, default_name: Option<&str>) -> Value {
    json!({
        "name": m.name,
        "display_name": m.display_name,
        "provider": m.provider,
        "model": m.model,
        "base_url": m.base_url,
        "max_tokens": m.max_tokens,
        "supports_tools": m.supports_tools,
        "supports_vision": m.supports_vision,
        "thinking": m.thinking,
        "default": default_name == Some(m.name.as_str()),
    })
}

/// `GET /api/models`
pub async fn list_models(State(state): State<AppState>) -> Json<Value> {
    let default_name = state.config.default_model_name();
    let models: Vec<Value> = state
        .config
        .models
        .iter()
        .map(|m| model_json(m, default_name))
        .collect();
    Json(json!({"models": models, "default_model": default_name}))
}

/// `GET /api/models/{name}`
pub async fn get_model(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let default_name = state.config.default_model_name();
    let model = state
        .config
        .models
        .iter()
        .find(|m| m.name == name || m.display_name.as_deref() == Some(name.as_str()))
        .ok_or_else(|| ApiError(MortenxError::NotFound(format!("model `{name}`"))))?;
    Ok(Json(json!({
        "model": model_json(model, default_name),
        "config": {
            "temperature": model.temperature,
            "top_p": model.top_p,
            "api_key_configured": model.api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false),
        }
    })))
}
