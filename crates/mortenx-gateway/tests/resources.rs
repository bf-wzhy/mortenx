use std::sync::Arc;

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
    provider: mock
    model: mock-1
default_model: mock
"#,
    )
    .unwrap()
}

fn setup_with(provider: Arc<dyn ModelProvider>) -> (tempfile::TempDir, Router, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let manager = RunManager::new(test_config(), dir.path()).unwrap();
    let factory: ProviderFactory = Arc::new(move |_cfg: &ModelConfig| Ok(provider.clone()));
    let manager = Arc::new(manager.with_provider_factory(factory));
    let state = AppState::new(manager);
    let app = build_router(state.clone());
    (dir, app, state)
}

fn setup() -> (tempfile::TempDir, Router, AppState) {
    setup_with(Arc::new(MockProvider::new("mock-1")))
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

fn req_json(method: Method, uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|e| panic!("bad json: {e}: {}", String::from_utf8_lossy(bytes)))
}

async fn create_thread(app: &Router) -> String {
    let (status, _, bytes) = send(app, req_json(Method::POST, "/api/threads", json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    parse(&bytes)["thread_id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn uploads_json_and_multipart_are_sandboxed() {
    let (_d, app, state) = setup();
    let tid = create_thread(&app).await;
    // JSON single file with traversal-ish name
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/threads/{tid}/uploads"),
            json!({"name": "../evil.txt", "content": "hello upload"}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let body = parse(&bytes);
    assert_eq!(body["files"][0]["name"], "evil.txt");
    assert_eq!(body["files"][0]["size"], 12);
    let uploads_dir = state.paths.thread_uploads(&tid).unwrap();
    assert_eq!(
        std::fs::read_to_string(uploads_dir.join("evil.txt")).unwrap(),
        "hello upload"
    );
    assert!(!state.paths.project_root().join("evil.txt").exists());

    // JSON files array, duplicate name gets unique suffix
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/threads/{tid}/uploads"),
            json!({"files": [{"name": "evil.txt", "content": "second"}]}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["files"][0]["name"], "evil-1.txt");

    // multipart
    let boundary = "----mortenxboundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"../mp.txt\"\r\nContent-Type: text/plain\r\n\r\nmultipart body\r\n--{boundary}--\r\n"
    );
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/threads/{tid}/uploads"))
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(multipart))
            .unwrap(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let body = parse(&bytes);
    assert_eq!(body["files"][0]["name"], "mp.txt");
    assert_eq!(
        std::fs::read_to_string(uploads_dir.join("mp.txt")).unwrap(),
        "multipart body"
    );

    // list
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{tid}/uploads"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["uploads"].as_array().unwrap().len(), 3);

    // empty / invalid upload rejected
    let (status, _, _) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/threads/{tid}/uploads"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn artifacts_list_read_download_after_tool_run() {
    let provider = Arc::new(MockProvider::new("mock-1"));
    provider.push_tool_calls(vec![mortenx_core::ToolCall::new(
        "c1",
        "write_file",
        json!({"path": "reports/out.txt", "content": "artifact data"}),
    )]);
    provider.push_text("written");
    let (_d, app, state) = setup_with(provider);
    let tid = create_thread(&app).await;
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/threads/{tid}/runs/wait"),
            json!({"input": "create report"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["status"], "success");

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{tid}/artifacts"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = parse(&bytes);
    let paths: Vec<&str> = list["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["path"].as_str().unwrap())
        .collect();
    assert!(paths.contains(&"reports/out.txt"), "{paths:?}");

    let (status, headers, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{tid}/artifacts/reports/out.txt"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get("content-type").unwrap(),
        "text/plain; charset=utf-8"
    );
    assert_eq!(String::from_utf8(bytes).unwrap(), "artifact data");

    let (status, headers, bytes) = send(
        &app,
        Request::builder()
            .uri(format!(
                "/api/threads/{tid}/artifacts/reports/out.txt/download"
            ))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("out.txt"));
    assert_eq!(String::from_utf8(bytes).unwrap(), "artifact data");

    // traversal attempt is rejected
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{tid}/artifacts/..%2F..%2Fsecret.txt"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(
        status == StatusCode::BAD_REQUEST
            || status == StatusCode::NOT_FOUND
            || status == StatusCode::UNPROCESSABLE_ENTITY
    );
    let _ = state;
}

#[tokio::test]
async fn skills_crud_and_export() {
    let (_d, app, _state) = setup();
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/skills")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["skills"].as_array().unwrap().len(), 0);

    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/skills",
            json!({"name": "Research", "description": "Deep research", "body": "Step 1\nStep 2", "allowed_tools": ["grep"]}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let created = parse(&bytes);
    assert_eq!(created["name"], "research");
    assert_eq!(created["body"], "Step 1\nStep 2");

    // duplicate -> 409
    let (status, _, _) = send(
        &app,
        req_json(
            Method::POST,
            "/api/skills",
            json!({"name": "research", "body": "x"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/skills/research")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["description"], "Deep research");

    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::PATCH,
            "/api/skills/research",
            json!({"description": "Updated desc", "body": "New body"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated = parse(&bytes);
    assert_eq!(updated["description"], "Updated desc");
    assert_eq!(updated["body"], "New body");

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/skills/research/export")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("name: research"));
    assert!(text.contains("New body"));

    // raw SKILL.md creation
    let (_status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/skills",
            json!({"name": "ignored", "markdown": "---\nname: planner\ndescription: Plan things\n---\n\nPlan carefully."}),
        ),
    )
    .await;
    assert_eq!(_status, StatusCode::OK);
    assert_eq!(parse(&bytes)["name"], "planner");

    let (_status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/skills")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["skills"].as_array().unwrap().len(), 2);

    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri("/api/skills/research")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri("/api/skills/research")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn memory_crud_search_and_disable() {
    let (_d, app, state) = setup();
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/memory")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["memories"].as_array().unwrap().len(), 0);

    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/memory",
            json!({"content": "User loves Rust", "category": "preference"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entry = parse(&bytes);
    let id = entry["id"].as_str().unwrap().to_string();
    assert_eq!(entry["category"], "preference");
    // duplicate dedupe
    let (_, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/memory",
            json!({"content": "User loves Rust"}),
        ),
    )
    .await;
    assert_eq!(parse(&bytes)["id"], id.as_str());

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/memory/search?q=rust")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["memories"].as_array().unwrap().len(), 1);

    // persisted to disk
    let mem_path = state.paths.project_root().join(".mortenx/memory.json");
    assert!(std::fs::read_to_string(mem_path)
        .unwrap()
        .contains("User loves Rust"));

    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/memory/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/memory")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["memories"].as_array().unwrap().len(), 0);

    // disabled memory -> 503
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = test_config();
    cfg.memory.enabled = false;
    let manager = Arc::new(RunManager::new(cfg, dir.path()).unwrap());
    let state2 = AppState::new(manager);
    let app2 = build_router(state2);
    let (status, _, _) = send(
        &app2,
        Request::builder()
            .uri("/api/memory")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn projects_documents_archive_and_trash_flow() {
    let (_d, app, _state) = setup();
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/projects",
            json!({"name": "Research", "description": "desc", "instructions": "be brief"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let project = parse(&bytes);
    let pid = project["id"].as_str().unwrap().to_string();
    assert_eq!(project["status"], "active");

    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::PATCH,
            &format!("/api/projects/{pid}"),
            json!({"description": "new desc"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["description"], "new desc");

    // archive hides from default list
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid}/archive"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["status"], "archived");
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/projects")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["projects"].as_array().unwrap().len(), 0);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/projects?include_archived=true")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["projects"].as_array().unwrap().len(), 1);
    let (_, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid}/restore"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(parse(&bytes)["status"], "active");

    // documents
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid}/documents"),
            json!({"name": "notes.md", "content": "First line\nSecond line"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let doc = parse(&bytes);
    let did = doc["id"].as_str().unwrap().to_string();
    assert_eq!(doc["summary"], "First line");
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}/documents"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["documents"].as_array().unwrap().len(), 1);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}/documents/{did}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["content"], "First line\nSecond line");

    // trash document
    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/projects/{pid}/documents/{did}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/trash")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let trash = parse(&bytes);
    assert_eq!(trash["documents"].as_array().unwrap().len(), 1);
    let (status, _, _) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/trash/documents/{did}/restore"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/trash")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["documents"].as_array().unwrap().len(), 0);

    // delete project to trash then purge all
    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/projects/{pid}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/trash")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["projects"].as_array().unwrap().len(), 1);
    let (status, _, bytes) =
        send(&app, req_json(Method::POST, "/api/trash/purge", json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["purged_projects"], 1);
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn scheduled_tasks_crud_and_trigger() {
    let provider = Arc::new(MockProvider::new("mock-1"));
    provider.push_text("scheduled run done");
    let (_d, app, state) = setup_with(provider);
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/scheduled-tasks",
            json!({"name": "daily", "schedule": "0 9 * * *", "prompt": "summarize news", "enabled": true}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let task = parse(&bytes);
    let id = task["id"].as_str().unwrap().to_string();
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/scheduled-tasks")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["tasks"].as_array().unwrap().len(), 1);

    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::PATCH,
            &format!("/api/scheduled-tasks/{id}"),
            json!({"name": "weekly", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated = parse(&bytes);
    assert_eq!(updated["name"], "weekly");
    assert_eq!(updated["enabled"], false);

    // trigger runs immediately
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/scheduled-tasks/{id}/trigger"),
            json!({}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let trig = parse(&bytes);
    let run_id = trig["run_id"].as_str().unwrap().to_string();
    let done = state
        .manager
        .wait_run(&run_id, Some(std::time::Duration::from_secs(5)))
        .await
        .unwrap();
    assert_eq!(done.status, mortenx_core::RunStatus::Success);

    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/scheduled-tasks/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Request::builder()
            .uri(format!("/api/scheduled-tasks/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn project_threads_and_shared_uploads_flow() {
    let (_d, app, state) = setup();
    // Create project and standalone thread.
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/projects",
            json!({"name": "SharedProj", "description": "shared data"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pid = parse(&bytes)["id"].as_str().unwrap().to_string();
    let tid = create_thread(&app).await;

    // Assign existing thread to the project.
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid}/threads"),
            json!({"thread_id": tid}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let body = parse(&bytes);
    assert_eq!(body["thread"]["project_id"], pid);
    assert_eq!(body["thread_id"], tid);

    // Create a new thread directly inside the project.
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid}/threads"),
            json!({"title": "In project"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let new_tid = parse(&bytes)["thread_id"].as_str().unwrap().to_string();

    // List project threads.
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}/threads"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let listed = parse(&bytes);
    assert_eq!(listed["threads"].as_array().unwrap().len(), 2);

    // Upload JSON file into project shared data area.
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid}/uploads"),
            json!({"name": "../plan.md", "content": "shared knowledge"}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let uploaded = parse(&bytes);
    assert_eq!(uploaded["files"][0]["name"], "plan.md");
    assert_eq!(uploaded["files"][0]["path"], "shared/plan.md");
    assert_eq!(uploaded["files"][0]["size"], 16);
    let shared_dir = state.paths.project_shared(&pid).unwrap();
    assert_eq!(
        std::fs::read_to_string(shared_dir.join("plan.md")).unwrap(),
        "shared knowledge"
    );
    let upload_id = uploaded["files"][0]["id"].as_str().unwrap().to_string();

    // Upload a multipart file with a duplicate name -> unique suffix.
    let boundary = "----projboundary";
    let multipart = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"plan.md\"\r\nContent-Type: text/markdown\r\n\r\nsecond copy\r\n--{boundary}--\r\n"
    );
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/projects/{pid}/uploads"))
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(multipart))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["files"][0]["name"], "plan-1.md");

    // List project uploads.
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}/uploads"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["uploads"].as_array().unwrap().len(), 2);

    // Every thread in the project sees the shared area via its artifacts.
    for thread_id in [&tid, &new_tid] {
        let (status, _, bytes) = send(
            &app,
            Request::builder()
                .uri(format!("/api/threads/{thread_id}/artifacts"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let artifacts = parse(&bytes);
        assert!(artifacts["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["path"] == "shared/plan.md"));
        let (status, _, bytes) = send(
            &app,
            Request::builder()
                .uri(format!("/api/threads/{thread_id}/artifacts/shared/plan.md"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(String::from_utf8(bytes).unwrap(), "shared knowledge");
    }

    // Delete an upload removes record and file.
    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/projects/{pid}/uploads/{upload_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!shared_dir.join("plan.md").exists());

    // Remove thread from project.
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/projects/{pid}/threads/{tid}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["removed"], true);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}/threads"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["threads"].as_array().unwrap().len(), 1);

    // Move semantics: assigning a thread to another project moves it out of the old one.
    let (status, _, bytes) = send(
        &app,
        req_json(Method::POST, "/api/projects", json!({"name": "SecondProj"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let pid2 = parse(&bytes)["id"].as_str().unwrap().to_string();
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid2}/threads"),
            json!({"thread_id": new_tid}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["thread"]["project_id"], pid2);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid}/threads"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(parse(&bytes)["threads"].as_array().unwrap().len(), 0);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/projects/{pid2}/threads"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let moved = parse(&bytes);
    assert_eq!(moved["threads"].as_array().unwrap().len(), 1);
    assert_eq!(moved["threads"][0]["id"], new_tid);

    // The moved thread now sees the new project's shared workspace, not the old one.
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{new_tid}/artifacts"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(parse(&bytes)["artifacts"].as_array().unwrap().is_empty());
    let (status, _, _) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/projects/{pid2}/uploads"),
            json!({"name": "moved.txt", "content": "new project data"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/threads/{new_tid}/artifacts/shared/moved.txt"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(String::from_utf8(bytes).unwrap(), "new project data");
}

#[tokio::test]
async fn knowledge_base_crud_files_tree_and_path_safety() {
    let (_d, app, _state) = setup();
    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            "/api/knowledge-bases",
            json!({"name": "Architecture Docs", "description": "Design notes"}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let kb = parse(&bytes);
    let id = kb["id"].as_str().unwrap().to_string();

    let (status, _, bytes) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/knowledge-bases/{id}/files"),
            json!({"path": "guides/start.md", "content": "# Start\nHello KB"}),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let (status, _, _) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/knowledge-bases/{id}/files"),
            json!({"path": "README.md", "content": "root"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/knowledge-bases/{id}/files"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let files = parse(&bytes);
    let paths: Vec<&str> = files["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec!["README.md", "guides", "guides/start.md"]);

    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/knowledge-bases/{id}/files/guides/start.md"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(parse(&bytes)["content"]
        .as_str()
        .unwrap()
        .contains("Hello KB"));

    // Path traversal is rejected.
    let (status, _, _) = send(
        &app,
        req_json(
            Method::POST,
            &format!("/api/knowledge-bases/{id}/files"),
            json!({"path": "../escape.txt", "content": "x"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/knowledge-bases/{id}/files/README.md"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri(format!("/api/knowledge-bases/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&bytes)["knowledge_base"]["file_count"], 1);

    let (status, _, _) = send(
        &app,
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/knowledge-bases/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, bytes) = send(
        &app,
        Request::builder()
            .uri("/api/knowledge-bases")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(parse(&bytes)["knowledge_bases"]
        .as_array()
        .unwrap()
        .is_empty());
}
