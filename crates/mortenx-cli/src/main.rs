use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use futures::StreamExt;
use mortenx_core::config::parse_config_str;
use mortenx_core::{AppConfig, MortenxError, Result, RunStatus};
use mortenx_gateway::state::AppState;
use mortenx_harness::skills::{normalize_skill_name, Skill, SkillStore};
use mortenx_runtime::{NewThread, RunCreateRequest, RunManager, RunRequestConfig};
use serde_json::{json, Value};

const DEFAULT_CONFIG_YAML: &str = r#"# mortenx configuration
config_version: 1

server:
  host: "127.0.0.1"
  port: 8001
  api_key: null
  cors_origins: ["http://localhost:3000", "http://127.0.0.1:3000"]

log_level: info

models:
  - name: "mock"
    display_name: "Mock Model (offline echo)"
    provider: "mock"
    model: "mock-1"
    max_tokens: 4096
    temperature: 0.7
    supports_tools: true
  # Configure a real OpenAI-compatible provider and set default_model to use it:
  # - name: "deepseek"
  #   provider: "openai"
  #   model: "deepseek-chat"
  #   base_url: "https://api.deepseek.com/v1"
  #   api_key: "$DEEPSEEK_API_KEY"
  #   supports_tools: true

default_model: "mock"

agent:
  name: "lead_agent"
  max_turns: 50
  max_output_tokens: 8192
  tool_output_max_bytes: 16384
  plan_mode: false

tools:
  shell_enabled: false
  shell_timeout_secs: 30
  approval_mode: "auto"
  max_result_bytes: 16384

sandbox:
  root: ".mortenx/workspace"
  allow_symlinks: false

memory:
  enabled: true
  path: ".mortenx/memory.json"
  max_entries: 200
  inject_top_k: 8

skills:
  enabled: true
  dirs: ["skills"]

subagents:
  enabled: true
  max_concurrent: 3
  max_turns: 20

summarization:
  enabled: true
  max_context_tokens: 64000
  keep_last_messages: 6

loop_detection:
  enabled: true
  max_repeated_calls: 3
  window: 12

token_budget:
  enabled: false
  max_tokens: 200000
  warn_threshold: 0.8
  hard_stop_threshold: 1.0

storage:
  backend: "sqlite"
  path: ".mortenx/mortenx.db"

mcp:
  servers: []

scheduler:
  enabled: true
  poll_interval_secs: 15

projects:
  trash_retention_days: 30
  shelf_index_max_entries: 20
  shelf_index_max_bytes: 4096
"#;

#[derive(Parser, Debug)]
#[command(
    name = "mortenx",
    version,
    about = "Rust agent harness SDK and platform application"
)]
struct Cli {
    /// Project root directory (defaults to current directory)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    /// Path to config.yaml (defaults to <root>/config.yaml)
    #[arg(long, global = true, env = "MORTENX_CONFIG")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create config.yaml and the skills directory
    Init {
        /// Overwrite an existing config.yaml
        #[arg(long)]
        force: bool,
    },
    /// Check configuration, model providers, storage and sandbox
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Start the HTTP/SSE gateway server
    Serve {
        /// Override server.host
        #[arg(long)]
        host: Option<String>,
        /// Override server.port
        #[arg(long)]
        port: Option<u16>,
        /// Override server.api_key
        #[arg(long)]
        api_key: Option<String>,
    },
    /// Run one message through an agent and print the answer
    Run {
        message: String,
        /// Reuse an existing thread id
        #[arg(long)]
        thread: Option<String>,
        /// Override model name
        #[arg(long)]
        model: Option<String>,
        /// Print JSON result instead of text
        #[arg(long)]
        json: bool,
        /// Timeout seconds
        #[arg(long, default_value_t = 300)]
        timeout: u64,
    },
    /// Start an interactive terminal chat
    Chat {
        #[arg(long)]
        thread: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
    /// Show workspace usage statistics
    Stats {
        #[arg(long)]
        json: bool,
    },
    /// Search thread titles and message content
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Manage threads
    Threads {
        #[command(subcommand)]
        command: ThreadsCommand,
    },
    /// Manage skills
    Skills {
        #[command(subcommand)]
        command: SkillsCommand,
    },
    /// Manage scheduled tasks
    Tasks {
        #[command(subcommand)]
        command: TasksCommand,
    },
}

#[derive(Subcommand, Debug)]
enum TasksCommand {
    /// List scheduled tasks
    List {
        #[arg(long)]
        json: bool,
    },
    /// Create a scheduled task
    Create {
        name: String,
        /// Schedule expression, e.g. "every 60s"
        #[arg(long)]
        schedule: String,
        #[arg(long, default_value = "")]
        prompt: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long)]
        thread: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        json: bool,
    },
    /// Delete a scheduled task
    Delete { id: String },
    /// Trigger a scheduled task immediately
    Trigger {
        id: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ThreadsCommand {
    /// List threads
    List {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long)]
        search: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Create a thread
    Create {
        #[arg(long)]
        title: Option<String>,
    },
    /// Show a thread as JSON
    Get { id: String },
    /// Rename a thread
    Rename { id: String, title: String },
    /// Fork a thread from its latest checkpoint
    Fork {
        id: String,
        #[arg(long)]
        title: Option<String>,
        /// Keep only the first N messages
        #[arg(long)]
        max_messages: Option<usize>,
        #[arg(long)]
        json: bool,
    },
    /// Show non-hidden messages from the latest checkpoint
    Messages {
        id: String,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long)]
        json: bool,
    },
    /// Export a thread as Markdown or JSON
    Export {
        id: String,
        /// Output format: markdown or json
        #[arg(long, default_value = "markdown")]
        format: String,
        /// Write to a file instead of stdout
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Delete a thread and its files
    Delete { id: String },
}

