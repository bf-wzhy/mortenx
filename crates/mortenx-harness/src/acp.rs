//! Agent Client Protocol (ACP) client and local CLI discovery.
//!
//! ACP is JSON-RPC 2.0 over newline-delimited stdio. This module implements the
//! minimal client flow needed to discover local ACP agents, create sessions and
//! send prompts while collecting streamed `session/update` notifications.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use mortenx_core::config::{AcpAgentConfig, AcpConfig};
use mortenx_core::{MortenxError, Result};
use parking_lot::Mutex as SyncMutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

/// Launch specification for an ACP agent CLI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpAgentSpec {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

impl From<&AcpAgentConfig> for AcpAgentSpec {
    fn from(cfg: &AcpAgentConfig) -> Self {
        Self {
            name: cfg.name.clone(),
            command: cfg.command.clone(),
            args: cfg.args.clone(),
            env: cfg.env.clone(),
        }
    }
}

/// Result of an ACP discovery probe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcpDiscovery {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub executable: Option<String>,
    pub available: bool,
    pub protocol_version: Option<Value>,
    pub agent_info: Option<Value>,
    pub error: Option<String>,
}

/// Summary returned by `session/prompt`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AcpPromptResult {
    pub session_id: String,
    pub stop_reason: Option<String>,
    pub text: String,
    pub updates: Vec<Value>,
    pub usage: Option<Value>,
}

struct Transport {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

/// Minimal ACP JSON-RPC client over stdio.
pub struct AcpClient {
    spec: AcpAgentSpec,
    transport: Mutex<Transport>,
    next_id: AtomicU64,
    init_result: SyncMutex<Value>,
    _child: Mutex<Child>,
}

impl AcpClient {
    /// Spawn the ACP CLI and perform the `initialize` handshake.
    pub async fn connect(spec: &AcpAgentSpec, cwd: Option<&Path>) -> Result<Arc<Self>> {
        let mut cmd = Command::new(&spec.command);
        cmd.args(&spec.args);
        cmd.envs(&spec.env);
        if let Some(cwd) = cwd {
            cmd.current_dir(cwd);
        }
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::inherit());
        cmd.kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| {
            MortenxError::Tool(format!("failed to spawn ACP agent `{}`: {e}", spec.name))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| MortenxError::Tool("ACP agent stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| MortenxError::Tool("ACP agent stdout unavailable".into()))?;
        let client = Arc::new(Self {
            spec: spec.clone(),
            transport: Mutex::new(Transport {
                stdin,
                stdout: BufReader::new(stdout),
            }),
            next_id: AtomicU64::new(1),
            init_result: SyncMutex::new(Value::Null),
            _child: Mutex::new(child),
        });
        let result = client
            .send_request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {},
                    "clientInfo": {
                        "name": "mortenx",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
            .await?;
        *client.init_result.lock() = result;
        Ok(client)
    }

    pub fn spec(&self) -> &AcpAgentSpec {
        &self.spec
    }

    pub fn server_name(&self) -> &str {
        &self.spec.name
    }

    pub fn server_info(&self) -> Value {
        self.init_result.lock().clone()
    }

    async fn write_message(&self, msg: &Value) -> Result<()> {
        let mut t = self.transport.lock().await;
        write_json_line(&mut t.stdin, msg).await
    }

    async fn send_request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let mut t = self.transport.lock().await;
        write_json_line(&mut t.stdin, &msg).await?;
        let io = async {
            loop {
                let Some(value) = read_json_line(&mut t.stdout, &self.spec.name).await? else {
                    continue;
                };
                if handle_server_request(&mut t.stdin, &value).await? {
                    continue;
                }
                if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
                    return extract_result(&value, method);
                }
            }
        };
        match tokio::time::timeout(Duration::from_secs(30), io).await {
            Ok(res) => res,
            Err(_) => Err(MortenxError::Tool(format!(
                "ACP request `{method}` timed out after 30s"
            ))),
        }
    }

    /// Create a new ACP session for `cwd`.
    pub async fn new_session(&self, cwd: &Path) -> Result<String> {
        let result = self
            .send_request(
                "session/new",
                json!({
                    "cwd": cwd.to_string_lossy(),
                    "mcpServers": []
                }),
            )
            .await?;
        result
            .get("sessionId")
            .and_then(|v| v.as_str())
            .map(String::from)
            .ok_or_else(|| MortenxError::Tool("ACP session/new returned no sessionId".into()))
    }

