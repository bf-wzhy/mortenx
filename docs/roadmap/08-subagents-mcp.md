# 功能 8：子智能体与 MCP stdio 客户端（mortenx-harness::subagents / mcp）

## 目标

对齐 deer-flow 的 `deerflow/subagents`（task 工具、子循环、并发上限）与
`deerflow/mcp`（stdio MCP 工具接入）的核心能力。

## 交付内容

### 子智能体（`subagents.rs`）

- **`SubagentRunner`**
  - 持有 provider、基础工具注册表（不含 `task`，避免递归）、工作区、
    模型名、`subagents.max_turns`、共享 `Semaphore`（`max_concurrent`）
  - `run(prompt, cancel) -> SubagentOutcome`：
    - 获取并发许可（与取消令牌竞争）
    - 构造独立 `Agent`（系统提示为聚焦子任务模式、继承中间件链）
    - 返回 `{status, text, messages, usage, error}`，`text` 为最终 assistant 消息
- **`task` 工具**（`SubagentTool`）
  - 参数 `{prompt}`（兼容 `description` 别名）
  - 返回 `sub-agent (success) finished:\n<报告>` 或带状态/原因的错误 ToolResult
- **`registry_with_subagents(base, runner)`**：克隆基础注册表并注册 `task`
- **`Agent::from_config` 自动接线**：`subagents.enabled=true` 时自动注册 `task` 工具

### MCP stdio 客户端（`mcp.rs`）

- **`McpClient`**
  - 按 `McpServerConfig{name, command, args, env, enabled}` 启动子进程（stdio 管道，
    stderr 继承，`kill_on_drop`）
  - JSON-RPC 2.0 行分隔协议，`Mutex<Transport>` 串行化请求/响应，
    匹配 `id`、跳过通知与其它响应、处理 `error` 对象
  - 握手：`initialize`（protocolVersion 2024-11-05、clientInfo）
    + `notifications/initialized` 通知
  - `list_tools()` → `McpToolInfo{name, description, input_schema}`
  - `call_tool(name, arguments)` → 拼接 content 中 text；`isError=true` 转为错误
  - 请求超时 20s
- **`McpToolAdapter`**（实现 `Tool`）
  - 暴露名 `mcp__<server>__<tool>`，描述带 `[MCP:server]` 前缀，
    参数 schema 直接使用远端 `inputSchema`
  - 执行时转发到远端原始工具名
- **`register_mcp_server` / `register_configured_servers`**
  - 连接并注册工具；配置中禁用的跳过，连接失败的记录 warning 并跳过（不阻断启动）
  - 返回注册的工具名列表

## 测试

- 子智能体：Runner 执行工具循环并在共享工作区落盘；`task` 工具返回子报告；
  未注册 `task` 时返回 unknown tool
- MCP：使用临时 Python 脚本作为 mock MCP server，验证 initialize / tools/list /
  tools/call / isError；注册到 ToolRegistry 后通过注册表调用（含必填参数校验）；
  失败/禁用 server 被跳过
- 子智能体并发上限由 `Semaphore` 保证，取消令牌可中断等待

## 与 deer-flow 的差异

- 子智能体当前为单层（`task` 不再暴露给子智能体），未实现多类型 subagent 配置
  （`general-purpose`/`bash` 等）、独立上下文快照与子智能体事件流持久化。
- MCP 仅支持 stdio；未实现 HTTP/SSE 传输、OAuth、工具缓存、任务型 MCP、
  用户级 MCP 配置与审批。
