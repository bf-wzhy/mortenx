use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use mortenx_core::MortenxError;
use serde_json::json;

/// Wrapper that converts `MortenxError` into a JSON error response.
#[derive(Debug)]
pub struct ApiError(pub MortenxError);

impl From<MortenxError> for ApiError {
    fn from(e: MortenxError) -> Self {
        ApiError(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if status.is_server_error() {
            tracing::error!(error = %self.0, "gateway internal error");
        }
        (status, Json(json!({"detail": self.0.to_string()}))).into_response()
    }
}

/// JSON extraction error wrapper (maps axum rejections to 400/422 style errors).
pub fn bad_request(detail: impl Into<String>) -> ApiError {
    ApiError(MortenxError::InvalidInput(detail.into()))
}

pub fn json_body<T: serde::de::DeserializeOwned>(
    body: &serde_json::Value,
    what: &str,
) -> Result<T, ApiError> {
    serde_json::from_value(body.clone())
        .map_err(|e| ApiError(MortenxError::InvalidInput(format!("invalid {what}: {e}"))))
}

/// Parse a JSON request body; empty body is treated as `{}`.
pub fn parse_json(bytes: &axum::body::Bytes) -> Result<serde_json::Value, ApiError> {
    if bytes.is_empty() {
        return Ok(serde_json::json!({}));
    }
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| {
        ApiError(MortenxError::InvalidInput(format!(
            "invalid JSON body: {e}"
        )))
    })?;
    if value.is_null() {
        return Ok(serde_json::json!({}));
    }
    if !value.is_object() {
        return Err(ApiError(MortenxError::InvalidInput(
            "request body must be a JSON object".into(),
        )));
    }
    Ok(value)
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError(MortenxError::Io(e))
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        ApiError(MortenxError::Serde(e))
    }
}
