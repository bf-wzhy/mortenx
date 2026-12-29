use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mortenx")
}

fn run_cli(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(bin())
        .args(args)
        .current_dir(dir)
        .output()
        .expect("failed to run mortenx binary")
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

#[test]
fn init_creates_config_and_handles_existing() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_cli(dir.path(), &["init"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(dir.path().join("config.yaml").exists());
    assert!(dir.path().join("skills").is_dir());
    assert!(stdout(&out).contains("Next steps"));

    let again = run_cli(dir.path(), &["init"]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("already exists"));

    let forced = run_cli(dir.path(), &["init", "--force"]);
    assert!(forced.status.success(), "{}", stderr(&forced));
}

#[test]
fn doctor_json_and_run_json() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());

    let doc = run_cli(dir.path(), &["doctor", "--json"]);
    assert!(doc.status.success(), "{}", stderr(&doc));
    let value: Value = serde_json::from_str(&stdout(&doc)).unwrap();
    assert_eq!(value["ok"], true);
    assert!(value["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["name"] == "config" && c["ok"] == true));

    // doctor fails without config
    let empty = tempfile::tempdir().unwrap();
    let missing = run_cli(empty.path(), &["doctor", "--json"]);
    assert!(!missing.status.success());
    let value: Value = serde_json::from_str(&stdout(&missing)).unwrap();
    assert_eq!(value["ok"], false);

    // run with mock provider
    let out = run_cli(dir.path(), &["run", "hello"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("[mock] hello"), "{}", stdout(&out));

    let out = run_cli(dir.path(), &["run", "hello json", "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["status"], "success");
    assert_eq!(value["assistant"], "[mock] hello json");
    assert!(value["thread_id"].as_str().unwrap().starts_with("thread_"));
}

#[test]
fn chat_repl_and_thread_commands() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());

    // interactive chat via piped stdin
    let mut child = Command::new(bin())
        .args(["chat"])
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"hi there\n/exit\n").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("[mock] hi there"));

    // threads commands
    let create = run_cli(dir.path(), &["threads", "create", "--title", "CLI Thread"]);
    assert!(create.status.success(), "{}", stderr(&create));
    let thread: Value = serde_json::from_str(&stdout(&create)).unwrap();
    let id = thread["id"].as_str().unwrap().to_string();

    let list = run_cli(dir.path(), &["threads", "list", "--json"]);
    assert!(list.status.success());
    let threads: Value = serde_json::from_str(&stdout(&list)).unwrap();
    assert!(threads
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["id"] == id.as_str()));

    let get = run_cli(dir.path(), &["threads", "get", &id]);
    assert!(get.status.success());
    assert!(stdout(&get).contains("CLI Thread"));

    let renamed = run_cli(dir.path(), &["threads", "rename", &id, "Renamed Thread"]);
    assert!(renamed.status.success(), "{}", stderr(&renamed));
    assert!(stdout(&renamed).contains("Renamed Thread"));
    let get = run_cli(dir.path(), &["threads", "get", &id]);
    assert!(stdout(&get).contains("Renamed Thread"));
    let empty = run_cli(dir.path(), &["threads", "rename", &id, "   "]);
    assert!(!empty.status.success());

    let del = run_cli(dir.path(), &["threads", "delete", &id]);
    assert!(del.status.success());
    let gone = run_cli(dir.path(), &["threads", "get", &id]);
    assert!(!gone.status.success());

    // skills commands
    let created = run_cli(
        dir.path(),
        &[
            "skills",
            "create",
            "Research",
            "--description",
            "Deep research",
            "--body",
            "Step one",
        ],
    );
    assert!(created.status.success(), "{}", stderr(&created));
    let list = run_cli(dir.path(), &["skills", "list", "--json"]);
    let skills: Value = serde_json::from_str(&stdout(&list)).unwrap();
    assert_eq!(skills.as_array().unwrap().len(), 1);
    assert_eq!(skills[0]["name"], "research");
    let show = run_cli(dir.path(), &["skills", "show", "research"]);
    assert!(show.status.success());
    let skill: Value = serde_json::from_str(&stdout(&show)).unwrap();
    assert_eq!(skill["body"], "Step one");
    let del = run_cli(dir.path(), &["skills", "delete", "research"]);
    assert!(del.status.success());
    let missing = run_cli(dir.path(), &["skills", "show", "research"]);
    assert!(!missing.status.success());
}

