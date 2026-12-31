use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::Router;
use mortenx_core::config::{parse_config_str, ModelConfig};
use mortenx_gateway::build_router;
use mortenx_gateway::state::AppState;
use mortenx_llm::{MockProvider, ModelProvider};
use mortenx_runtime::{ProviderFactory, RunManager};
use serde_json::{json, Value};
use tower::ServiceExt;

fn test_config() -> mortenx_core::AppConfig {
    parse_config_str(
        r#"
models:
  - name: mock
    display_name: "Mock"
    provider: mock
    model: mock-1
default_model: mock
"#,
    )
    .unwrap()
}

fn setup_with_provider(provider: Arc<dyn ModelProvider>) -> (tempfile::TempDir, Router, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let manager = RunManager::new(test_config(), dir.path()).unwrap();
    let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(provider.clone()));
    let manager = Arc::new(manager.with_provider_factory(factory));
    let state = AppState::new(manager);
    let app = build_router(state.clone());
    (dir, app, state)
}

fn setup() -> (tempfile::TempDir, Router, AppState) {
    setup_with_provider(Arc::new(MockProvider::new("mock-1")))
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

fn json_req(method: Method, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn parse_body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|e| panic!("invalid json: {e}: {}", String::from_utf8_lossy(bytes)))
}

