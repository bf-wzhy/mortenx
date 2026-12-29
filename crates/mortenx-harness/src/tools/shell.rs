use std::time::Duration;

use async_trait::async_trait;
use mortenx_core::{MortenxError, Result, ToolCall, ToolDefinition};
use serde_json::json;
use tokio::process::Command;

use super::{
    optional_string_arg, optional_usize_arg, string_arg, truncate_bytes, Tool, ToolContext,
};

/// Controlled shell execution inside the workspace.
pub struct ShellTool;

impl ShellTool {
    fn command_allowed(allowed: &[String], command: &str) -> bool {
        if allowed.is_empty() {
            return true;
        }
        let trimmed = command.trim();
        let first = trimmed.split_whitespace().next().unwrap_or("");
        allowed
            .iter()
            .any(|a| a == first || trimmed == a || trimmed.starts_with(&format!("{a} ")))
    }
}

#[async_trait]
impl Tool for ShellTool {
    fn name(&self) -> &str {
        "bash"
    }

    fn dangerous(&self) -> bool {
        true
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "bash",
            "Execute a shell command in the workspace. Disabled unless tools.shell_enabled=true.",
            json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Shell command to run"},
                    "workdir": {"type": "string", "description": "Workspace-relative working directory"},
                    "timeout_secs": {"type": "integer", "minimum": 1, "description": "Timeout override (clamped by config)"}
                },
                "required": ["command"]
            }),
        )
    }

    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        if !ctx.shell_enabled {
            return Err(MortenxError::Tool(
                "shell tool is disabled; set tools.shell_enabled=true to enable it".into(),
            ));
        }
        let command = string_arg(&call.arguments, "command")?;
        if command.trim().is_empty() {
            return Err(MortenxError::Tool("command must not be empty".into()));
        }
        if !Self::command_allowed(&ctx.shell_allowlist, &command) {
            return Err(MortenxError::Forbidden(format!(
                "command not in shell_allowlist: {}",
                command.split_whitespace().next().unwrap_or("")
            )));
        }
        let workdir = match optional_string_arg(&call.arguments, "workdir") {
            Some(w) if !w.is_empty() => ctx.workspace.resolve_existing(&w)?,
            _ => ctx.workspace.root().to_path_buf(),
        };
        if !workdir.is_dir() {
            return Err(MortenxError::Tool("workdir is not a directory".into()));
        }
        let requested = optional_usize_arg(&call.arguments, "timeout_secs")
            .unwrap_or(ctx.shell_timeout_secs as usize) as u64;
        let timeout_secs = requested.min(ctx.shell_timeout_secs.max(1));
        let timeout = Duration::from_secs(timeout_secs.max(1));

        let mut cmd = Command::new("bash");
        cmd.arg("-lc").arg(&command);
        cmd.current_dir(&workdir);
        cmd.env("MORTENX_WORKSPACE", ctx.workspace.root());
        cmd.kill_on_drop(true);
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());

        let fut = cmd.output();
        let output = tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(MortenxError::Cancelled("shell command cancelled".into())),
            res = tokio::time::timeout(timeout, fut) => match res {
                Ok(Ok(o)) => o,
                Ok(Err(e)) => return Err(MortenxError::Tool(format!("failed to spawn shell: {e}"))),
                Err(_) => return Err(MortenxError::Tool(format!("command timed out after {timeout_secs}s"))),
            }
        };

        let max = ctx.max_result_bytes;
        let mut out = String::new();
        out.push_str(&format!(
            "exit_code: {}\n",
            output.status.code().unwrap_or(-1)
        ));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stdout.is_empty() {
            out.push_str("stdout:\n");
            out.push_str(&stdout);
            if !stdout.ends_with('\n') {
                out.push('\n');
            }
        }
        if !stderr.is_empty() {
            out.push_str("stderr:\n");
            out.push_str(&stderr);
            if !stderr.ends_with('\n') {
                out.push('\n');
            }
        }
        Ok(truncate_bytes(&out, max))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Workspace;
    use crate::tools::ToolRegistry;
    use std::sync::Arc;

    fn setup(enabled: bool, allowlist: Vec<String>) -> (tempfile::TempDir, ToolContext) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        let mut ctx = ToolContext::new(ws, "t", "r");
        ctx.shell_enabled = enabled;
        ctx.shell_timeout_secs = 2;
        ctx.shell_allowlist = allowlist;
        (dir, ctx)
    }

    #[tokio::test]
    async fn disabled_shell_is_rejected() {
        let (_d, ctx) = setup(false, vec![]);
        let reg = ToolRegistry::with_builtins();
        let r = reg
            .execute(
                &ToolCall::new("1", "bash", json!({"command":"echo hi"})),
                &ctx,
            )
            .await;
        assert!(r.is_error);
        assert!(r.content.contains("disabled"));
    }

    #[tokio::test]
    async fn shell_runs_command_in_workspace() {
        let (_d, ctx) = setup(true, vec![]);
        let reg = ToolRegistry::with_builtins();
        let r = reg
            .execute(
                &ToolCall::new("1", "bash", json!({"command":"pwd && echo hello"})),
                &ctx,
            )
            .await;
        assert!(!r.is_error, "{}", r.content);
        assert!(r.content.contains("exit_code: 0"));
        assert!(r.content.contains("hello"));
        // Shells may print the workspace path differently (e.g. Git Bash maps
        // C:\\Users\\...\\Temp to /tmp and uses forward slashes), so check the
        // unique workspace directory name instead of the full display path.
        let workspace_name = ctx
            .workspace
            .root()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert!(
            r.content.lines().any(|line| line
                .trim_end_matches(['/', '\\'])
                .ends_with(&workspace_name)),
            "workspace directory not found in output: {}",
            r.content
        );
    }

    #[tokio::test]
    async fn shell_allowlist_and_workdir_escape() {
        let (_d, ctx) = setup(true, vec!["echo".into()]);
        let reg = ToolRegistry::with_builtins();
        let denied = reg
            .execute(&ToolCall::new("1", "bash", json!({"command":"ls"})), &ctx)
            .await;
        assert!(denied.is_error);
        assert!(denied.content.contains("allowlist"));
        let ok = reg
            .execute(
                &ToolCall::new("2", "bash", json!({"command":"echo ok"})),
                &ctx,
            )
            .await;
        assert!(!ok.is_error);
        let escape = reg
            .execute(
                &ToolCall::new("3", "bash", json!({"command":"echo ok","workdir":".."})),
                &ctx,
            )
            .await;
        assert!(escape.is_error);
    }

    #[tokio::test]
    async fn shell_times_out() {
        let (_d, mut ctx) = setup(true, vec![]);
        ctx.shell_timeout_secs = 1;
        let reg = ToolRegistry::with_builtins();
        let r = reg
            .execute(
                &ToolCall::new("1", "bash", json!({"command":"sleep 5"})),
                &ctx,
            )
            .await;
        assert!(r.is_error);
        assert!(r.content.contains("timed out"));
    }
}
