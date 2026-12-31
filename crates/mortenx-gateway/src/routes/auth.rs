use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn field(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `POST /api/auth/register`
pub async fn register(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let username = field(&body, "username");
    let email = field(&body, "email");
    let password = field(&body, "password");
    let display_name = body
        .get("display_name")
        .and_then(|v| v.as_str())
        .map(String::from);
    let auth = state
        .users
        .register(&username, &email, &password, display_name.as_deref())
        .await?;
    Ok(Json(json!({
        "user": auth.user,
        "token": auth.token,
        "expires_at": auth.expires_at,
    })))
}

/// `POST /api/auth/login`
pub async fn login(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let identifier = field(&body, "username");
    let identifier = if identifier.is_empty() {
        field(&body, "email")
    } else {
        identifier
    };
    let identifier = if identifier.is_empty() {
        field(&body, "identifier")
    } else {
        identifier
    };
    let password = field(&body, "password");
    let auth = state.users.login(&identifier, &password).await?;
    Ok(Json(json!({
        "user": auth.user,
        "token": auth.token,
        "expires_at": auth.expires_at,
    })))
}

/// `GET /api/auth/me`
pub async fn me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let token = bearer_token(&headers)
        .ok_or_else(|| ApiError(MortenxError::Unauthorized("missing bearer token".into())))?;
    let user = state.users.require_auth(&token).await?;
    Ok(Json(json!({"user": user})))
}

/// `POST /api/auth/logout`
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    if let Some(token) = bearer_token(&headers) {
        state.users.logout(&token).await?;
    }
    Ok(Json(json!({"ok": true})))
}