    /// Send `session/cancel` notification for an active session.
    pub async fn cancel(&self, session_id: &str) -> Result<()> {
        self.write_message(&json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": {"sessionId": session_id}
        }))
        .await
    }

    /// Send a prompt and collect streamed updates.
    pub async fn prompt_with_updates<F>(
        &self,
        session_id: &str,
        prompt: &str,
        mut on_update: F,
    ) -> Result<AcpPromptResult>
    where
        F: FnMut(&Value),
    {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{"type": "text", "text": prompt}]
            }
        });
        let mut t = self.transport.lock().await;
        write_json_line(&mut t.stdin, &msg).await?;
        let mut updates: Vec<Value> = Vec::new();
        let mut text = String::new();
        let io = async {
            loop {
                let Some(value) = read_json_line(&mut t.stdout, &self.spec.name).await? else {
                    continue;
                };
                if handle_server_request(&mut t.stdin, &value).await? {
                    continue;
                }
                if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
                    return extract_result(&value, "session/prompt");
                }
                if value.get("method").and_then(|v| v.as_str()) == Some("session/update") {
                    let update = value
                        .get("params")
                        .and_then(|p| p.get("update"))
                        .or_else(|| value.get("params"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    if let Some(chunk) = acp_update_text(&update) {
                        text.push_str(&chunk);
                    }
                    updates.push(update.clone());
                    on_update(&update);
                }
            }
        };
        let result = match tokio::time::timeout(Duration::from_secs(300), io).await {
            Ok(res) => res?,
            Err(_) => {
                let _ = write_json_line(
                    &mut t.stdin,
                    &json!({
                        "jsonrpc": "2.0",
                        "method": "session/cancel",
                        "params": {"sessionId": session_id}
                    }),
                )
                .await;
                return Err(MortenxError::Tool(
                    "ACP session/prompt timed out after 300s".into(),
                ));
            }
        };
        let stop_reason = result
            .get("stopReason")
            .and_then(|v| v.as_str())
            .map(String::from);
        let usage = result.get("usage").cloned();
        Ok(AcpPromptResult {
            session_id: session_id.to_string(),
            stop_reason,
            text,
            updates,
            usage,
        })
    }

    pub async fn prompt(&self, session_id: &str, prompt: &str) -> Result<AcpPromptResult> {
        self.prompt_with_updates(session_id, prompt, |_| {}).await
    }
}

async fn write_json_line(stdin: &mut ChildStdin, value: &Value) -> Result<()> {
    let line = serde_json::to_string(value)?;
    stdin.write_all(line.as_bytes()).await?;
    stdin.write_all(b"\n").await?;
    stdin.flush().await?;
    Ok(())
}

async fn read_json_line(stdout: &mut BufReader<ChildStdout>, name: &str) -> Result<Option<Value>> {
    loop {
        let mut buf = String::new();
        let n = stdout.read_line(&mut buf).await?;
        if n == 0 {
            return Err(MortenxError::Tool(format!(
                "ACP agent `{name}` closed stdout"
            )));
        }
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|e| MortenxError::Tool(format!("invalid ACP message: {e}: {trimmed}")))?;
        return Ok(Some(value));
    }
}

fn extract_result(value: &Value, method: &str) -> Result<Value> {
    if let Some(err) = value.get("error") {
        let message = err
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("ACP error");
        return Err(MortenxError::Tool(format!(
            "ACP `{method}` error: {message}"
        )));
    }
    Ok(value.get("result").cloned().unwrap_or(Value::Null))
}

/// Respond to server-initiated requests. Returns true when a request was handled.
async fn handle_server_request(stdin: &mut ChildStdin, value: &Value) -> Result<bool> {
    if value.get("method").is_none() || value.get("id").is_none() {
        return Ok(false);
    }
    let req_id = value["id"].clone();
    let req_method = value["method"].as_str().unwrap_or("");
    if req_method == "session/request_permission" {
        let options = value["params"]["options"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let option_id = options
            .iter()
            .find(|o| {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("allow_once") | Some("allow_always")
                )
            })
            .or_else(|| options.first())
            .and_then(|o| o.get("optionId").and_then(|v| v.as_str()))
            .map(String::from);
        let result = match option_id {
            Some(option_id) => json!({
                "outcome": {"outcome": "selected", "optionId": option_id}
            }),
            None => json!({"outcome": {"outcome": "cancelled"}}),
        };
        let reply = json!({"jsonrpc": "2.0", "id": req_id, "result": result});
        write_json_line(stdin, &reply).await?;
    } else {
        let reply = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": -32601, "message": format!("unsupported ACP client method {req_method}")}
        });
        write_json_line(stdin, &reply).await?;
    }
    Ok(true)
}

