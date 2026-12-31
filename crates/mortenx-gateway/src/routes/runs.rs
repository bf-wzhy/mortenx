use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::StreamExt;
use mortenx_core::{Message, RunStatus};
use mortenx_runtime::{RunCreateRequest, RunManager, RunRecord};
use serde_json::{json, Value};

use crate::error::{json_body, parse_json, ApiError};
use crate::state::AppState;

/// JSON projection of a run record.
pub fn run_json(run: &RunRecord) -> Value {
    json!({
        "id": run.id,
        "run_id": run.id,
        "thread_id": run.thread_id,
        "status": run.status.as_str(),
        "error": run.error,
        "stop_reason": run.stop_reason,
        "model_name": run.model_name,
        "created_at": run.created_at,
        "started_at": run.started_at,
        "finished_at": run.finished_at,
        "metadata": run.metadata,
    })
}

pub fn run_json_with_output(run: &RunRecord) -> Value {
    let mut v = run_json(run);
    if let Some(out) = &run.output {
        v["output"] = out.clone();
        v["messages"] = json!(visible_messages_from_output(out));
        v["title"] = out.get("title").cloned().unwrap_or(Value::Null);
        v["usage"] = out.get("usage").cloned().unwrap_or(Value::Null);
    }
    v
}

fn visible_messages_from_output(output: &Value) -> Vec<Message> {
    output
        .get("messages")
        .cloned()
        .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|m| !m.hidden)
        .collect()
}

fn wait_payload(run: &RunRecord) -> Value {
    let output = run.output.clone().unwrap_or_else(|| json!({}));
    let messages = visible_messages_from_output(&output);
    let error = if run.status == RunStatus::Error {
        Some(run.error.clone().unwrap_or_else(|| "Run failed.".into()))
    } else {
        run.error.clone()
    };
    json!({
        "thread_id": run.thread_id,
        "run_id": run.id,
        "status": run.status.as_str(),
        "messages": messages,
        "error": error,
        "stop_reason": run.stop_reason,
        "title": output.get("title").cloned().unwrap_or(Value::Null),
        "usage": output.get("usage").cloned().unwrap_or(Value::Null),
    })
}

fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(v) = headers.get("idempotency-key") else {
        return Ok(None);
    };
    let s = v
        .to_str()
        .map_err(|_| {
            ApiError(mortenx_core::MortenxError::InvalidInput(
                "invalid Idempotency-Key header".into(),
            ))
        })?
        .trim()
        .to_string();
    if s.is_empty() {
        return Err(ApiError(mortenx_core::MortenxError::InvalidInput(
            "Idempotency-Key must not be empty".into(),
        )));
    }
    Ok(Some(s))
}

fn parse_create_request(body: &[u8]) -> Result<RunCreateRequest, ApiError> {
    let bytes = Bytes::copy_from_slice(body);
    let value = parse_json(&bytes)?;
    json_body::<RunCreateRequest>(&value, "run request")
}

fn frame_event(frame: mortenx_core::StreamFrame) -> Event {
    Event::default()
        .event(frame.event)
        .data(frame.data.to_string())
}

fn sse_response<S>(stream: S, content_location: Option<String>) -> Response
where
    S: futures::Stream<Item = Result<Event, Infallible>> + Send + 'static,
{
    let mut resp = Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response();
    let headers = resp.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-transform"),
    );
    headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    if let Some(cl) = content_location {
        if let Ok(v) = HeaderValue::from_str(&cl) {
            headers.insert(header::CONTENT_LOCATION, v);
        }
    }
    resp
}

/// Guard that cancels a run if the creating SSE subscriber disconnects early.
struct CancelOnDrop {
    manager: Arc<RunManager>,
    run_id: Option<String>,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(id) = self.run_id.take() {
            let _ = self.manager.cancel_run(&id);
        }
    }
}

