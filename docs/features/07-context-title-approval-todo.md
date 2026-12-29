# 功能 7：上下文压缩、自动标题、人工审批与待办（compaction / title / approval / todo）

## 目标

对齐 deer-flow 的 `SummarizationMiddleware`、`TitleMiddleware`、HITL 审批与
`TodoListMiddleware`（plan mode）的核心行为。

## 交付内容

### 上下文压缩（`compaction.rs` + `SummarizationMiddleware`）

- `compact_messages(messages, max_tokens, keep_last, max_summary_chars)`：
  - 总 token 估算未超预算时原样返回
  - 超预算时保留所有原始 system 消息与最近 `keep_last` 条非 system 消息
  - 保留后缀若以 `tool` 消息开头，自动向前回退到 assistant tool call，
    保持 tool_call/tool_result 成对
  - 较早消息折叠为一条隐藏的 system 摘要消息（`## Conversation Summary`，
    每条消息截断 200 字符，总长受 `max_summary_chars` 限制）
  - 返回 `{messages, compacted, summarized, summary}`
- `SummarizationMiddleware::before_model` 调用压缩，并发出
  `custom: context_compacted` 事件（含折叠消息数与压缩后估算 token）

### 自动标题（`TitleMiddleware` + `derive_title`）

- 第 1 轮模型响应后，基于最近用户消息（去掉 `/skill` 前缀）生成标题，
  退化时使用响应首行；压缩空白、截断 40 字符、去除尾部标点
- 写入 `ctx.title` 并发出 `custom: title` 事件；后续轮次不覆盖
- 空标题回退为 `New Conversation`

### 人工审批（`ApprovalMiddleware`，见功能 5）

- `approval_mode`: `auto`（仅规则触发）/ `always`（每次工具调用）/ `never`（危险工具拒绝）
- `approval_rules`: `{tool, argument_key, patterns}` glob 匹配工具参数
- 配置了 `ApprovalCallback` 时发出 `custom: approval_request` 并等待决定；
  拒绝/异常转换为带原因的 error ToolResult
- 未配置回调且 `always` 模式时 fail-closed 拒绝

### 待办工具（`tools/todo.rs`）

- 工具名 `todo`，参数 `todos: [{id?, content, status?}]`
- 状态仅允许 `pending|in_progress|completed|cancelled`
- 写入共享 `RunContext.todo`，发出 `custom: todo` 事件，返回可读清单
  （`[ ]` / `[~]` / `[x]` / `[-]`）
- 空数组清空清单；通过 `ToolContext.todo` / `ToolContext.sink` 与运行上下文共享

## 测试

- 压缩：未超预算不变；超预算保留 system + 摘要 + 最近消息且 token 下降；
  tool 配对边界；摘要字符上限
- 中间件：压缩触发 `context_compacted` 事件；标题只生成一次并发出 `title` 事件
- Todo 工具：更新/事件/非法状态拒绝
- 审批：规则匹配、approver 拒绝、never 模式拒绝（见 middleware 测试）

## 与 deer-flow 的差异

- 压缩摘要为确定性提取式摘要，未调用 LLM 生成语义摘要；未持久化“context:memory”
  审计事件与原始消息归档。
- 标题为启发式生成，未调用 LLM；未实现 schedule/suggester 等标题扩展。
- 审批为单次内存回调，未实现持久化审批记录、恢复运行时审批与前端 HITL 长连接。
- 未实现 `goal` 工具/目标续跑（仅保留 `Goal` 类型与 API 占位）。