fn acp_update_text(update: &Value) -> Option<String> {
    let kind = update.get("sessionUpdate").and_then(|v| v.as_str())?;
    if kind != "agent_message_chunk" {
        return None;
    }
    update
        .get("content")
        .and_then(|c| c.get("text"))
        .and_then(|v| v.as_str())
        .map(String::from)
}

/// Find an executable on PATH (supports Windows PATHEXT style extensions).
pub fn find_executable(command: &str) -> Option<PathBuf> {
    let path = Path::new(command);
    if path.components().count() > 1 || path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    let paths = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&paths) {
        let base = dir.join(command);
        if base.is_file() {
            return Some(base);
        }
        for ext in &extensions {
            if ext.is_empty() {
                continue;
            }
            let candidate = dir.join(format!("{command}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if cfg!(windows) {
            for ext in &extensions {
                let candidate = dir.join(format!("{command}{}", ext.to_ascii_uppercase()));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Known local ACP-capable agent CLIs.
pub const KNOWN_ACP_CLIS: &[(&str, &str, &[&str])] = &[
    ("claude-code-acp", "claude-code-acp", &[]),
    ("codex-acp", "codex-acp", &[]),
    ("gemini", "gemini", &["--experimental-acp"]),
    ("qwen", "qwen", &["--experimental-acp"]),
    ("opencode", "opencode", &["acp"]),
    ("goose", "goose", &["acp"]),
];

/// Discover local ACP candidate commands from config and well-known CLIs.
pub fn discover_acp_candidates(config: &AcpConfig) -> Vec<AcpAgentSpec> {
    if !config.enabled {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for cfg in &config.agents {
        if !cfg.enabled || cfg.command.trim().is_empty() {
            continue;
        }
        if find_executable(&cfg.command).is_some() && seen.insert(cfg.command.clone()) {
            out.push(AcpAgentSpec::from(cfg));
        }
    }
    for (name, command, args) in KNOWN_ACP_CLIS {
        if find_executable(command).is_some() && seen.insert((*command).to_string()) {
            out.push(AcpAgentSpec {
                name: (*name).to_string(),
                command: (*command).to_string(),
                args: args.iter().map(|s| s.to_string()).collect(),
                env: HashMap::new(),
            });
        }
    }
    out
}

/// Probe a candidate via the ACP `initialize` handshake.
pub async fn probe_acp_candidate(spec: &AcpAgentSpec, timeout: Duration) -> AcpDiscovery {
    let executable = find_executable(&spec.command).map(|p| p.display().to_string());
    if executable.is_none() {
        return AcpDiscovery {
            name: spec.name.clone(),
            command: spec.command.clone(),
            args: spec.args.clone(),
            executable: None,
            available: false,
            protocol_version: None,
            agent_info: None,
            error: Some("executable not found in PATH".into()),
        };
    }
    let fut = async {
        let client = AcpClient::connect(spec, None).await?;
        Ok::<Value, MortenxError>(client.server_info())
    };
    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(result)) => AcpDiscovery {
            name: spec.name.clone(),
            command: spec.command.clone(),
            args: spec.args.clone(),
            executable,
            available: true,
            protocol_version: result.get("protocolVersion").cloned(),
            agent_info: result.get("agentInfo").cloned(),
            error: None,
        },
        Ok(Err(e)) => AcpDiscovery {
            name: spec.name.clone(),
            command: spec.command.clone(),
            args: spec.args.clone(),
            executable,
            available: false,
            protocol_version: None,
            agent_info: None,
            error: Some(e.to_string()),
        },
        Err(_) => AcpDiscovery {
            name: spec.name.clone(),
            command: spec.command.clone(),
            args: spec.args.clone(),
            executable,
            available: false,
            protocol_version: None,
            agent_info: None,
            error: Some("ACP initialize timed out".into()),
        },
    }
}

/// Discover and probe local ACP agents, returning all candidates with status.
pub async fn discover_and_probe_acp(config: &AcpConfig, timeout: Duration) -> Vec<AcpDiscovery> {
    let candidates = discover_acp_candidates(config);
    let mut out = Vec::new();
    for spec in candidates {
        out.push(probe_acp_candidate(&spec, timeout).await);
    }
    out
}

/// Prompt a local ACP CLI directly using a fresh session in `cwd`.
pub async fn prompt_acp_agent(
    spec: &AcpAgentSpec,
    cwd: &Path,
    prompt: &str,
    on_update: impl FnMut(&Value),
) -> Result<AcpPromptResult> {
    let client = AcpClient::connect(spec, Some(cwd)).await?;
    let session_id = client.new_session(cwd).await?;
    client
        .prompt_with_updates(&session_id, prompt, on_update)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::Duration;

    fn find_python() -> std::path::PathBuf {
        let names: &[&str] = if cfg!(windows) {
            &["python3.exe", "python.exe"]
        } else {
            &["python3", "python"]
        };
        let mut candidates = Vec::new();
        for name in names {
            candidates.push(std::path::PathBuf::from(name));
            if let Some(paths) = std::env::var_os("PATH") {
                for dir in std::env::split_paths(&paths) {
                    let exe = dir.join(name);
                    if exe.is_file() {
                        candidates.push(exe);
                    }
                }
            }
        }
        for candidate in candidates {
            let Ok(output) = std::process::Command::new(&candidate)
                .arg("--version")
                .output()
            else {
                continue;
            };
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if output.status.success() && text.to_ascii_lowercase().contains("python") {
                return candidate;
            }
        }
        panic!("ACP test requires a working Python interpreter");
    }

    fn write_mock_acp_server(dir: &std::path::Path) -> std::path::PathBuf {
        let script = dir.join("mock_acp.py");
        let mut f = std::fs::File::create(&script).unwrap();
        f.write_all(
            br#"import sys, json
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    mid = msg.get("id")
    if method == "initialize":
        send({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":1,"capabilities":{},"agentInfo":{"name":"mock-acp","version":"0.1"}}})
    elif method == "session/new":
        send({"jsonrpc":"2.0","id":mid,"result":{"sessionId":"sess_1"}})
    elif method == "session/prompt":
        send({"jsonrpc":"2.0","id":999,"method":"session/request_permission","params":{"sessionId":"sess_1","toolCall":{"toolCallId":"t1","title":"test"},"options":[{"optionId":"allow1","kind":"allow_once","name":"Allow"}]}})
        _perm = sys.stdin.readline()
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello "}}}})
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"world"}}}})
        send({"jsonrpc":"2.0","id":mid,"result":{"stopReason":"end_turn","usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5}}})
    elif method == "session/cancel":
        continue
    elif mid is not None:
        send({"jsonrpc":"2.0","id":mid,"error":{"message":"unknown method"}})
"#,
        )
        .unwrap();
        script
    }

    #[tokio::test]
    async fn acp_client_connects_prompts_and_handles_permission_request() {
        let dir = tempfile::tempdir().unwrap();
        let script = write_mock_acp_server(dir.path());
        let spec = AcpAgentSpec {
            name: "mock-acp".into(),
            command: find_python().to_string_lossy().into_owned(),
            args: vec![script.to_string_lossy().into_owned()],
            env: Default::default(),
        };
        let client = AcpClient::connect(&spec, Some(dir.path())).await.unwrap();
        assert_eq!(client.server_info()["agentInfo"]["name"], "mock-acp");
        let session = client.new_session(dir.path()).await.unwrap();
        assert_eq!(session, "sess_1");
        let mut seen = 0usize;
        let result = client
            .prompt_with_updates(&session, "hi", |_| seen += 1)
            .await
            .unwrap();
        assert_eq!(result.text, "hello world");
        assert_eq!(result.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!(seen, 2);
        assert_eq!(result.usage.unwrap()["total_tokens"], 5);
        assert_eq!(result.updates.len(), 2);
    }

    #[tokio::test]
    async fn acp_discovery_probes_configured_executable() {
        let dir = tempfile::tempdir().unwrap();
        let script = write_mock_acp_server(dir.path());
        let cfg = AcpConfig {
            enabled: true,
            agents: vec![AcpAgentConfig {
                name: "mock-acp".into(),
                command: find_python().to_string_lossy().into_owned(),
                args: vec![script.to_string_lossy().into_owned()],
                env: Default::default(),
                enabled: true,
            }],
        };
        let discovered = discover_and_probe_acp(&cfg, Duration::from_secs(5)).await;
        assert_eq!(discovered.len(), 1);
        assert!(discovered[0].available, "{:?}", discovered[0].error);
        assert_eq!(
            discovered[0].agent_info.as_ref().unwrap()["name"],
            "mock-acp"
        );
        assert!(discovered[0].protocol_version.is_some());
    }
}