fn build_sse_stream(
    manager: Arc<RunManager>,
    thread_id: String,
    run_id: String,
    after_seq: i64,
    cancel_on_disconnect: bool,
) -> impl futures::Stream<Item = Result<Event, Infallible>> + Send + 'static {
    let inner = manager.stream_run(thread_id, run_id.clone(), after_seq);
    async_stream::stream! {
        let mut guard = if cancel_on_disconnect {
            Some(CancelOnDrop { manager: Arc::clone(&manager), run_id: Some(run_id) })
        } else {
            None
        };
        let mut inner = Box::pin(inner);
        while let Some(item) = inner.next().await {
            match item {
                Ok(frame) => {
                    if frame.event == "end" {
                        if let Some(g) = guard.as_mut() {
                            g.run_id = None;
                        }
                    }
                    yield Ok(frame_event(frame));
                }
                Err(e) => {
                    yield Ok(Event::default()
                        .event("error")
                        .data(json!({"name": "StreamError", "message": e.to_string()}).to_string()));
                }
            }
        }
    }
}

// ------------------------- Handlers -------------------------

/// `POST /api/threads/{id}/runs`
pub async fn create_run(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&thread_id)?;
    let req = parse_create_request(&body)?;
    let key = idempotency_key(&headers)?;
    let run = state.manager.create_run(&thread_id, req, key.as_deref())?;
    Ok(Json(run_json(&run)))
}

/// `POST /api/threads/{id}/runs/wait`
pub async fn wait_run(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    state.store().get_thread(&thread_id)?;
    let req = parse_create_request(&body)?;
    let key = idempotency_key(&headers)?;
    let run = state.manager.create_run(&thread_id, req, key.as_deref())?;
    let done = state
        .manager
        .wait_run(&run.id, Some(Duration::from_secs(120)))
        .await?;
    let mut resp = Json(wait_payload(&done)).into_response();
    if let Ok(v) =
        HeaderValue::from_str(&format!("/api/threads/{}/runs/{}", done.thread_id, done.id))
    {
        resp.headers_mut().insert(header::CONTENT_LOCATION, v);
    }
    Ok(resp)
}

/// `POST /api/threads/{id}/runs/stream`
pub async fn stream_run(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    state.store().get_thread(&thread_id)?;
    let req = parse_create_request(&body)?;
    let on_disconnect = req.on_disconnect.clone().unwrap_or_else(|| "cancel".into());
    let key = idempotency_key(&headers)?;
    let run = state.manager.create_run(&thread_id, req, key.as_deref())?;
    let stream = build_sse_stream(
        state.manager.clone(),
        thread_id.clone(),
        run.id.clone(),
        0,
        on_disconnect != "continue",
    );
    let location = format!("/api/threads/{}/runs/{}", run.thread_id, run.id);
    Ok(sse_response(stream, Some(location)))
}

/// Stateless `POST /api/runs/wait` (auto-creates a thread).
pub async fn stateless_wait(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let thread = state
        .store()
        .create_thread(mortenx_runtime::NewThread::default())?;
    wait_run(State(state), Path(thread.id), headers, body).await
}

/// Stateless `POST /api/runs/stream` (auto-creates a thread).
pub async fn stateless_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let thread = state
        .store()
        .create_thread(mortenx_runtime::NewThread::default())?;
    stream_run(State(state), Path(thread.id), headers, body).await
}

