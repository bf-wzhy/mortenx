use async_trait::async_trait;
use mortenx_core::{Result, ToolCall, ToolDefinition};
use serde_json::{json, Value};

use super::{
    optional_bool_arg, optional_string_arg, optional_usize_arg, string_arg, Tool, ToolContext,
};
use crate::fs as fsw;

fn path_arg(args: &Value) -> Result<String> {
    Ok(optional_string_arg(args, "path").unwrap_or_else(|| ".".to_string()))
}

pub struct ReadFileTool;
#[async_trait]
impl Tool for ReadFileTool {
    fn name(&self) -> &str {
        "read_file"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "read_file",
            "Read a text file from the workspace. Returns lines; use offset/limit for large files.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Workspace-relative path"},
                    "offset": {"type": "integer", "minimum": 1, "description": "1-based start line"},
                    "limit": {"type": "integer", "minimum": 1, "description": "Max lines"}
                },
                "required": ["path"]
            }),
        )
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let path = string_arg(&call.arguments, "path")?;
        let offset = optional_usize_arg(&call.arguments, "offset");
        let limit = optional_usize_arg(&call.arguments, "limit");
        fsw::read_file(&ctx.workspace, &path, offset, limit)
    }
}

pub struct WriteFileTool;
#[async_trait]
impl Tool for WriteFileTool {
    fn name(&self) -> &str {
        "write_file"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "write_file",
            "Write or append text to a workspace file, creating parent directories as needed.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"},
                    "append": {"type": "boolean", "default": false}
                },
                "required": ["path", "content"]
            }),
        )
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let path = string_arg(&call.arguments, "path")?;
        let content = string_arg(&call.arguments, "content")?;
        let append = optional_bool_arg(&call.arguments, "append", false);
        let n = fsw::write_file(&ctx.workspace, &path, &content, append)?;
        Ok(format!("wrote {n} bytes to {path}"))
    }
}

pub struct EditFileTool;
#[async_trait]
impl Tool for EditFileTool {
    fn name(&self) -> &str {
        "edit_file"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "edit_file",
            "Replace an exact string in a workspace file. By default the old string must occur once.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "old_string": {"type": "string"},
                    "new_string": {"type": "string"},
                    "replace_all": {"type": "boolean", "default": false}
                },
                "required": ["path", "old_string", "new_string"]
            }),
        )
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let path = string_arg(&call.arguments, "path")?;
        let old = optional_string_arg(&call.arguments, "old_string")
            .or_else(|| optional_string_arg(&call.arguments, "old"))
            .ok_or_else(|| {
                mortenx_core::MortenxError::Tool("missing argument `old_string`".into())
            })?;
        let new = optional_string_arg(&call.arguments, "new_string")
            .or_else(|| optional_string_arg(&call.arguments, "new"))
            .ok_or_else(|| {
                mortenx_core::MortenxError::Tool("missing argument `new_string`".into())
            })?;
        let all = optional_bool_arg(&call.arguments, "replace_all", false);
        let n = fsw::edit_file(&ctx.workspace, &path, &old, &new, all)?;
        Ok(format!("replaced {n} occurrence(s) in {path}"))
    }
}

pub struct ListDirTool;
#[async_trait]
impl Tool for ListDirTool {
    fn name(&self) -> &str {
        "list_dir"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "list_dir",
            "List files and directories inside the workspace.",
            json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "default": "."},
                    "recursive": {"type": "boolean", "default": false}
                }
            }),
        )
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let path = path_arg(&call.arguments)?;
        let recursive = optional_bool_arg(&call.arguments, "recursive", false);
        let entries = fsw::list_dir(&ctx.workspace, &path, recursive)?;
        let lines: Vec<String> = entries
            .iter()
            .map(|e| {
                if e.is_dir {
                    format!("{}/", e.path)
                } else {
                    format!("{} ({} bytes)", e.path, e.size)
                }
            })
            .collect();
        if lines.is_empty() {
            Ok("(empty directory)".into())
        } else {
            Ok(lines.join("\n"))
        }
    }
}

