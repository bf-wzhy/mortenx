//! Tool trait, registry and built-in tools.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mortenx_core::{MortenxError, Result, ToolCall, ToolDefinition, ToolResult};
use serde_json::Value;

use crate::sandbox::Workspace;

pub mod fs;
pub mod memory;
pub mod shell;
pub mod todo;

pub use fs::{EditFileTool, GlobTool, GrepTool, ListDirTool, ReadFileTool, WriteFileTool};
pub use memory::{RecallTool, RememberTool};
pub use shell::ShellTool;
pub use todo::TodoTool;

/// Execution context passed to tools.
#[derive(Clone)]
pub struct ToolContext {
    pub workspace: Arc<Workspace>,
    pub thread_id: String,
    pub run_id: String,
    pub shell_enabled: bool,
    pub shell_timeout_secs: u64,
    pub shell_allowlist: Vec<String>,
    pub max_result_bytes: usize,
    pub default_timeout_secs: u64,
    pub cancel: tokio_util::sync::CancellationToken,
    /// Optional per-run approval hook. Returns Ok(()) when approved.
    pub approver: Option<Arc<dyn ApprovalCallback>>,
    pub memory: Option<Arc<crate::memory::MemoryStore>>,
    pub todo: Option<Arc<parking_lot::Mutex<Vec<mortenx_core::TodoItem>>>>,
    pub sink: Option<Arc<dyn crate::events::EventSink>>,
    /// Isolated snapshot of the parent conversation for sub-agent context inheritance.
    pub parent_context: Option<Arc<Vec<mortenx_core::Message>>>,
    /// Optional pause/resume gate propagated to sub-agents.
    pub run_gate: Option<Arc<dyn crate::middleware::RunGate>>,
}

impl ToolContext {
    pub fn new(
        workspace: Arc<Workspace>,
        thread_id: impl Into<String>,
        run_id: impl Into<String>,
    ) -> Self {
        Self {
            workspace,
            thread_id: thread_id.into(),
            run_id: run_id.into(),
            shell_enabled: false,
            shell_timeout_secs: 30,
            shell_allowlist: Vec::new(),
            max_result_bytes: 16384,
            default_timeout_secs: 60,
            cancel: tokio_util::sync::CancellationToken::new(),
            approver: None,
            memory: None,
            todo: None,
            sink: None,
            parent_context: None,
            run_gate: None,
        }
    }

    pub fn with_tool_config(mut self, cfg: &mortenx_core::config::ToolsConfig) -> Self {
        self.shell_enabled = cfg.shell_enabled;
        self.shell_timeout_secs = cfg.shell_timeout_secs;
        self.shell_allowlist = cfg.shell_allowlist.clone();
        self.max_result_bytes = cfg.max_result_bytes;
        self
    }

    pub fn truncate(&self, s: String) -> String {
        truncate_bytes(&s, self.max_result_bytes)
    }
}

/// Hook used for human-in-the-loop approvals.
#[async_trait]
pub trait ApprovalCallback: Send + Sync {
    /// Return Ok(()) if the call may proceed, Err otherwise.
    async fn approve(&self, call: &ToolCall) -> Result<()>;
}

/// A tool callable by the agent.
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn definition(&self) -> ToolDefinition;
    /// Whether this tool is considered dangerous and may require approval.
    fn dangerous(&self) -> bool {
        false
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String>;
}

/// Registry of available tools with JSON-schema validation and timeouts.
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registry with the standard built-in tool set.
    pub fn with_builtins() -> Self {
        let mut r = Self::new();
        r.register(Arc::new(ReadFileTool));
        r.register(Arc::new(WriteFileTool));
        r.register(Arc::new(EditFileTool));
        r.register(Arc::new(ListDirTool));
        r.register(Arc::new(GlobTool));
        r.register(Arc::new(GrepTool));
        r.register(Arc::new(ShellTool));
        r.register(Arc::new(RememberTool));
        r.register(Arc::new(RecallTool));
        r.register(Arc::new(TodoTool));
        r
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub fn remove(&mut self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.remove(name)
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.tools.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        let mut defs: Vec<_> = self.tools.values().map(|t| t.definition()).collect();
        defs.sort_by(|a, b| a.name.cmp(&b.name));
        defs
    }

    /// Execute a tool call, converting all failures into error ToolResults.
    pub async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> ToolResult {
        let Some(tool) = self.get(&call.name) else {
            return ToolResult::error(&call.id, &call.name, format!("unknown tool: {}", call.name));
        };
        if let Err(e) = validate_arguments(&tool.definition(), &call.arguments) {
            return ToolResult::error(&call.id, &call.name, e.to_string());
        }
        let timeout = Duration::from_secs(ctx.default_timeout_secs.max(1));
        let fut = tool.execute(call, ctx);
        let outcome = tokio::select! {
            _ = ctx.cancel.cancelled() => Err(MortenxError::Cancelled("tool execution cancelled".into())),
            res = tokio::time::timeout(timeout, fut) => match res {
                Ok(r) => r,
                Err(_) => Err(MortenxError::Tool(format!("tool `{}` timed out after {}s", call.name, timeout.as_secs()))),
            }
        };
        match outcome {
            Ok(content) => ToolResult::ok(&call.id, &call.name, ctx.truncate(content)),
            Err(e) => ToolResult::error(&call.id, &call.name, ctx.truncate(e.to_string())),
        }
    }

    /// Execute multiple calls concurrently, preserving input order.
    pub async fn execute_many(&self, calls: &[ToolCall], ctx: &ToolContext) -> Vec<ToolResult> {
        let futs: Vec<_> = calls.iter().map(|c| self.execute(c, ctx)).collect();
        futures::future::join_all(futs).await
    }
}

