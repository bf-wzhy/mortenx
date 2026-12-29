# 功能 2：模型抽象与 OpenAI 兼容客户端（mortenx-llm）

## 目标

对齐 deer-flow `deerflow/models/` 的核心能力：统一模型调用接口、OpenAI-compatible
Chat Completions 适配、重试与离线 Mock。

## 交付内容

- **`ModelProvider` trait**：`provider_name()`、`model_name()`、`chat(ChatRequest) -> ModelResponse`
- **`ChatRequest` / `ModelResponse`**：
  - 请求包含 `model/messages/tools/max_tokens/temperature/top_p/thinking/extra`
  - 响应包含标准化 `Message`（文本或 tool_calls）、`usage`、`finish_reason`、`raw`
- **`OpenAiProvider`**（`openai.rs`）
  - 支持 `openai` / `openai-compatible` / `deepseek` / `vllm` / `ollama` provider 类型
  - 默认 `base_url=https://api.openai.com/v1`，`POST {base}/chat/completions`
  - 消息转换：system/user/assistant/tool；assistant tool_calls → OpenAI function 格式；
    tool 消息带 `tool_call_id` 并移除 `name`
  - 工具定义序列化为 `{type:"function", function:{...}}`，`tool_choice: auto`
  - 响应解析：字符串/内容数组、tool_calls 参数 JSON 解析失败时降级为 `{"raw": ...}`、
    `usage` 映射 prompt/completion/total tokens
  - 错误分类：超时/连接/HTTP 状态码/非法 JSON；非 2xx 截断错误体
- **重试策略**：`RetryConfig`（默认 3 次、指数退避 300ms 起、上限 4s），
  仅对 429/5xx/timeout/connection/rate limit 等可重试错误生效
- **`MockProvider`**：脚本化响应队列、请求记录、可配置延迟；队列为空时回显最后一条
  用户消息，支持离线开发与测试
- **工厂**：`create_provider(&ModelConfig)`，未知 provider 返回配置错误

## 测试

- Mock 回显与脚本响应顺序、请求记录
- 重试：可重试错误按次数重试成功；不可重试错误只尝试一次
- OpenAI 请求体构造（消息/工具/tool_call/tool 消息）
- 文本响应与工具调用响应解析、非法参数降级、缺失 choices 报错
- 使用 axum 本地假服务器完成一次真实 HTTP 往返

## 与 deer-flow 的差异

- 暂未实现 Anthropic/Gemini 原生协议、Responses API continuation、模型 fallback 链、
  circuit breaker、请求限流（RPM/TPM）。
- 已通过 `chat_stream` 与 `stream: true` SSE 解析实现 token 级增量流（详见 28）；
  仍保留非流式 `chat` 作为兼容接口。

## 修复补充：模型配置名与上游模型字段

- `ModelConfig.name` 仅作为本系统内的模型配置/展示名（选择模型、运行记录、API 列表）。
- `OpenAiProvider::build_body` 固定使用 `ModelConfig.model` 作为请求体 `"model"` 字段，
  即使调用方 `ChatRequest.model` 传入的是本地配置名，也不会把本地名称发给云端模型。
- 对应回归测试见 `mortenx-llm::openai::build_body_uses_configured_model_field_not_local_name`、
  `mortenx-harness` 与 `mortenx-runtime`（详见功能 15）。
