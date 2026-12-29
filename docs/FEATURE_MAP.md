# 功能对照矩阵（deer-flow → mortenx）

状态图例：`✅ 已实现` / `🟡 部分实现` / `⬜ 未实现（非目标）`。每个里程碑完成后更新本表。

| deer-flow 能力 | mortenx 对应 | 状态 | 说明 |
| --- | --- | --- | --- |
| AppConfig / config.yaml / 环境变量 | `mortenx-core::config` | ⬜ | 第 1 步 |
| Message / ToolCall / ToolMessage | `mortenx-core::types` | ⬜ | 第 1 步 |
| Run 事件信封与目录 | `mortenx-core::event` | ⬜ | 第 1 步 |
| 模型工厂 / OpenAI-compatible 提供者 | `mortenx-llm` | ⬜ | 第 2 步 |
| Mock 提供者（测试用） | `mortenx-llm::mock` | ⬜ | 第 2 步 |
| 本地沙箱 / 路径约束 | `mortenx-harness::sandbox` | ⬜ | 第 3 步 |
| 文件工具（read/write/edit/list/glob/grep） | `mortenx-harness::tools::fs` | ⬜ | 第 3 步 |
| 受控 shell 工具 | `mortenx-harness::tools::shell` | ⬜ | 第 4 步 |
| 工具注册表与 schema 校验 | `mortenx-harness::tools` | ⬜ | 第 4 步 |
| Lead agent 循环 / 系统提示 | `mortenx-harness::agent` | ⬜ | 第 5 步 |
| 中间件链（循环检测/错误处理/token 用量） | `mortenx-harness::middleware` | ⬜ | 第 5 步 |
| Skills（SKILL.md 解析与激活） | `mortenx-harness::skills` | ⬜ | 第 6 步 |
| Memory（持久记忆注入/更新） | `mortenx-harness::memory` | ⬜ | 第 6 步 |
| 上下文压缩 / 自动标题 | `mortenx-harness::middleware` | ⬜ | 第 7 步 |
| HITL 工具审批 | `mortenx-harness::approvals` | ⬜ | 第 7 步 |
| 待办清单（plan mode） | `mortenx-harness::tools::todo` | ⬜ | 第 7 步 |
| Subagents（task 工具） | `mortenx-harness::subagents` | ⬜ | 第 8 步 |
| MCP stdio 客户端 | `mortenx-harness::mcp` | ⬜ | 第 8 步 |
| SQLite 持久化 / checkpointer | `mortenx-runtime::store` | ⬜ | 第 9 步 |
| RunManager / 取消 / 事件广播 | `mortenx-runtime::manager` | ⬜ | 第 9 步 |
| Gateway `/api/threads` `/api/runs` | `mortenx-gateway` | ⬜ | 第 11 步 |
| LangGraph 兼容别名 `/api/langgraph/*` | `mortenx-gateway` | ⬜ | 第 11 步 |
| SSE 流式（values/messages/updates/custom/error/end） | `mortenx-gateway` | ⬜ | 第 11 步 |
| 上传 / 产物 API | `mortenx-gateway` | ⬜ | 第 12 步 |
| Skills / Memory API | `mortenx-gateway` | ⬜ | 第 12 步 |
| Projects / Trash API | `mortenx-gateway` | ⬜ | 第 12 步 |
| Scheduled tasks（基础 CRUD） | `mortenx-gateway` | ⬜ | 第 12 步 |
| 鉴权（Bearer API Key） | `mortenx-gateway` | ⬜ | 第 10 步 |
| CLI（init/doctor/serve/chat/...） | `mortenx-cli` | ⬜ | 第 13 步 |
| Next.js 前端 | — | ⬜ | 非目标 |
| IM 渠道（Slack/飞书/Telegram...） | — | ⬜ | 非目标 |
| 远程云沙箱 | — | ⬜ | 非目标 |
| 知识库 / 检索索引 | — | ⬜ | 非目标 |
| 企业鉴权 / OAuth / 复杂 RBAC | — | ⬜ | 非目标 |