async fn create_thread(app: &Router, title: &str) -> String {
    let (status, _, bytes) = send(
        app,
        json_req(Method::POST, "/api/threads", json!({"title": title})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    parse_body(&bytes).await["thread_id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn thread_crud_search_state_history_activity() {
    let (_d, app, _state) = setup();
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            "/api/threads",
            json!({"title": "First", "metadata": {"tag": "a"}}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let thread = parse_body(&bytes).await;
    let id = thread["thread_id"].as_str().unwrap().to_string();
    assert_eq!(thread["title"], "First");
    assert_eq!(thread["metadata"]["tag"], "a");

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_body(&bytes).await["id"], id);

    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::PATCH,
            &format!("/api/threads/{id}"),
            json!({"title": "Renamed", "metadata": {"k": 1}}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let patched = parse_body(&bytes).await;
    assert_eq!(patched["title"], "Renamed");
    assert_eq!(patched["metadata"]["k"], 1);

    // search
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            "/api/threads/search",
            json!({"search": "Renamed"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        parse_body(&bytes).await["threads"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // state (empty)
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/state"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let state = parse_body(&bytes).await;
    assert_eq!(state["values"]["messages"].as_array().unwrap().len(), 0);

    // history (empty)
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/history"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        parse_body(&bytes).await["checkpoints"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // goal / activity
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/goal"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(parse_body(&bytes).await["goal"].is_null());
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/activity"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_body(&bytes).await["status"], "idle");

    // delete
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/threads/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_body(&bytes).await["deleted"], true);
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn run_lifecycle_wait_state_history_events() {
    let provider = Arc::new(MockProvider::new("mock-1"));
    provider.push_text("hello api");
    let (_d, app, _state) = setup_with_provider(provider.clone());
    let id = create_thread(&app, "T").await;
    let (status, headers, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/wait"),
            json!({"input": {"messages": [{"role": "user", "content": "hi"}]}}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert!(headers.get("content-location").is_some());
    let payload = parse_body(&bytes).await;
    assert_eq!(payload["status"], "success");
    assert_eq!(payload["thread_id"], id);
    assert!(payload["error"].is_null());
    assert_eq!(payload["title"], "hi");
    let run_id = payload["run_id"].as_str().unwrap().to_string();
    let msgs = payload["messages"].as_array().unwrap();
    assert_eq!(msgs.last().unwrap()["content"], "hello api");

    // state reflects checkpoint
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/state"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let state = parse_body(&bytes).await;
    let state_msgs = state["values"]["messages"].as_array().unwrap();
    assert!(!state_msgs.is_empty());
    assert_eq!(state_msgs.last().unwrap()["content"], "hello api");

    // history has one checkpoint
    let (_, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/history"),
            json!({"limit": 10}),
        ),
    )
    .await;
    assert_eq!(
        parse_body(&bytes).await["checkpoints"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // runs list + get
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/runs"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        parse_body(&bytes).await["runs"].as_array().unwrap().len(),
        1
    );
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/runs/{run_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let run = parse_body(&bytes).await;
    assert_eq!(run["run_id"], run_id);
    assert_eq!(run["status"], "success");
    assert_eq!(
        run["messages"].as_array().unwrap().last().unwrap()["content"],
        "hello api"
    );

    // events
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/runs/{run_id}/events"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let events = parse_body(&bytes).await;
    let types: Vec<String> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["event_type"].as_str().unwrap().to_string())
        .collect();
    assert!(types.contains(&"run.start".to_string()));
    assert!(types.contains(&"message.assistant".to_string()));
    assert_eq!(types.last().unwrap(), "run.end");

    // messages endpoint
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/runs/{run_id}/messages"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let msgs = parse_body(&bytes).await;
    assert_eq!(
        msgs["messages"].as_array().unwrap().last().unwrap()["content"],
        "hello api"
    );

    // activity
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/activity"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let activity = parse_body(&bytes).await;
    assert_eq!(activity["status"], "success");
    assert_eq!(activity["run_count"], 1);
    assert_eq!(provider.recorded_requests().len(), 1);
}

#[tokio::test]
async fn sse_stream_create_and_join() {
    let provider = Arc::new(MockProvider::new("mock-1"));
    provider.push_text("stream me");
    let (_d, app, _state) = setup_with_provider(provider);
    let id = create_thread(&app, "SSE").await;
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/threads/{id}/runs/stream"))
        .header("content-type", "application/json")
        .header("accept", "text/event-stream")
        .body(Body::from(json!({"input": "hi"}).to_string()))
        .unwrap();
    let (status, headers, bytes) = send(&app, req).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    assert_eq!(
        headers.get("cache-control").unwrap(),
        "no-cache, no-transform"
    );
    assert_eq!(headers.get("x-accel-buffering").unwrap(), "no");
    let location = headers
        .get("content-location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(location.starts_with(&format!("/api/threads/{id}/runs/")));
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("event: metadata"), "{text}");
    assert!(text.contains("event: messages-tuple"), "{text}");
    assert!(text.contains("event: values"), "{text}");
    assert!(text.contains("event: end"), "{text}");
    assert!(text.contains("stream me"));

    let run_id = location.rsplit('/').next().unwrap().to_string();
    // Join completed run stream: replays and ends.
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/runs/{run_id}/join"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("event: metadata"));
    assert!(text.contains("event: end"));
    assert!(text.contains("stream me"));
}

#[tokio::test]
async fn langgraph_aliases_and_stateless_endpoints() {
    let provider = Arc::new(MockProvider::new("mock-1"));
    provider.push_text("lg response");
    let (_d, app, _state) = setup_with_provider(provider);
    // stateless wait via langgraph alias
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            "/api/langgraph/runs/wait",
            json!({"input": "hello"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let payload = parse_body(&bytes).await;
    assert_eq!(payload["status"], "success");
    let thread_id = payload["thread_id"].as_str().unwrap().to_string();
    assert_eq!(
        payload["messages"].as_array().unwrap().last().unwrap()["content"],
        "lg response"
    );

    // langgraph thread state
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/langgraph/threads/{thread_id}/state"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let state = parse_body(&bytes).await;
    assert_eq!(
        state["values"]["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["content"],
        "lg response"
    );

    // langgraph create thread + run wait
    let (status, _, bytes) = send(
        &app,
        json_req(Method::POST, "/api/langgraph/threads", json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let tid = parse_body(&bytes).await["thread_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/langgraph/threads/{tid}/runs/wait"),
            json!({"input": "second"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_body(&bytes).await["status"], "success");
}

#[tokio::test]
async fn errors_validation_and_idempotency() {
    let provider = Arc::new(MockProvider::new("mock-1"));
    provider.push_text("once");
    let (_d, app, _state) = setup_with_provider(provider.clone());
    let id = create_thread(&app, "errors").await;

    // bad input
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs"),
            json!({"input": {"messages": []}}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(parse_body(&bytes).await["detail"]
        .as_str()
        .unwrap()
        .contains("input"));

    // unsupported stream_mode
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs"),
            json!({"input": "hi", "stream_mode": ["tools"]}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // invalid json
    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::POST)
            .uri("/api/threads")
            .header("content-type", "application/json")
            .body(Body::from("{not json"))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // missing thread
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri("/api/threads/thread_missing")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // idempotency key reuses finished run
    let mut req1 = json_req(
        Method::POST,
        &format!("/api/threads/{id}/runs/wait"),
        json!({"input": "keyed"}),
    );
    req1.headers_mut()
        .insert("idempotency-key", "abc".parse().unwrap());
    let (status, _, bytes) = send(&app, req1).await;
    assert_eq!(status, StatusCode::OK);
    let run_id = parse_body(&bytes).await["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut req2 = json_req(
        Method::POST,
        &format!("/api/threads/{id}/runs/wait"),
        json!({"input": "keyed"}),
    );
    req2.headers_mut()
        .insert("idempotency-key", "abc".parse().unwrap());
    let (status, _, bytes) = send(&app, req2).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_body(&bytes).await["run_id"], run_id.as_str());
    assert_eq!(provider.recorded_requests().len(), 1);

    // key reuse with different input -> 409
    let mut req3 = json_req(
        Method::POST,
        &format!("/api/threads/{id}/runs/wait"),
        json!({"input": "different"}),
    );
    req3.headers_mut()
        .insert("idempotency-key", "abc".parse().unwrap());
    let (status, _, _) = send(&app, req3).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn cancel_run_via_api() {
    let provider = Arc::new(MockProvider::new("mock-1").with_delay_ms(2000));
    provider.push_text("late");
    let (_d, app, state) = setup_with_provider(provider);
    let id = create_thread(&app, "cancel").await;
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs"),
            json!({"input": "slow"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let run_id = parse_body(&bytes).await["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    tokio::time::sleep(Duration::from_millis(60)).await;
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/{run_id}/cancel"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let _ = parse_body(&bytes).await;
    let done = state
        .manager
        .wait_run(&run_id, Some(Duration::from_secs(5)))
        .await
        .unwrap();
    assert_eq!(done.status, mortenx_core::RunStatus::Cancelled);
}

#[tokio::test]
async fn thread_export_json_and_markdown() {
    let (_d, app, _state) = setup();
    let id = create_thread(&app, "Exportable").await;
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/wait"),
            json!({"input": "hello export"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/export"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = parse_body(&bytes).await;
    assert_eq!(body["thread"]["title"], "Exportable");
    let roles: Vec<&str> = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["role"].as_str())
        .collect();
    assert!(roles.contains(&"user"), "{roles:?}");
    assert!(roles.contains(&"assistant"), "{roles:?}");
    assert_eq!(
        body["message_count"],
        body["messages"].as_array().unwrap().len()
    );
    assert_eq!(body["runs"].as_array().unwrap().len(), 1);

    let (status, headers, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/export?format=markdown"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/markdown"));
    let md = String::from_utf8(bytes).unwrap();
    assert!(md.contains("# Exportable"));
    assert!(md.contains("## User\n\nhello export"));
    assert!(md.contains("[mock] hello export"));

    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/export?format=pdf"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn thread_messages_list_pagination() {
    let (_d, app, _state) = setup();
    let id = create_thread(&app, "Messages").await;
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/wait"),
            json!({"input": "first question"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/messages"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = parse_body(&bytes).await;
    assert_eq!(body["thread_id"], id.as_str());
    assert!(body["total"].as_u64().unwrap() >= 2);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs.len() as u64, body["total"].as_u64().unwrap());
    assert!(msgs
        .iter()
        .any(|m| m["role"] == "user" && m["content"] == "first question"));
    assert!(msgs.iter().any(|m| m["role"] == "assistant"));

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{id}/messages?limit=1&offset=1"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page = parse_body(&bytes).await;
    assert_eq!(page["messages"].as_array().unwrap().len(), 1);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["total"], body["total"]);

    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri("/api/threads/thread_missing/messages")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn thread_fork_copies_messages_and_can_truncate() {
    let (_d, app, state) = setup();
    let id = create_thread(&app, "Source Thread").await;
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/wait"),
            json!({"input": "fork source message"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let all_messages = mortenx_runtime::visible_messages(state.store(), &id).unwrap();
    assert!(all_messages.len() >= 2);

    let (status, _, bytes) = send(
        &app,
        json_req(Method::POST, &format!("/api/threads/{id}/fork"), json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let fork = parse_body(&bytes).await;
    let fork_id = fork["thread_id"].as_str().unwrap().to_string();
    assert_ne!(fork_id, id);
    assert_eq!(fork["thread"]["title"], "Source Thread");
    assert_eq!(fork["source_thread_id"], id.as_str());
    assert_eq!(fork["message_count"], all_messages.len());
    assert_eq!(fork["thread"]["metadata"]["forked_from"], id.as_str());
    let (_, _, fork_msgs) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{fork_id}/messages"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let fork_msgs = parse_body(&fork_msgs).await;
    assert_eq!(fork_msgs["total"], all_messages.len());

    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/fork"),
            json!({"title": "Branch", "max_messages": 1}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let branch = parse_body(&bytes).await;
    assert_eq!(branch["thread"]["title"], "Branch");
    assert_eq!(branch["message_count"], 1);

    let (status, _, _) = send(
        &app,
        json_req(Method::POST, "/api/threads/thread_missing/fork", json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/fork"),
            json!({"max_messages": 0}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn global_search_finds_thread_titles_and_message_content() {
    let (_d, app, _state) = setup();
    let id = create_thread(&app, "Rust Roadmap Discussion").await;
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/wait"),
            json!({"input": "needle content inside message"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/search?q=roadmap")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = parse_body(&bytes).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["results"][0]["thread_id"], id.as_str());
    assert_eq!(body["results"][0]["matched_in"][0], "title");

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/search?q=NEEDLE")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = parse_body(&bytes).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["results"][0]["matched_in"][0], "message");
    assert!(body["results"][0]["snippet"]
        .as_str()
        .unwrap()
        .contains("needle"));

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/search?q=zzz-not-found")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_body(&bytes).await["total"], 0);

    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri("/api/search?q=")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn stats_endpoint_summarizes_workspace_usage() {
    let (_d, app, _state) = setup();
    let id = create_thread(&app, "Stats Thread").await;
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            &format!("/api/threads/{id}/runs/wait"),
            json!({"input": "count my tokens"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/stats")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body = parse_body(&bytes).await;
    assert_eq!(body["threads"], 1);
    assert_eq!(body["runs"]["total"], 1);
    assert_eq!(body["runs"]["by_status"]["success"], 1);
    assert_eq!(body["models"][0]["model_name"], "mock");
    assert!(body["events"].as_i64().unwrap() >= 1);
    assert!(body["checkpoints"].as_i64().unwrap() >= 1);
    assert_eq!(body["tokens"]["input"], 0);
}

#[tokio::test]
async fn auth_flow_and_agent_crud_endpoints() {
    let (_d, app, _state) = setup();
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            "/api/auth/register",
            json!({
                "username": "alice",
                "email": "alice@example.com",
                "password": "secret123",
                "display_name": "Alice"
            }),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let body = parse_body(&bytes).await;
    assert_eq!(body["user"]["username"], "alice");
    let token = body["token"].as_str().unwrap().to_string();
    assert!(!token.is_empty());

    // Duplicate registration is rejected.
    let (status, _, _) = send(
        &app,
        json_req(
            Method::POST,
            "/api/auth/register",
            json!({"username": "alice", "email": "a2@example.com", "password": "secret123"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Login by email.
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            "/api/auth/login",
            json!({"email": "alice@example.com", "password": "secret123"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let login = parse_body(&bytes).await;
    assert_eq!(login["user"]["username"], "alice");

    // /me with bearer token.
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/auth/me")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        parse_body(&bytes).await["user"]["email"],
        "alice@example.com"
    );

    // Logout invalidates the session token.
    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::POST)
            .uri("/api/auth/logout")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri("/api/auth/me")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Agents CRUD + ACP discovery endpoint.
    let (status, _, bytes) = send(
        &app,
        json_req(
            Method::POST,
            "/api/agents",
            json!({
                "name": "Proxy One",
                "description": "test",
                "kind": "proxy",
                "config": {"protocol": "acp", "command": "nonexistent-acp-cli"}
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let agent = parse_body(&bytes).await;
    let id = agent["id"].as_str().unwrap().to_string();
    assert_eq!(agent["kind"], "proxy");
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/agents")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!parse_body(&bytes).await["agents"]
        .as_array()
        .unwrap()
        .is_empty());
    let (status, _, _) = send(
        &app,
        json_req(
            Method::PATCH,
            &format!("/api/agents/{id}"),
            json!({"description": "updated"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/agents/discover-acp")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(parse_body(&bytes).await["candidates"].is_array());
    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/agents/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}
