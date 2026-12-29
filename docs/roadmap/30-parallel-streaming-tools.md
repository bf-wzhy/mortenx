# 功能 30：工具调用异步并行执行与流式状态更新

## 目标

模型一次响应产生多个工具调用时，不再逐个同步串行执行；所有通过前置策略检查的
工具异步并发执行，并在开始/完成时异步推送状态，客户端实时看到执行进度与结果。

## 实现

### 1. Harness：并发工具执行（`mortenx-harness/src/agent.rs`）

- 工具批次拆分为：
  1. **顺序前置钩子**：对每个调用依次执行 `middlewares.before_tool`（循环检测、
     审批、调用记录），得到 `Allow` / `Deny` 决策，保持策略确定性。
  2. **异步并行执行**：所有 `Allow` 的调用构造 `FuturesUnordered<BoxFuture<_>>`
     并发执行 `ToolRegistry::execute`（每个 future 持有克隆的 `ToolContext` 与注册表）。
  3. **完成即推送**：每个 future 完成后立即执行 `after_tool` 中间件、发出
     `AgentEvent::ToolResult`，并发出包含当前已完成工具结果的 `AgentEvent::Values`
     快照；不等待同批其他工具。
  4. **最终顺序落库**：工具结果消息最终按原始 `tool_calls` 顺序写入会话并发出
     `AgentEvent::Update { node: "tools" }` 与最终 `Values` 快照，保证模型上下文顺序
     稳定。
- 被拒绝/超限（`max_tool_calls_per_turn`）调用立即以错误结果完成并同样推送事件。
- 新增事件 `AgentEvent::ToolStart { call, metadata }`：在工具实际开始执行前发出，
  metadata 包含 `status: "running"`、`turn`、`index`、`total`，用于并发运行状态展示。

### 2. Runtime：事件持久化与 SSE 映射（`mortenx-runtime/src/manager.rs`）

- 持久化 `tool.start` 事件（Trace 分类，含 `tool_call_id/name/arguments/metadata`）。
- 映射为 SSE `custom` 帧：`{"name":"tool_start","data":{...}}`；与既有
  `tool_result` 成对，前端可按 `tool_call_id` 关联并更新同一状态条目。
- 工具完成时的 `state.values` 快照使对话记录工具消息渐进出现。

### 3. Desktop：异步状态更新（`mortenx-desktop`）

- 桥接处理 `custom: tool_start`，生成 `ActivityEntry(kind="tool_start")`，
  并复用 `tool_call_id` 作为活动条目 id；`tool_result`/`tool_error` 使用同一 id。
- Activity 时间线收到同 id 事件时原地替换条目（running → 完成/错误），
  多工具时多个条目可同时处于运行中并各自独立更新。
- 新增中英文文案：`工具执行中 · {}` / `Tool running · {}`。
- 对话区通过渐进 `values` 快照实时展示已完成的工具结果卡片。

## 测试

- `mortenx-harness::agent::parallel_tool_batch_runs_concurrently_and_streams_status`：
  两个工具通过原子计数器互相等待形成屏障（串行会超时失败），验证：
  - 两个工具并发执行成功；
  - 发出两个 `ToolStart`（含 running 元数据）与两个 `ToolResult`；
  - `Values` 快照按完成数 1 → 2 渐进更新；
  - 最终工具消息按原始调用顺序（`call_a`、`call_b`）写入模型上下文。
- `mortenx-runtime` 工具运行测试新增断言：持久化 `tool.start`/`tool.result`，
  SSE 帧包含 `custom: tool_start` 与 `custom: tool_result`。
- 全工作区 `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。

## 与 deer-flow 的差异

- 尚未实现跨模型轮次的工具调用预调度或工具级细粒度进度流（如 shell stdout 实时流），
  当前以工具开始/完成为粒度的异步状态更新。
