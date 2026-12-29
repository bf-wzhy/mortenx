//! mortenx-gateway: axum HTTP/SSE API server for the mortenx agent platform.

pub mod error;
pub mod routes;
pub mod state;

use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderValue, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::error::ApiError;
use crate::state::AppState;

/// Build the full gateway router with middleware and all route modules.
pub fn build_router(state: AppState) -> Router {
    let cors = build_cors(&state);
    let auth_state = state.clone();
    let trace_state = state.clone();

    let api = routes::api_router();
    Router::new()
        .route("/", get(root_handler))
        .route("/health", get(health_handler))
        .route("/api/health", get(health_handler))
        .merge(api)
        .with_state(state)
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(
            trace_state,
            trace_middleware,
        ))
        .layer(middleware::from_fn_with_state(auth_state, auth_middleware))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}

fn build_cors(state: &AppState) -> CorsLayer {
    let origins = &state.config.server.cors_origins;
    let base = CorsLayer::new()
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers([
            header::CONTENT_LOCATION,
            header::HeaderName::from_static("x-trace-id"),
        ]);
    if origins.is_empty() || origins.iter().any(|o| o == "*") {
        base.allow_origin(Any)
    } else {
        let parsed: Vec<HeaderValue> = origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        base.allow_origin(parsed)
    }
}

async fn trace_middleware(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let trace_id = req
        .headers()
        .get("x-trace-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .unwrap_or_else(|| mortenx_core::new_id("trace"));
    let _ = &state;
    let mut resp = next.run(req).await;
    if let Ok(v) = HeaderValue::from_str(&trace_id) {
        resp.headers_mut().insert("x-trace-id", v);
    }
    resp
}

async fn auth_middleware(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    if path == "/health" || path == "/api/health" {
        return next.run(req).await;
    }
    if !state.auth_enabled() {
        return next.run(req).await;
    }
    let provided = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string());
    let ok = provided
        .as_deref()
        .map(|key| state.is_valid_api_key(key))
        .unwrap_or(false);
    if ok {
        next.run(req).await
    } else {
        ApiError::from(mortenx_core::MortenxError::Unauthorized(
            "missing or invalid API key".into(),
        ))
        .into_response()
    }
}

async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({"detail": "not found"})))
}

async fn root_handler(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "name": "mortenx",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Rust agent harness SDK and platform application",
        "health": "/health",
        "api": "/api",
        "models": state.config.models.len(),
    }))
}

/// `GET /health` — always public.
pub async fn health_handler(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "models": state.config.models.len(),
        "storage": state.config.storage.backend,
    }))
}

/// Build a state and server helper: bind and serve with graceful shutdown.
pub async fn serve(state: AppState) -> mortenx_core::Result<()> {
    let addr = format!("{}:{}", state.config.server.host, state.config.server.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("mortenx gateway listening on http://{addr}");
    let app = build_router(state);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("shutdown signal received");
        })
        .await
        .map_err(|e| mortenx_core::MortenxError::Internal(format!("server error: {e}")))?;
    Ok(())
}

/// Convenience constructor used by CLI and tests.
pub fn build_state(
    config: mortenx_core::AppConfig,
    project_root: impl AsRef<std::path::Path>,
) -> mortenx_core::Result<Arc<AppState>> {
    let manager = Arc::new(mortenx_runtime::RunManager::new(config, project_root)?);
    Ok(Arc::new(AppState::new(manager)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Method;
    use serde_json::Value;
    use tower::ServiceExt;

    fn config_with_key(key: Option<&str>) -> mortenx_core::AppConfig {
        let yaml = r#"
server:
  api_key: null
models:
  - name: mock
    display_name: "Mock Model"
    provider: mock
    model: mock-1
default_model: mock
"#;
        let mut cfg = mortenx_core::config::parse_config_str(yaml).unwrap();
        if let Some(k) = key {
            cfg.server.api_key = Some(k.to_string());
        }
        cfg
    }

    fn test_state(cfg: mortenx_core::AppConfig, dir: &std::path::Path) -> AppState {
        let manager = Arc::new(mortenx_runtime::RunManager::new(cfg, dir).unwrap());
        AppState::new(manager)
    }

    async fn json_body(resp: Response) -> Value {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn health_and_models_endpoints() {
        let dir = tempfile::tempdir().unwrap();
        let app = build_router(test_state(config_with_key(None), dir.path()));
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get("x-trace-id").is_some());
        let body = json_body(resp).await;
        assert_eq!(body["status"], "ok");
        assert_eq!(body["models"], 1);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/models")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await;
        assert_eq!(body["models"][0]["name"], "mock");
        assert_eq!(body["models"][0]["default"], true);
        assert_eq!(body["models"][0]["supports_tools"], true);

        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(json_body(resp).await["name"], "mortenx");

        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/nope").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(resp).await["detail"], "not found");
    }

    #[tokio::test]
    async fn bearer_auth_protects_api_but_not_health() {
        let dir = tempfile::tempdir().unwrap();
        let app = build_router(test_state(config_with_key(Some("secret-key")), dir.path()));
        // health public
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        // missing auth
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/models")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert!(json_body(resp).await["detail"]
            .as_str()
            .unwrap()
            .contains("missing or invalid API key"));
        // wrong key
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/models")
                    .header("authorization", "Bearer wrong")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        // correct key
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/models")
                    .header("authorization", "Bearer secret-key")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn cors_preflight_is_handled() {
        let dir = tempfile::tempdir().unwrap();
        let app = build_router(test_state(config_with_key(None), dir.path()));
        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/api/models")
                    .header("origin", "http://localhost:3000")
                    .header("access-control-request-method", "GET")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(resp.status().is_success());
        assert!(resp.headers().get("access-control-allow-origin").is_some());
    }
}