#[tokio::test]
async fn serve_starts_and_serves_health() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut child = Command::new(bin())
        .args(["serve", "--port", &port.to_string()])
        .current_dir(dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/health");
    let mut ok = false;
    for _ in 0..60 {
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                let value: Value = resp.json().await.unwrap();
                assert_eq!(value["status"], "ok");
                ok = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(ok, "server did not become healthy on port {port}");
}

#[test]
fn threads_export_markdown_json_and_file() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());
    let run = run_cli(dir.path(), &["run", "export me", "--json"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let run_json: Value = serde_json::from_str(&stdout(&run)).unwrap();
    let id = run_json["thread_id"].as_str().unwrap().to_string();

    let md = run_cli(dir.path(), &["threads", "export", &id]);
    assert!(md.status.success(), "{}", stderr(&md));
    let md_out = stdout(&md);
    assert!(md_out.contains("export me"), "{md_out}");
    assert!(md_out.contains("[mock] export me"), "{md_out}");

    let json_out = run_cli(dir.path(), &["threads", "export", &id, "--format", "json"]);
    assert!(json_out.status.success(), "{}", stderr(&json_out));
    let export: Value = serde_json::from_str(&stdout(&json_out)).unwrap();
    assert_eq!(export["thread"]["id"], id.as_str());
    assert!(export["message_count"].as_u64().unwrap() >= 2);

    let out_file = dir.path().join("exports").join("chat.md");
    let file_out = run_cli(
        dir.path(),
        &[
            "threads",
            "export",
            &id,
            "--output",
            out_file.to_str().unwrap(),
        ],
    );
    assert!(file_out.status.success(), "{}", stderr(&file_out));
    assert!(std::fs::read_to_string(&out_file)
        .unwrap()
        .contains("export me"));

    let bad = run_cli(dir.path(), &["threads", "export", &id, "--format", "pdf"]);
    assert!(!bad.status.success());
    assert!(stderr(&bad).contains("unsupported export format"));
}

#[test]
fn threads_messages_shows_history_and_pagination() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());
    let run = run_cli(dir.path(), &["run", "remember this", "--json"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let run_json: Value = serde_json::from_str(&stdout(&run)).unwrap();
    let id = run_json["thread_id"].as_str().unwrap().to_string();

    let out = run_cli(dir.path(), &["threads", "messages", &id]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("remember this"), "{text}");
    assert!(text.contains("[user]"), "{text}");
    assert!(text.contains("[assistant]"), "{text}");

    let json_out = run_cli(
        dir.path(),
        &[
            "threads", "messages", &id, "--limit", "1", "--offset", "1", "--json",
        ],
    );
    assert!(json_out.status.success(), "{}", stderr(&json_out));
    let page: Value = serde_json::from_str(&stdout(&json_out)).unwrap();
    assert_eq!(page["messages"].as_array().unwrap().len(), 1);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert!(page["total"].as_u64().unwrap() >= 2);
}

#[test]
fn threads_fork_creates_new_thread_with_truncated_context() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());
    let run = run_cli(dir.path(), &["run", "fork context", "--json"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let run_json: Value = serde_json::from_str(&stdout(&run)).unwrap();
    let source_id = run_json["thread_id"].as_str().unwrap().to_string();

    let fork = run_cli(
        dir.path(),
        &[
            "threads",
            "fork",
            &source_id,
            "--title",
            "Fork Branch",
            "--max-messages",
            "2",
            "--json",
        ],
    );
    assert!(fork.status.success(), "{}", stderr(&fork));
    let value: Value = serde_json::from_str(&stdout(&fork)).unwrap();
    let fork_id = value["thread_id"].as_str().unwrap().to_string();
    assert_ne!(fork_id, source_id);
    assert_eq!(value["thread"]["title"], "Fork Branch");
    assert_eq!(value["source_thread_id"], source_id.as_str());
    assert_eq!(value["message_count"], 2);
    assert_eq!(
        value["thread"]["metadata"]["forked_from"],
        source_id.as_str()
    );

    let get = run_cli(dir.path(), &["threads", "get", &fork_id]);
    assert!(get.status.success());
    assert!(stdout(&get).contains("Fork Branch"));
    let source = run_cli(dir.path(), &["threads", "get", &source_id]);
    assert!(source.status.success());

    let bad = run_cli(
        dir.path(),
        &["threads", "fork", &source_id, "--max-messages", "0"],
    );
    assert!(!bad.status.success());
}

#[test]
fn search_command_finds_title_and_message_content() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());
    let run = run_cli(dir.path(), &["run", "unique searchable payload", "--json"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let run_json: Value = serde_json::from_str(&stdout(&run)).unwrap();
    let id = run_json["thread_id"].as_str().unwrap().to_string();
    let rename = run_cli(
        dir.path(),
        &["threads", "rename", &id, "Search Title Alpha"],
    );
    assert!(rename.status.success());

    let title = run_cli(dir.path(), &["search", "alpha", "--json"]);
    assert!(title.status.success(), "{}", stderr(&title));
    let value: Value = serde_json::from_str(&stdout(&title)).unwrap();
    assert_eq!(value["total"], 1);
    assert_eq!(value["results"][0]["thread_id"], id.as_str());
    assert_eq!(value["results"][0]["matched_in"][0], "title");

    let content = run_cli(dir.path(), &["search", "PAYLOAD", "--json"]);
    assert!(content.status.success(), "{}", stderr(&content));
    let value: Value = serde_json::from_str(&stdout(&content)).unwrap();
    assert_eq!(value["total"], 1);
    assert_eq!(value["results"][0]["matched_in"][0], "message");
    assert!(value["results"][0]["snippet"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("payload"));

    let text = run_cli(dir.path(), &["search", "payload"]);
    assert!(text.status.success());
    assert!(stdout(&text).contains(&id));
    let none = run_cli(dir.path(), &["search", "definitely-missing"]);
    assert!(none.status.success());
    assert!(stdout(&none).contains("no matches"));
}

#[test]
fn stats_command_reports_workspace_summary() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());
    let run = run_cli(dir.path(), &["run", "stats please"]);
    assert!(run.status.success(), "{}", stderr(&run));

    let out = run_cli(dir.path(), &["stats", "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let stats: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(stats["threads"], 1);
    assert_eq!(stats["runs"]["total"], 1);
    assert_eq!(stats["runs"]["by_status"]["success"], 1);
    assert_eq!(stats["models"][0]["model_name"], "mock");

    let text = run_cli(dir.path(), &["stats"]);
    assert!(text.status.success());
    let rendered = stdout(&text);
    assert!(rendered.contains("threads:  1"), "{rendered}");
    assert!(rendered.contains("model mock"), "{rendered}");
}

#[test]
fn tasks_cli_create_list_trigger_delete() {
    let dir = tempfile::tempdir().unwrap();
    assert!(run_cli(dir.path(), &["init"]).status.success());

    let created = run_cli(
        dir.path(),
        &[
            "tasks",
            "create",
            "Daily Check",
            "--schedule",
            "every 60s",
            "--prompt",
            "run scheduled prompt",
            "--json",
        ],
    );
    assert!(created.status.success(), "{}", stderr(&created));
    let task: Value = serde_json::from_str(&stdout(&created)).unwrap();
    let task_id = task["id"].as_str().unwrap().to_string();
    assert_eq!(task["name"], "Daily Check");
    assert_eq!(task["enabled"], true);
    assert_eq!(task["prompt"], "run scheduled prompt");

    let list = run_cli(dir.path(), &["tasks", "list", "--json"]);
    assert!(list.status.success(), "{}", stderr(&list));
    let tasks: Value = serde_json::from_str(&stdout(&list)).unwrap();
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["id"], task_id.as_str());

    let text = run_cli(dir.path(), &["tasks", "list"]);
    assert!(text.status.success());
    assert!(stdout(&text).contains("Daily Check"));

    let triggered = run_cli(dir.path(), &["tasks", "trigger", &task_id, "--json"]);
    assert!(triggered.status.success(), "{}", stderr(&triggered));
    let result: Value = serde_json::from_str(&stdout(&triggered)).unwrap();
    assert_eq!(result["task_id"], task_id.as_str());
    assert!(result["run_id"].as_str().unwrap().starts_with("run_"));
    assert!(result["thread_id"].as_str().unwrap().starts_with("thread_"));

    let empty = run_cli(
        dir.path(),
        &[
            "tasks",
            "create",
            "Empty Prompt",
            "--schedule",
            "every 60s",
            "--json",
        ],
    );
    assert!(empty.status.success());
    let empty_task: Value = serde_json::from_str(&stdout(&empty)).unwrap();
    let empty_id = empty_task["id"].as_str().unwrap();
    let bad_trigger = run_cli(dir.path(), &["tasks", "trigger", empty_id]);
    assert!(!bad_trigger.status.success());
    assert!(stderr(&bad_trigger).contains("no prompt"));

    let deleted = run_cli(dir.path(), &["tasks", "delete", &task_id]);
    assert!(deleted.status.success());
    let list = run_cli(dir.path(), &["tasks", "list", "--json"]);
    let tasks: Value = serde_json::from_str(&stdout(&list)).unwrap();
    assert!(!tasks
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["id"] == task_id.as_str()));
}
