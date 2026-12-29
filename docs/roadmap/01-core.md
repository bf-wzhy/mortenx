# 功能 1：核心领域类型与配置（mortenx-core）

## 目标与范围

提供所有 crate 共享的基础类型，对应 deer-flow `deerflow/types`、`deerflow/config` 的核心子集：

- **消息模型**（`message.rs`）
  - `Role`：`system | user | assistant | tool`
  - `Content`：纯文本或 `ContentPart` 数组（文本/图片 URL），兼容 OpenAI 消息格式
  - `Message`：`id`、`role`、`content`、`name`、`tool_calls`、`tool_call_id`、
    `metadata`、`created_at`、`hidden`
  - `Usage`：输入/输出/总 token 统计
  - `estimated_tokens()`：ASCII 按 4 字节/token、CJK 按 1.5 字节/token 估算，
    用于上下文压缩与 token 预算
- **工具协议**（`tool.rs`）：`ToolCall`、`ToolResult`、`ToolDefinition`，
  含 OpenAI `function` tool 序列化
- **事件模型**（`event.rs`）
  - `EventCategory`：message/trace/outputs/error/middleware/context/subagent/workspace/custom
  - `RunEvent`：对齐 deer-flow 事件信封
    `{thread_id, run_id, seq, event_type, category, content, metadata, created_at}`
  - `StreamFrame`：SSE 帧（`event` + `data`）
- **错误模型**（`error.rs`）：`MortenxError` 统一错误枚举 + HTTP 状态码映射
- **配置**（`config.rs`）
  - `AppConfig` 覆盖 server/models/agent/tools/sandbox/memory/skills/subagents/
    summarization/loop_detection/token_budget/storage/mcp/scheduler/projects/auth
  - YAML 解析、`$VAR` / `${VAR}` 环境变量替换、默认值、`validate()` 校验
  - `model(name)` 按名称/显示名解析默认模型

## 关键设计

- `Content` 使用 `#[serde(untagged)]`，因此 API 与持久化 JSON 同时接受
  `"hello"` 与 `[{"type":"text","text":"hello"}]`。
- 配置采用“宽松默认 + 严格校验”：未知字段进入 `ModelConfig.extra`，重复模型名、
  未知 `default_model`、`max_turns == 0`、不支持的 `config_version` 被拒绝。
- 事件信封字段与 deer-flow `contracts/run_event_stream_contract.json` 保持一致，
  便于后续 SSE 与持久化直接复用。

## 示例

```rust
use mortenx_core::{parse_config_str, Message, ToolCall};

let cfg = mortenx_core::config::parse_config_str(r#"
models:
  - {name: mock, provider: mock, model: mock-1}
default_model: mock
"#).unwrap();
assert_eq!(cfg.default_model_name(), Some("mock"));

let m = Message::assistant_tool_calls(
    "".into(),
    vec![ToolCall::new("call_1", "read_file", serde_json::json!({"path": "a.txt"}))],
);
assert_eq!(m.tool_calls.len(), 1);
```

## 测试

`cargo test -p mortenx-core`：默认配置有效、环境变量展开、重复模型拒绝、
未知默认模型拒绝、模型名/显示名解析。

## 与 deer-flow 的差异

- Python 的 Pydantic 配置模型（`config/*.py` 约 60 个文件）合并为单一 `AppConfig`
  结构，保留最常用的配置域；未覆盖的高级字段（如 request_admission、
  checkpointer 细项、channel 配置）后续按需扩展。
- 未实现 LangGraph 的 reducer/overwrite 语义（`__overwrite__`），目标/消息合并由
  runtime 层显式处理。