/// Validate that arguments satisfy the top-level `required` list in the tool schema.
pub fn validate_arguments(def: &ToolDefinition, args: &Value) -> Result<()> {
    let Some(obj) = args.as_object() else {
        return Err(MortenxError::Tool(format!(
            "arguments for `{}` must be a JSON object",
            def.name
        )));
    };
    if let Some(required) = def.parameters.get("required").and_then(|v| v.as_array()) {
        for key in required {
            if let Some(k) = key.as_str() {
                if !obj.contains_key(k) {
                    return Err(MortenxError::Tool(format!(
                        "missing required argument `{k}` for tool `{}`",
                        def.name
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Truncate a string to at most `max` bytes on a char boundary, adding a marker.
pub fn truncate_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let omitted = s.len().saturating_sub(end);
    format!("{}\n...[truncated {omitted} bytes]", &s[..end])
}

pub fn string_arg(args: &Value, key: &str) -> Result<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| MortenxError::Tool(format!("missing or non-string argument `{key}`")))
}

pub fn optional_string_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub fn optional_bool_arg(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

pub fn optional_usize_arg(args: &Value, key: &str) -> Option<usize> {
    args.get(key).and_then(|v| v.as_u64()).map(|v| v as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct EchoTool;
    #[async_trait]
    impl Tool for EchoTool {
        fn name(&self) -> &str {
            "echo"
        }
        fn definition(&self) -> ToolDefinition {
            ToolDefinition::new(
                "echo",
                "echo text",
                json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}),
            )
        }
        async fn execute(&self, call: &ToolCall, _ctx: &ToolContext) -> Result<String> {
            Ok(call.arguments["text"].as_str().unwrap_or("").to_string())
        }
    }

    struct SlowTool;
    #[async_trait]
    impl Tool for SlowTool {
        fn name(&self) -> &str {
            "slow"
        }
        fn definition(&self) -> ToolDefinition {
            ToolDefinition::new("slow", "sleeps", json!({"type":"object"}))
        }
        async fn execute(&self, _call: &ToolCall, _ctx: &ToolContext) -> Result<String> {
            tokio::time::sleep(Duration::from_secs(10)).await;
            Ok("done".into())
        }
    }

    fn ctx() -> ToolContext {
        let dir = std::env::temp_dir().join(format!("mortenx-test-{}", mortenx_core::new_id("ws")));
        let ws = Arc::new(Workspace::new(&dir).unwrap());
        let mut c = ToolContext::new(ws, "t1", "r1");
        c.default_timeout_secs = 1;
        c
    }

    #[tokio::test]
    async fn registry_runs_tool_and_validates_required_args() {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(EchoTool));
        assert_eq!(reg.names(), vec!["echo".to_string()]);
        let c = ctx();
        let ok = reg
            .execute(&ToolCall::new("1", "echo", json!({"text":"hi"})), &c)
            .await;
        assert!(!ok.is_error);
        assert_eq!(ok.content, "hi");
        let missing = reg
            .execute(&ToolCall::new("2", "echo", json!({})), &c)
            .await;
        assert!(missing.is_error);
        assert!(missing.content.contains("missing required argument"));
        let unknown = reg
            .execute(&ToolCall::new("3", "nope", json!({})), &c)
            .await;
        assert!(unknown.is_error);
    }

    #[tokio::test]
    async fn registry_times_out_and_honors_cancel() {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(SlowTool));
        let c = ctx();
        let timed = reg
            .execute(&ToolCall::new("1", "slow", json!({})), &c)
            .await;
        assert!(timed.is_error);
        assert!(timed.content.contains("timed out"));

        let ctx2 = ctx();
        let token = ctx2.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            token.cancel();
        });
        let cancelled = reg
            .execute(&ToolCall::new("2", "slow", json!({})), &ctx2)
            .await;
        assert!(cancelled.is_error);
    }

    #[test]
    fn truncation_is_utf8_safe() {
        let s = "你好世界abc";
        let t = truncate_bytes(s, 8);
        assert!(t.starts_with("你好"));
        assert!(t.contains("truncated"));
        assert_eq!(truncate_bytes("short", 100), "short");
    }
}