#[derive(Subcommand, Debug)]
enum SkillsCommand {
    /// List discovered skills
    List {
        #[arg(long)]
        json: bool,
    },
    /// Show a skill
    Show { name: String },
    /// Create a skill
    Create {
        name: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        body: String,
    },
    /// Delete a skill
    Delete { name: String },
}

struct Env {
    root: PathBuf,
    config_path: PathBuf,
}

impl Env {
    fn new(cli_root: Option<PathBuf>, cli_config: Option<PathBuf>) -> Result<Self> {
        let root = cli_root
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let root = root.canonicalize().unwrap_or(root);
        let config_path = match cli_config {
            Some(p) if p.is_absolute() => p,
            Some(p) => std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(p),
            None => root.join("config.yaml"),
        };
        Ok(Self { root, config_path })
    }

    fn load_config(&self) -> Result<AppConfig> {
        if !self.config_path.exists() {
            return Err(MortenxError::Config(format!(
                "config file not found at {}; run `mortenx init` first or pass --config",
                self.config_path.display()
            )));
        }
        mortenx_core::load_config(&self.config_path)
            .map_err(|e| MortenxError::Config(e.to_string()))
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<ExitCode> {
    let env = Env::new(cli.root, cli.config)?;
    match cli.command {
        Commands::Init { force } => cmd_init(&env, force).await,
        Commands::Doctor { json } => cmd_doctor(&env, json).await,
        Commands::Serve {
            host,
            port,
            api_key,
        } => cmd_serve(&env, host, port, api_key).await,
        Commands::Run {
            message,
            thread,
            model,
            json,
            timeout,
        } => cmd_run(&env, &message, thread, model, json, timeout).await,
        Commands::Chat { thread, model } => cmd_chat(&env, thread, model).await,
        Commands::Stats { json } => cmd_stats(&env, json).await,
        Commands::Search { query, limit, json } => cmd_search(&env, &query, limit, json).await,
        Commands::Threads { command } => cmd_threads(&env, command).await,
        Commands::Skills { command } => cmd_skills(&env, command).await,
        Commands::Tasks { command } => cmd_tasks(&env, command).await,
    }
}

async fn cmd_init(env: &Env, force: bool) -> Result<ExitCode> {
    if env.config_path.exists() && !force {
        return Err(MortenxError::Conflict(format!(
            "{} already exists (use --force to overwrite)",
            env.config_path.display()
        )));
    }
    if let Some(parent) = env.config_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Validate template before writing.
    parse_config_str(DEFAULT_CONFIG_YAML).map_err(|e| MortenxError::Config(e.to_string()))?;
    std::fs::write(&env.config_path, DEFAULT_CONFIG_YAML)?;
    std::fs::create_dir_all(env.root.join("skills"))?;
    std::fs::create_dir_all(env.root.join(".mortenx"))?;
    println!("wrote {}", env.config_path.display());
    println!("created {}", env.root.join("skills").display());
    println!();
    println!("Next steps:");
    println!("  mortenx doctor");
    println!("  mortenx run \"hello\"");
    println!("  mortenx serve");
    Ok(ExitCode::SUCCESS)
}

async fn cmd_doctor(env: &Env, json_out: bool) -> Result<ExitCode> {
    let mut checks: Vec<(String, bool, String)> = Vec::new();
    let config = match env.load_config() {
        Ok(c) => {
            checks.push(("config".into(), true, env.config_path.display().to_string()));
            c
        }
        Err(e) => {
            checks.push(("config".into(), false, e.to_string()));
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": false,
                        "checks": checks.iter().map(|(n, ok, d)| json!({"name": n, "ok": ok, "detail": d})).collect::<Vec<_>>()
                    }))?
                );
            } else {
                println!("FAIL config: {e}");
            }
            return Ok(ExitCode::FAILURE);
        }
    };
    match config.validate() {
        Ok(()) => checks.push(("config_validate".into(), true, "ok".into())),
        Err(e) => checks.push(("config_validate".into(), false, e.to_string())),
    }
    let mut warnings = Vec::new();
    if config.models.is_empty() {
        checks.push(("models".into(), false, "no models configured".into()));
    } else {
        checks.push((
            "models".into(),
            true,
            format!("{} configured", config.models.len()),
        ));
        for m in &config.models {
            if m.provider != "mock" && m.api_key.as_deref().unwrap_or("").is_empty() {
                warnings.push(format!("model `{}` has no api_key configured", m.name));
            }
        }
    }
    // Storage writable
    let db_path = config.resolve_path(&env.root, &config.storage.path);
    let storage_ok = match db_path.parent() {
        Some(parent) => std::fs::create_dir_all(parent)
            .map(|_| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&db_path)
                    .map(|_| ())
            })
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| e.to_string())),
        None => Err("invalid storage path".into()),
    };
    match storage_ok {
        Ok(()) => checks.push(("storage".into(), true, db_path.display().to_string())),
        Err(e) => checks.push(("storage".into(), false, e)),
    }
    // Sandbox writable
    let ws_dir = config.resolve_path(&env.root, &config.sandbox.root);
    match mortenx_harness::Workspace::new(&ws_dir) {
        Ok(_) => checks.push(("sandbox".into(), true, ws_dir.display().to_string())),
        Err(e) => checks.push(("sandbox".into(), false, e.to_string())),
    }
    // Skills
    let skill_store = SkillStore::from_config(&config.skills, &env.root);
    let skills = skill_store.list();
    checks.push((
        "skills".into(),
        true,
        format!(
            "{} discovered in {} dir(s)",
            skills.len(),
            skill_store.dirs().len()
        ),
    ));
    // Memory
    if config.memory.enabled {
        let mem_path = env.root.join(&config.memory.path);
        let ok = mem_path
            .parent()
            .map(|p| std::fs::create_dir_all(p).is_ok())
            .unwrap_or(true);
        checks.push(("memory".into(), ok, mem_path.display().to_string()));
    } else {
        checks.push(("memory".into(), true, "disabled".into()));
    }
    let all_ok = checks.iter().all(|(_, ok, _)| *ok);

    if json_out {
        let out = json!({
            "ok": all_ok,
            "root": env.root,
            "config": env.config_path,
            "checks": checks.iter().map(|(n, ok, d)| json!({"name": n, "ok": ok, "detail": d})).collect::<Vec<_>>(),
            "warnings": warnings,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        for (name, ok, detail) in &checks {
            println!(
                "{} {:<18} {}",
                if *ok { "OK  " } else { "FAIL" },
                name,
                detail
            );
        }
        for w in &warnings {
            println!("WARN {w}");
        }
        println!();
        println!(
            "{}",
            if all_ok {
                "all checks passed"
            } else {
                "some checks failed"
            }
        );
    }
    Ok(if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

async fn cmd_serve(
    env: &Env,
    host: Option<String>,
    port: Option<u16>,
    api_key: Option<String>,
) -> Result<ExitCode> {
    let mut config = env.load_config()?;
    if let Some(h) = host {
        config.server.host = h;
    }
    if let Some(p) = port {
        config.server.port = p;
    }
    if let Some(k) = api_key {
        config.server.api_key = Some(k);
    }
    init_tracing(&config.log_level);
    let manager = Arc::new(RunManager::new(config.clone(), &env.root)?);
    let _scheduler = if config.scheduler.enabled {
        Some(mortenx_runtime::spawn_scheduler(manager.clone()))
    } else {
        None
    };
    let state = AppState::new(manager);
    println!(
        "mortenx gateway listening on http://{}:{}",
        config.server.host, config.server.port
    );
    mortenx_gateway::serve(state).await?;
    Ok(ExitCode::SUCCESS)
}

fn init_tracing(level: &str) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn visible_messages_from_output(output: &Value) -> Vec<mortenx_core::Message> {
    output
        .get("messages")
        .cloned()
        .and_then(|v| serde_json::from_value::<Vec<mortenx_core::Message>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|m| !m.hidden)
        .collect()
}

async fn run_message(
    env: &Env,
    thread_id: Option<String>,
    message: &str,
    model: Option<String>,
    timeout_secs: u64,
) -> Result<(
    String,
    mortenx_runtime::RunRecord,
    Vec<mortenx_core::Message>,
)> {
    let config = env.load_config()?;
    let manager = Arc::new(RunManager::new(config, &env.root)?);
    let thread_id = match thread_id {
        Some(id) => {
            manager.store().get_thread(&id)?;
            id
        }
        None => manager.create_thread(NewThread::default())?.id,
    };
    let mut configurable = HashMap::new();
    if let Some(m) = &model {
        configurable.insert("model_name".to_string(), json!(m));
    }
    let req = RunCreateRequest {
        input: json!({"messages": [{"role": "user", "content": message}]}),
        config: Some(RunRequestConfig {
            configurable,
            ..Default::default()
        }),
        ..Default::default()
    };
    let run = manager.create_run(&thread_id, req, None)?;
    let done = manager
        .wait_run(&run.id, Some(Duration::from_secs(timeout_secs.max(1))))
        .await?;
    let messages = done
        .output
        .as_ref()
        .map(visible_messages_from_output)
        .unwrap_or_default();
    Ok((thread_id, done, messages))
}

async fn cmd_run(
    env: &Env,
    message: &str,
    thread: Option<String>,
    model: Option<String>,
    json_out: bool,
    timeout: u64,
) -> Result<ExitCode> {
    let (thread_id, run, messages) = run_message(env, thread, message, model, timeout).await?;
    if json_out {
        let last_assistant = messages
            .iter()
            .rev()
            .find(|m| m.role == mortenx_core::Role::Assistant)
            .map(|m| m.text());
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "thread_id": thread_id,
                "run_id": run.id,
                "status": run.status.as_str(),
                "error": run.error,
                "stop_reason": run.stop_reason,
                "assistant": last_assistant,
                "messages": messages,
            }))?
        );
    } else if run.status == RunStatus::Success {
        if let Some(last) = messages
            .iter()
            .rev()
            .find(|m| m.role == mortenx_core::Role::Assistant)
        {
            println!("{}", last.text());
        }
    } else {
        eprintln!(
            "run {}: {}",
            run.status.as_str(),
            run.error.unwrap_or_else(|| "unknown error".into())
        );
    }
    Ok(if run.status == RunStatus::Success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

async fn cmd_chat(env: &Env, thread: Option<String>, model: Option<String>) -> Result<ExitCode> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let config = env.load_config()?;
    let manager = Arc::new(RunManager::new(config, &env.root)?);
    let mut thread_id = match thread {
        Some(id) => {
            manager.store().get_thread(&id)?;
            id
        }
        None => manager.create_thread(NewThread::default())?.id,
    };
    if std::io::stdin().is_terminal() {
        println!("mortenx chat — thread {thread_id}");
        println!("Type a message, `/new` for a new thread, `/threads` to list, `/exit` to quit.");
    }
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let input = line.trim();
        if input.is_empty() {
            continue;
        }
        if input == "/exit" || input == "/quit" {
            break;
        }
        if input == "/new" {
            thread_id = manager.create_thread(NewThread::default())?.id;
            println!("(new thread: {thread_id})");
            continue;
        }
        if input == "/threads" {
            for t in manager.store().list_threads(10, 0, None)? {
                println!("{}  {}", t.id, t.title.unwrap_or_default());
            }
            continue;
        }
        let mut configurable = HashMap::new();
        if let Some(m) = &model {
            configurable.insert("model_name".to_string(), json!(m));
        }
        let req = RunCreateRequest {
            input: json!({"messages": [{"role": "user", "content": input}]}),
            config: Some(RunRequestConfig {
                configurable,
                ..Default::default()
            }),
            ..Default::default()
        };
        let run = manager.create_run(&thread_id, req, None)?;
        let mut stream = Box::pin(manager.stream_run(thread_id.clone(), run.id.clone(), 0));
        let mut printed_delta = false;
        while let Some(item) = stream.next().await {
            match item {
                Ok(frame) => match frame.event.as_str() {
                    "messages-tuple" => {
                        let metadata = frame.data.get(1).cloned().unwrap_or(Value::Null);
                        let is_delta = metadata
                            .get("delta")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if is_delta {
                            if let Some(delta) = frame
                                .data
                                .get(0)
                                .and_then(|m| m.get("content"))
                                .and_then(|v| v.as_str())
                            {
                                if !delta.is_empty() {
                                    print!("{delta}");
                                    let _ = std::io::Write::flush(&mut std::io::stdout());
                                    printed_delta = true;
                                }
                            }
                        }
                    }
                    "error" => {
                        let msg = frame
                            .data
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("run error");
                        eprintln!("\n{msg}");
                    }
                    "end" => break,
                    _ => {}
                },
                Err(e) => {
                    eprintln!("\nstream error: {e}");
                    break;
                }
            }
        }
        if printed_delta {
            println!();
        }
        let done = manager.store().get_run_in_thread(&thread_id, &run.id)?;
        if done.status != RunStatus::Success {
            eprintln!(
                "run {}: {}",
                done.status.as_str(),
                done.error.unwrap_or_else(|| "unknown error".into())
            );
        } else if !printed_delta {
            let messages = done
                .output
                .as_ref()
                .map(visible_messages_from_output)
                .unwrap_or_default();
            if let Some(last) = messages
                .iter()
                .rev()
                .find(|m| m.role == mortenx_core::Role::Assistant)
            {
                println!("{}", last.text());
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn cmd_stats(env: &Env, json_out: bool) -> Result<ExitCode> {
    let config = env.load_config()?;
    let manager = Arc::new(RunManager::new(config, &env.root)?);
    let stats = manager.store().stats()?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&stats)?);
    } else {
        println!("threads:  {}", stats["threads"]);
        println!(
            "runs:     {} (active: {})",
            stats["runs"]["total"], stats["runs"]["active"]
        );
        if let Some(by_status) = stats["runs"]["by_status"].as_object() {
            for (status, count) in by_status {
                println!("  {:<10} {}", status, count);
            }
        }
        println!(
            "tokens:   total={} input={} output={}",
            stats["tokens"]["total"], stats["tokens"]["input"], stats["tokens"]["output"]
        );
        if let Some(models) = stats["models"].as_array() {
            for m in models {
                println!(
                    "  model {}: {} run(s), {} token(s)",
                    m["model_name"].as_str().unwrap_or("?"),
                    m["runs"],
                    m["total_tokens"]
                );
            }
        }
        println!(
            "events:   {}  checkpoints: {}",
            stats["events"], stats["checkpoints"]
        );
        println!(
            "projects: active={} archived={} trashed={}",
            stats["projects"]["active"],
            stats["projects"]["archived"],
            stats["projects"]["trashed"]
        );
        println!(
            "tasks:    total={} enabled={}",
            stats["scheduled_tasks"]["total"], stats["scheduled_tasks"]["enabled"]
        );
    }
    Ok(ExitCode::SUCCESS)
}

