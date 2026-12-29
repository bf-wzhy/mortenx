# 功能 28：对话返回数据流式输出（token 级增量流）

## 目标

把对话回复从"模型返回完整消息后再推送"优化为端到端流式返回：
上游模型 SSE 增量 → harness 事件 → runtime 持久化/广播 → 网关 SSE → CLI/桌面端实时渲染。

## 实现

### 1. `mortenx-llm`：Provider 流式接口

- `ModelProvider` 新增 `chat_stream(request, on_delta)`：默认实现回退到 `chat` 并一次性
  发出完整文本；`DeltaSink = Arc<dyn Fn(&str) + Send + Sync>` 用于逐块回调。
- `OpenAiProvider`
  - `build_body_with_stream(request, stream)`：`stream: true` 时附加
    `stream_options: {"include_usage": true}`（`extra` 可覆盖）。
  - `chat_stream`：POST 后按 SSE 逐行解析 `data:`，处理 `[DONE]` 与注释/keepalive，
    累加 `delta.content` 并逐块回调，同时累加 `delta.tool_calls`（`index` 分组、
    id/name/arguments 拼接）、`finish_reason` 与 `usage`。
  - 兼容忽略 `stream: true` 直接返回 JSON 的服务端（按 `Content-Type` 回退解析）。
  - 重试：仅在尚未输出任何 delta 时对可重试错误重试，避免重复文本。
- `MockProvider::chat_stream`：按 4 字符分块模拟 token 增量，供离线开发与测试。

### 2. `mortenx-harness`：增量事件

- `AgentEvent::MessageDelta { delta, metadata }`：模型流式回调时立即发出，
  metadata 含 `langgraph_node/model/turn/delta`。
- Agent 主循环改用 `provider.chat_stream`，保留取消令牌 `select!`。

### 3. `mortenx-runtime`：事件与帧

- 持久化事件 `message.delta`（`EventCategory::Message`），内容为
  `{"delta":"...","metadata":{...}}`。
- 映射为 SSE `messages-tuple` 增量帧：
  `[{"role":"assistant","content":"<delta>"}, {"delta":true,"turn":N,...}]`。
- 完整轮次结束仍发送原有 `message.assistant` 完整消息与 `state.values` 快照，
  保证回放、断线续传与最终一致性。

### 4. `mortenx-gateway` / `mortenx-cli` / `mortenx-desktop`

- 网关 SSE 端点无需新增路由，自动透传 `messages-tuple` 增量帧。
- CLI `chat`：消费 `stream_run`，识别 `delta:true` 的 `messages-tuple` 逐块
  `print!` + flush；无增量时回退到结束后打印最终回复。
- 桌面端桥接：`handle_stream_frame` 处理 `messages-tuple` 增量帧，转发
  `WorkerEvent::TranscriptDelta`；UI 追加到流式占位 assistant 消息，收到完整
  `Transcript` 快照后自然替换。

## 测试

- `mortenx-llm`：SSE 增量解析（文本/工具调用/usage）、`[DONE]` 终止、
  `build_body_with_stream` 请求体、axum 本地 SSE 服务器流式往返。
- `mortenx-runtime`：端到端事件包含 `message.delta`，流帧包含 metadata `delta:true`。
- 全工作区 `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。