pub struct GlobTool;
#[async_trait]
impl Tool for GlobTool {
    fn name(&self) -> &str {
        "glob"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "glob",
            "Find workspace files matching a glob pattern (e.g. `**/*.rs`).",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string"},
                    "max_results": {"type": "integer", "default": 200}
                },
                "required": ["pattern"]
            }),
        )
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let pattern = string_arg(&call.arguments, "pattern")?;
        let max = optional_usize_arg(&call.arguments, "max_results").unwrap_or(200);
        let files = fsw::glob_files(&ctx.workspace, &pattern, max)?;
        if files.is_empty() {
            Ok("no matches".into())
        } else {
            Ok(files.join("\n"))
        }
    }
}

pub struct GrepTool;
#[async_trait]
impl Tool for GrepTool {
    fn name(&self) -> &str {
        "grep"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            "grep",
            "Search workspace file contents with a regular expression.",
            json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string"},
                    "path": {"type": "string"},
                    "case_insensitive": {"type": "boolean", "default": false},
                    "max_results": {"type": "integer", "default": 100}
                },
                "required": ["pattern"]
            }),
        )
    }
    async fn execute(&self, call: &ToolCall, ctx: &ToolContext) -> Result<String> {
        let pattern = string_arg(&call.arguments, "pattern")?;
        let path = optional_string_arg(&call.arguments, "path");
        let ci = optional_bool_arg(&call.arguments, "case_insensitive", false);
        let max = optional_usize_arg(&call.arguments, "max_results").unwrap_or(100);
        let hits = fsw::grep_files(&ctx.workspace, &pattern, path.as_deref(), ci, max)?;
        if hits.is_empty() {
            return Ok("no matches".into());
        }
        Ok(hits
            .iter()
            .map(|h| format!("{}:{}:{}", h.path, h.line, h.text))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Workspace;
    use crate::tools::{string_arg, ToolRegistry};
    use serde_json::json;
    use std::sync::Arc;

    fn ctx() -> ToolContext {
        let dir = tempfile::tempdir().unwrap();
        let ws = Arc::new(Workspace::new(dir.path()).unwrap());
        // Leak tempdir path lifetime by using workspace root itself; tests never delete it.
        std::mem::forget(dir);
        ToolContext::new(ws, "t", "r")
    }

    #[tokio::test]
    async fn write_read_edit_list_glob_grep_roundtrip() {
        let reg = ToolRegistry::with_builtins();
        let ctx = ctx();
        let r = reg
            .execute(
                &ToolCall::new(
                    "1",
                    "write_file",
                    json!({"path":"src/a.txt","content":"hello\nworld\n"}),
                ),
                &ctx,
            )
            .await;
        assert!(!r.is_error, "{}", r.content);
        let r = reg
            .execute(
                &ToolCall::new(
                    "2",
                    "read_file",
                    json!({"path":"src/a.txt","offset":2,"limit":1}),
                ),
                &ctx,
            )
            .await;
        assert_eq!(r.content, "world");
        let r = reg
            .execute(
                &ToolCall::new(
                    "3",
                    "edit_file",
                    json!({"path":"src/a.txt","old_string":"world","new_string":"mortenx"}),
                ),
                &ctx,
            )
            .await;
        assert!(!r.is_error);
        assert_eq!(
            reg.execute(
                &ToolCall::new("4", "read_file", json!({"path":"src/a.txt"})),
                &ctx
            )
            .await
            .content,
            "hello\nmortenx"
        );
        let r = reg
            .execute(
                &ToolCall::new("5", "list_dir", json!({"recursive":true})),
                &ctx,
            )
            .await;
        assert!(r.content.contains("src/a.txt"));
        let r = reg
            .execute(
                &ToolCall::new("6", "glob", json!({"pattern":"**/*.txt"})),
                &ctx,
            )
            .await;
        assert_eq!(r.content, "src/a.txt");
        let r = reg
            .execute(
                &ToolCall::new(
                    "7",
                    "grep",
                    json!({"pattern":"morten","case_insensitive":true}),
                ),
                &ctx,
            )
            .await;
        assert!(r.content.contains("src/a.txt:2:mortenx"));
        let err = reg
            .execute(
                &ToolCall::new("8", "read_file", json!({"path":"../secret"})),
                &ctx,
            )
            .await;
        assert!(err.is_error);
        let _ = string_arg(&json!({"a":"b"}), "a").unwrap();
    }
}