async fn cmd_search(env: &Env, query: &str, limit: usize, json_out: bool) -> Result<ExitCode> {
    let config = env.load_config()?;
    let manager = Arc::new(RunManager::new(config, &env.root)?);
    let results = mortenx_runtime::search_threads(manager.store(), query, limit)?;
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "query": query.trim(),
                "results": results,
                "total": results.len(),
            }))?
        );
    } else if results.is_empty() {
        println!("no matches");
    } else {
        for r in results {
            let matched = r["matched_in"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            println!(
                "{}  {}  [{}]  {}",
                r["thread_id"].as_str().unwrap_or(""),
                r["title"].as_str().unwrap_or("(untitled)"),
                matched,
                r["snippet"].as_str().unwrap_or("")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn cmd_threads(env: &Env, command: ThreadsCommand) -> Result<ExitCode> {
    let config = env.load_config()?;
    let manager = Arc::new(RunManager::new(config, &env.root)?);
    match command {
        ThreadsCommand::List {
            limit,
            offset,
            search,
            json: json_out,
        } => {
            let threads = manager
                .store()
                .list_threads(limit, offset, search.as_deref())?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&threads)?);
            } else if threads.is_empty() {
                println!("no threads");
            } else {
                for t in threads {
                    println!(
                        "{}  {}  {}",
                        t.id,
                        t.title.unwrap_or_else(|| "(untitled)".into()),
                        t.updated_at
                    );
                }
            }
        }
        ThreadsCommand::Create { title } => {
            let t = manager.create_thread(NewThread {
                title,
                ..Default::default()
            })?;
            println!("{}", serde_json::to_string_pretty(&t)?);
        }
        ThreadsCommand::Get { id } => {
            let t = manager.store().get_thread(&id)?;
            println!("{}", serde_json::to_string_pretty(&t)?);
        }
        ThreadsCommand::Rename { id, title } => {
            let title = title.trim();
            if title.is_empty() {
                return Err(MortenxError::InvalidInput(
                    "thread title must not be empty".into(),
                ));
            }
            let t = manager
                .store()
                .update_thread(&id, Some(title), None, None)?;
            println!(
                "renamed {} -> {}",
                t.id,
                t.title.unwrap_or_else(|| "(untitled)".into())
            );
        }
        ThreadsCommand::Fork {
            id,
            title,
            max_messages,
            json: json_out,
        } => {
            let (thread, message_count) =
                mortenx_runtime::fork_thread(manager.store(), &id, title.as_deref(), max_messages)?;
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "thread": thread,
                        "thread_id": thread.id,
                        "source_thread_id": id,
                        "message_count": message_count,
                    }))?
                );
            } else {
                println!(
                    "forked {} -> {} ({} messages)",
                    id, thread.id, message_count
                );
            }
        }
        ThreadsCommand::Messages {
            id,
            limit,
            offset,
            json: json_out,
        } => {
            let all = mortenx_runtime::visible_messages(manager.store(), &id)?;
            let total = all.len();
            let limit = limit.clamp(1, 200);
            let messages: Vec<_> = all.into_iter().skip(offset).take(limit).collect();
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "thread_id": id,
                        "messages": messages,
                        "total": total,
                        "limit": limit,
                        "offset": offset,
                    }))?
                );
            } else if messages.is_empty() {
                println!("no messages");
            } else {
                for m in messages {
                    let text = m.text();
                    let name = m
                        .name
                        .as_deref()
                        .map(|n| format!(" ({n})"))
                        .unwrap_or_default();
                    let tool_note = if m.tool_calls.is_empty() {
                        String::new()
                    } else {
                        format!(" [{} tool call(s)]", m.tool_calls.len())
                    };
                    println!("[{}] {}{}: {}", m.role.as_str(), name, tool_note, text);
                }
            }
        }
        ThreadsCommand::Export { id, format, output } => {
            let exported_at = mortenx_core::now_rfc3339();
            let content = match format.trim().to_ascii_lowercase().as_str() {
                "markdown" | "md" => {
                    mortenx_runtime::export_thread_markdown(manager.store(), &id, &exported_at)?
                }
                "json" => {
                    let export =
                        mortenx_runtime::build_thread_export(manager.store(), &id, &exported_at)?;
                    format!("{}\n", serde_json::to_string_pretty(&export)?)
                }
                other => {
                    return Err(MortenxError::InvalidInput(format!(
                        "unsupported export format `{other}`; expected `markdown` or `json`"
                    )))
                }
            };
            if let Some(path) = output {
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)?;
                    }
                }
                std::fs::write(&path, content)?;
                println!("exported {} to {}", id, path.display());
            } else {
                print!("{content}");
            }
        }
        ThreadsCommand::Delete { id } => {
            manager.store().delete_thread(&id)?;
            let _ = manager.paths().delete_thread_dir(&id);
            println!("deleted {id}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn cmd_skills(env: &Env, command: SkillsCommand) -> Result<ExitCode> {
    let config = env.load_config()?;
    let store = SkillStore::from_config(&config.skills, &env.root);
    match command {
        SkillsCommand::List { json: json_out } => {
            let skills = store.list();
            if json_out {
                println!("{}", serde_json::to_string_pretty(&skills)?);
            } else if skills.is_empty() {
                println!("no skills");
            } else {
                for s in skills {
                    println!("{}  {}", s.name, s.description);
                }
            }
        }
        SkillsCommand::Show { name } => {
            let s = store
                .get(&name)
                .ok_or_else(|| MortenxError::NotFound(format!("skill `{name}`")))?;
            println!("{}", serde_json::to_string_pretty(&s)?);
        }
        SkillsCommand::Create {
            name,
            description,
            body,
        } => {
            let normalized = normalize_skill_name(&name)?;
            let skill = Skill {
                name: normalized,
                description,
                body,
                allowed_tools: vec![],
                license: None,
                compatibility: None,
                metadata: json!({}),
                path: None,
            };
            let saved = store.create(&skill)?;
            println!(
                "created skill `{}` at {}",
                saved.name,
                saved.path.unwrap_or_default().display()
            );
        }
        SkillsCommand::Delete { name } => {
            store.delete(&name)?;
            println!("deleted skill `{name}`");
        }
    }
    Ok(ExitCode::SUCCESS)
}

async fn cmd_tasks(env: &Env, command: TasksCommand) -> Result<ExitCode> {
    let config = env.load_config()?;
    let manager = Arc::new(RunManager::new(config, &env.root)?);
    match command {
        TasksCommand::List { json: json_out } => {
            let tasks = manager.store().list_scheduled_tasks()?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&tasks)?);
            } else if tasks.is_empty() {
                println!("no scheduled tasks");
            } else {
                for t in tasks {
                    println!(
                        "{}  {}  {}  enabled={}  next_run_at={}  last_status={}",
                        t.id,
                        t.name,
                        t.schedule,
                        t.enabled,
                        t.next_run_at.unwrap_or_else(|| "-".into()),
                        t.last_status.unwrap_or_else(|| "-".into())
                    );
                }
            }
        }
        TasksCommand::Create {
            name,
            schedule,
            prompt,
            description,
            thread,
            model,
            disabled,
            json: json_out,
        } => {
            if let Some(tid) = &thread {
                manager.store().get_thread(tid)?;
            }
            let task =
                manager
                    .store()
                    .create_scheduled_task(mortenx_runtime::NewScheduledTask {
                        name,
                        description,
                        schedule,
                        enabled: !disabled,
                        prompt,
                        thread_id: thread,
                        model_name: model,
                        ..Default::default()
                    })?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&task)?);
            } else {
                println!("created task {} ({})", task.id, task.name);
            }
        }
        TasksCommand::Delete { id } => {
            manager.store().delete_scheduled_task(&id)?;
            println!("deleted {id}");
        }
        TasksCommand::Trigger { id, json: json_out } => {
            let (thread_id, run) = manager.trigger_scheduled_task(&id)?;
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "task_id": id,
                        "thread_id": thread_id,
                        "run_id": run.id,
                        "status": run.status.as_str(),
                    }))?
                );
            } else {
                println!(
                    "triggered {} -> run {} (thread {}, status {})",
                    id,
                    run.id,
                    thread_id,
                    run.status.as_str()
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Helper to verify config file path resolution in unit tests.
#[allow(dead_code)]
fn _config_exists(path: &Path) -> bool {
    path.exists()
}
