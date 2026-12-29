# 功能 5：Agent 循环、中间件管线与系统提示（mortenx-harness::agent / middleware / prompt）

## 目标

对齐 deer-flow `deerflow/agents/lead_agent` 与 `agents/middlewares` 的核心执行模型：
系统提示 + 模型/工具循环 + 可插拔中间件钩子 + 事件发射 + 取消/超时/预算控制。

## 交付内容

### `Agent` 与 `AgentSettings`（`agent.rs`）

- `Agent::from_config(...)`：依据 `AppConfig` 组装 provider、内置工具注册表、
  `ToolContext`、默认中间件链与 `AgentSettings`
- `Agent::run(messages, RunContext) -> AgentOutcome`
  - 自动在消息头部补全 system 消息（支持自定义 `agent.system_prompt`、
    动态 section 追加）
  - 轮次控制：`agent.max_turns`；超限返回 `status=error`、`stop_reason=recursion_capped`
  - 每轮：`before_model` → `ModelProvider::chat`（与取消令牌 select）→ 累计 usage →
    `after_model` → 若含 tool_calls 则逐个 `before_tool` 决策（允许/拒绝）→
    执行工具（未知/参数错误/超时/取消转为 error ToolResult）→ `after_tool` →
    追加 ToolMessage → 下一轮
  - 单轮工具调用数量上限 `max_tool_calls_per_turn`，超出部分生成错误结果
  - 发射事件：`AgentEvent::{Message, Values, Update(node=model|tools), ToolResult, Custom}`
  - 最终返回：状态、完整消息、本次新增消息、usage、错误、stop_reason、title、turns、metadata
- `RunContext`：thread/run id、模型、轮次、累计 usage、停止请求/原因、最近工具调用、
  metadata、事件 sink、取消令牌、循环检测配置、token 预算配置、审批回调等
- `AgentEvent` + `EventSink`：`NoopSink`、`CollectingSink`（测试断言）、`MultiSink`
- `AgentOutcome.status` 使用 `mortenx_core::RunStatus`
  （`pending|running|success|error|cancelled|interrupted`）

### 中间件（`middleware.rs`）

`trait Middleware` 钩子：`before_model` / `after_model` / `before_tool` / `after_tool` / `after_run`；
`MiddlewareChain` 顺序执行并在 `before_tool` 遇到 `Deny` 时短路。

| 中间件 | 行为 |
| --- | --- |
| `ApprovalMiddleware` | 依据 `approval_mode`（auto/always/never）与 `approval_rules`（glob 匹配参数如 command）决定放行/拒绝/调用 `ApprovalCallback` 并发出 `approval_request` 自定义事件 |
| `LoopDetectionMiddleware` | 在窗口内统计相同工具+规范化参数调用次数，达到 `max_repeated_calls` 时拒绝并提示换方法 |
| `ToolCallRecorder` | 记录已放行工具调用签名（窗口限制避免无限增长） |
| `ToolOutputBudgetMiddleware` | 截断超长工具结果 |
| `ToolErrorHandlingMiddleware` | 工具失败时发出 `tool_error` 事件 |
| `TokenUsageMiddleware` | 每次模型调用后发出 `token_usage` 自定义事件 |
| `TokenBudgetMiddleware` | 达到 warn 阈值注入系统警告消息；达到 hard stop 设置 `stop_reason=token_budget_exceeded` 终止 |

### 提示词（`prompt.rs`）

- `DEFAULT_SYSTEM_PROMPT`：工作区/工具使用原则
- `build_system_prompt(config, dynamic_sections)`：支持配置覆盖、plan mode 提示追加、
  动态段（记忆/技能/项目）拼接

## 测试

- 简单文本 run：事件序列、system 注入、请求记录
- 工具调用闭环：write_file 真实落盘、消息顺序、tools 节点更新事件
- 循环检测：重复调用被拒绝并返回提示
- max_turns 超限：错误状态 + `recursion_capped`
- 取消：运行中取消返回 `cancelled`
- provider 错误：`status=error`
- 中间件单测：循环检测、截断、token 预算警告/硬停、审批规则

## 与 deer-flow 的差异

- deer-flow 中间件基于 LangGraph 图节点（十余个钩子节点）；mortenx 使用轻量
  Rust trait 管线，保留 before/after model & tool 语义。
- 尚未接入：记忆/技能注入（功能 6）、摘要压缩/标题（功能 7）、上传/图片处理、
  PII 脱敏、模型错误重试中间件（重试在 provider 层）、HITL 持久化审批状态。
