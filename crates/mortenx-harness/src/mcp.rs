use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mortenx_core::config::{McpAppConfig, McpServerConfig};
use mortenx_core::{MortenxError, Result, ToolCall, ToolDefinition};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

use crate::tools::{Tool, ToolContext, ToolRegistry};

#[derive(Debug, Clone, PartialEq)]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

struct Transport {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

/// Stdio JSON-RPC 2.0 MCP client (initialize / tools/list / tools/call).
pub struct McpClient {
    server_name: String,
    transport: Mutex<Transport>,
    next_id: AtomicU64,
    _child: Mutex<Child>,
}

impl McpClient {
    /// Spawn an MCP server and complete the initialize handshake.
    pub async fn connect(config: &McpServerConfig) -> Result<Arc<Self>> {
        let mut cmd = Command::new(&config.command);
        cmd.args(&config.args);
        cmd.envs(&config.env);
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::inherit());
        cmd.kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| {
            MortenxError::Tool(format!("failed to spawn MCP server `{}`: {e}", config.name))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| MortenxError::Tool("MCP server stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| MortenxError::Tool("MCP server stdout unavailable".into()))?;
        let client = Arc::new(Self {
            server_name: config.name.clone(),
            transport: Mutex::new(Transport {
                stdin,
                stdout: BufReader::new(stdout),
            }),
            next_id: AtomicU64::new(1),
            _child: Mutex::new(child),
        });
        client
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "mortenx", "version": env!("CARGO_PKG_VERSION")}
                }),
            )
            .await?;
        client
            .notify("notifications/initialized", json!({}))
            .await?;
        Ok(client)
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let mut t = self.transport.lock().await;
        let line = serde_json::to_string(&msg)?;
        t.stdin.write_all(line.as_bytes()).await?;
        t.stdin.write_all(b"\n").await?;
        t.stdin.flush().await?;
        Ok(())
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let mut t = self.transport.lock().await;
        let line = serde_json::to_string(&msg)?;
        let io = async {
            t.stdin.write_all(line.as_bytes()).await?;
            t.stdin.write_all(b"\n").await?;
            t.stdin.flush().await?;
            loop {
                let mut buf = String::new();
                let n = t.stdout.read_line(&mut buf).await?;
                if n == 0 {
                    return Err(MortenxError::Tool(format!(
                        "MCP server `{}` closed stdout",
                        self.server_name
                    )));
                }
                let trimmed = buf.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let value: Value = serde_json::from_str(trimmed).map_err(|e| {
                    MortenxError::Tool(format!("invalid MCP message: {e}: {trimmed}"))
                })?;
                // Skip notifications and responses for other ids.
                if value.get("id").and_then(|v| v.as_u64()) != Some(id) {
                    continue;
                }
                if let Some(err) = value.get("error") {
                    let message = err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("MCP error");
                    return Err(MortenxError::Tool(format!("MCP error: {message}")));
                }
                return Ok(value.get("result").cloned().unwrap_or(Value::Null));
            }
        };
        match tokio::time::timeout(Duration::from_secs(20), io).await {
            Ok(res) => res,
            Err(_) => Err(MortenxError::Tool(format!(
                "MCP request `{method}` timed out after 20s"
            ))),
        }
    }

    pub async fn list_tools(&self) -> Result<Vec<McpToolInfo>> {
        let result = self.request("tools/list", json!({})).await?;
        let mut out = Vec::new();
        if let Some(tools) = result.get("tools").and_then(|v| v.as_array()) {
            for t in tools {
                let name = t
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                out.push(McpToolInfo {
                    name,
                    description: t
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    input_schema: t
                        .get("inputSchema")
                        .cloned()
                        .unwrap_or_else(|| json!({"type":"object","properties":{}})),
                });
            }
        }
        Ok(out)
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<String> {
        let result = self
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await?;
        let texts: Vec<String> = result
            .get("content")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|part| part.get("text").and_then(|v| v.as_str()).map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let text = if texts.is_empty() {
            result.to_string()
        } else {
            texts.join("\n")
        };
        if result
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            Err(MortenxError::Tool(format!(
                "MCP tool `{name}` failed: {text}"
            )))
        } else {
            Ok(text)
        }
    }
}

/// Adapter exposing a remote MCP tool as a local `Tool`.
pub struct McpToolAdapter {
    client: Arc<McpClient>,
    info: McpToolInfo,
    exposed_name: String,
}

impl McpToolAdapter {
    pub fn new(client: Arc<McpClient>, info: McpToolInfo) -> Self {
        let exposed_name = format!("mcp__{}__{}", client.server_name(), info.name);
        Self {
            client,
            info,
            exposed_name,
        }
    }

    pub fn remote_name(&self) -> &str {
        &self.info.name
    }
}

#[async_trait]
impl Tool for McpToolAdapter {
    fn name(&self) -> &str {
        &self.exposed_name
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            self.exposed_name.clone(),
            format!(
                "[MCP:{}] {}",
                self.client.server_name(),
                self.info.description
            ),
            self.info.input_schema.clone(),
        )
    }

    async fn execute(&self, call: &ToolCall, _ctx: &ToolContext) -> Result<String> {
        self.client
            .call_tool(&self.info.name, call.arguments.clone())
            .await
    }
}

/// Connect to a configured MCP server, list its tools and register adapters.
/// Returns the connected client and exposed tool names.
pub async fn register_mcp_server(
    registry: &mut ToolRegistry,
    config: &McpServerConfig,
) -> Result<(Arc<McpClient>, Vec<String>)> {
    let client = McpClient::connect(config).await?;
    let tools = client.list_tools().await?;
    let mut names = Vec::new();
    for info in tools {
        let adapter = McpToolAdapter::new(client.clone(), info);
        names.push(adapter.name().to_string());
        registry.register(Arc::new(adapter));
    }
    Ok((client, names))
}