/// `GET /api/threads/{id}/runs`
pub async fn list_runs(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_thread(&thread_id)?;
    let limit = query
        .get("limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(20)
        .clamp(1, 100);
    let runs = state.store().list_runs(&thread_id, limit)?;
    Ok(Json(
        json!({"runs": runs.iter().map(run_json).collect::<Vec<_>>()}),
    ))
}

/// `GET /api/threads/{id}/runs/{run_id}`
pub async fn get_run(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let run = state.store().get_run_in_thread(&thread_id, &run_id)?;
    Ok(Json(run_json_with_output(&run)))
}

/// `POST /api/threads/{id}/runs/{run_id}/pause`
pub async fn pause_run(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    let run = state.manager.pause_run(&run_id)?;
    Ok(Json(run_json(&run)))
}

/// `POST /api/threads/{id}/runs/{run_id}/resume`
pub async fn resume_run(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    let run = state.manager.resume_run(&run_id)?;
    Ok(Json(run_json(&run)))
}

/// `GET /api/threads/{id}/runs/{run_id}/approvals`
pub async fn list_approvals(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    let approvals = state.manager.list_pending_approvals(Some(&run_id));
    Ok(Json(json!({"approvals": approvals})))
}

/// `POST /api/approvals/{approval_id}/resolve`
pub async fn resolve_approval(
    State(state): State<AppState>,
    Path(approval_id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let value = parse_json(&body)?;
    let approved = value
        .get("approved")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let pending = state.manager.resolve_approval(&approval_id, approved)?;
    Ok(Json(json!({
        "approval_id": pending.approval_id,
        "run_id": pending.run_id,
        "thread_id": pending.thread_id,
        "approved": approved,
    })))
}

/// `POST /api/threads/{id}/runs/{run_id}/approvals/approve-all`
pub async fn approve_all_approvals(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    let ids = state.manager.approve_all_approvals(&run_id)?;
    Ok(Json(json!({
        "run_id": run_id,
        "approved": ids,
        "auto_approve": true,
    })))
}

/// `POST /api/threads/{id}/runs/{run_id}/cancel`
pub async fn cancel_run(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    let run = state.manager.cancel_run(&run_id)?;
    Ok(Json(run_json(&run)))
}

/// Stream/join an existing run (`GET|POST /api/threads/{id}/runs/{run_id}/stream`).
pub async fn join_run_stream(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    if let Some(action) = query.get("action") {
        if action == "interrupt" || action == "rollback" {
            state.manager.cancel_run(&run_id)?;
        } else if !action.is_empty() {
            return Err(ApiError(mortenx_core::MortenxError::InvalidInput(format!(
                "unsupported stream action `{action}`; expected interrupt or rollback"
            ))));
        }
    }
    let after_seq = query
        .get("after_seq")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let stream = build_sse_stream(
        state.manager.clone(),
        thread_id.clone(),
        run_id.clone(),
        after_seq,
        false,
    );
    Ok(sse_response(stream, None))
}

/// `GET /api/threads/{id}/runs/{run_id}/join`
pub async fn join_run(
    state: State<AppState>,
    path: Path<(String, String)>,
) -> Result<Response, ApiError> {
    join_run_stream(state, path, Query(HashMap::new())).await
}

/// `GET /api/threads/{id}/runs/{run_id}/events`
pub async fn list_run_events(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run_in_thread(&thread_id, &run_id)?;
    let after_seq = query
        .get("after_seq")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let limit = query
        .get("limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1000)
        .clamp(1, 5000);
    let events = state
        .store()
        .list_events(&thread_id, Some(&run_id), after_seq, limit)?;
    Ok(Json(json!({"events": events})))
}

/// `GET /api/threads/{id}/runs/{run_id}/messages`
pub async fn run_messages(
    State(state): State<AppState>,
    Path((thread_id, run_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let run = state.store().get_run_in_thread(&thread_id, &run_id)?;
    let messages = match &run.output {
        Some(out) => visible_messages_from_output(out),
        None => match state.store().latest_checkpoint(&thread_id)? {
            Some(cp) => cp
                .state
                .get("messages")
                .cloned()
                .and_then(|v| serde_json::from_value::<Vec<Message>>(v).ok())
                .unwrap_or_default()
                .into_iter()
                .filter(|m| !m.hidden)
                .collect(),
            None => Vec::new(),
        },
    };
    Ok(Json(
        json!({"thread_id": thread_id, "run_id": run_id, "messages": messages}),
    ))
}

/// `POST /api/runs/{run_id}/cancel` (non thread-scoped convenience)
pub async fn cancel_run_global(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state.store().get_run(&run_id)?;
    let run = state.manager.cancel_run(&run_id)?;
    Ok(Json(run_json(&run)))
}

/// `GET /api/runs/{run_id}/messages`
pub async fn run_messages_global(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let run = state.store().get_run(&run_id)?;
    run_messages(State(state), Path((run.thread_id.clone(), run.id.clone()))).await
}

/// Keep StatusCode imported for potential future handlers.
pub async fn _status_probe() -> StatusCode {
    StatusCode::OK
}