/// Register all enabled MCP servers from config; failing servers are logged and skipped.
pub async fn register_configured_servers(
    registry: &mut ToolRegistry,
    config: &McpAppConfig,
) -> Vec<String> {
    let mut all = Vec::new();
    for server in &config.servers {
        if !server.enabled {
            continue;
        }
        match register_mcp_server(registry, server).await {
            Ok((_client, names)) => all.extend(names),
            Err(e) => {
                tracing::warn!(server = %server.name, error = %e, "failed to connect MCP server")
            }
        }
    }
    all.sort();
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_mock_server(dir: &std::path::Path) -> std::path::PathBuf {
        let script = dir.join("mock_mcp.py");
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
    if "id" not in msg:
        continue  # notification
    mid = msg["id"]
    if method == "initialize":
        send({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"mock"}}})
    elif method == "tools/list":
        send({"jsonrpc":"2.0","id":mid,"result":{"tools":[
            {"name":"echo","description":"Echo text","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}},
            {"name":"fail","description":"Always fails","inputSchema":{"type":"object","properties":{}}}
        ]}})
    elif method == "tools/call":
        name = msg["params"]["name"]
        args = msg["params"].get("arguments", {})
        if name == "echo":
            send({"jsonrpc":"2.0","id":mid,"result":{"content":[{"type":"text","text":"echo:" + str(args.get("text",""))}]}})
        else:
            send({"jsonrpc":"2.0","id":mid,"result":{"content":[{"type":"text","text":"boom"}],"isError":True}})
    else:
        send({"jsonrpc":"2.0","id":mid,"error":{"message":"unknown method"}})
"#,
        )
        .unwrap();
        script
    }

    fn python_candidates() -> Vec<std::path::PathBuf> {
        let mut candidates = Vec::new();
        if let Ok(explicit) = std::env::var("MORTENX_TEST_PYTHON") {
            if !explicit.trim().is_empty() {
                candidates.push(std::path::PathBuf::from(explicit));
            }
        }
        let names: &[&str] = if cfg!(windows) {
            &["python3.exe", "python.exe"]
        } else {
            &["python3", "python"]
        };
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
        candidates
    }

    /// Find a working Python interpreter. On Windows the first python3 on PATH
    /// may be the Microsoft Store alias which exits without running Python, so we
    /// probe every PATH entry instead of trusting command lookup alone.
    fn find_python() -> std::path::PathBuf {
        for candidate in python_candidates() {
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
        panic!(
            "MCP tests require a working Python interpreter; set MORTENX_TEST_PYTHON to override"
        );
    }

    fn cfg(script: &std::path::Path) -> McpServerConfig {
        McpServerConfig {
            name: "mock".into(),
            command: find_python().to_string_lossy().into_owned(),
            args: vec![script.to_string_lossy().to_string()],
            env: Default::default(),
            enabled: true,
        }
    }

    #[tokio::test]
    async fn mcp_client_initializes_lists_and_calls_tools() {
        let dir = tempfile::tempdir().unwrap();
        let script = write_mock_server(dir.path());
        let client = McpClient::connect(&cfg(&script)).await.unwrap();
        let tools = client.list_tools().await.unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "echo");
        let out = client
            .call_tool("echo", json!({"text":"hi"}))
            .await
            .unwrap();
        assert_eq!(out, "echo:hi");
        let err = client.call_tool("fail", json!({})).await.unwrap_err();
        assert!(err.to_string().contains("boom"));
    }

    #[tokio::test]
    async fn mcp_tools_register_in_registry_and_execute() {
        let dir = tempfile::tempdir().unwrap();
        let script = write_mock_server(dir.path());
        let mut reg = ToolRegistry::new();
        let (client, names) = register_mcp_server(&mut reg, &cfg(&script)).await.unwrap();
        assert_eq!(client.server_name(), "mock");
        assert_eq!(
            names,
            vec!["mcp__mock__echo".to_string(), "mcp__mock__fail".to_string()]
        );
        assert!(reg.get("mcp__mock__echo").is_some());
        assert_eq!(reg.definitions().len(), 2);
        let ws_dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(crate::sandbox::Workspace::new(ws_dir.path()).unwrap());
        let ctx = ToolContext::new(ws, "t", "r");
        let r = reg
            .execute(
                &ToolCall::new("1", "mcp__mock__echo", json!({"text":"yo"})),
                &ctx,
            )
            .await;
        assert!(!r.is_error, "{}", r.content);
        assert_eq!(r.content, "echo:yo");
        let r = reg
            .execute(&ToolCall::new("2", "mcp__mock__echo", json!({})), &ctx)
            .await;
        assert!(r.is_error);
        assert!(r.content.contains("missing required argument"));
    }

    #[tokio::test]
    async fn configured_servers_skip_failures_and_disabled() {
        let mut cfg = McpAppConfig::default();
        cfg.servers.push(McpServerConfig {
            name: "bad".into(),
            command: "definitely-not-a-real-binary".into(),
            args: vec![],
            env: Default::default(),
            enabled: true,
        });
        cfg.servers.push(McpServerConfig {
            name: "disabled".into(),
            command: "definitely-not-a-real-binary".into(),
            args: vec![],
            env: Default::default(),
            enabled: false,
        });
        let mut reg = ToolRegistry::new();
        let names = register_configured_servers(&mut reg, &cfg).await;
        assert!(names.is_empty());
    }
}
