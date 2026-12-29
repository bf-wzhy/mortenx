# 功能对照矩阵（deer-flow → mortenx）

状态图例：`✅ 已实现` / `🟡 部分实现` / `⬜ 未实现（非目标）`。
所有 ✅/🟡 项均有对应源码、单元/集成测试与 `docs/roadmap/*.md` 说明。

| deer-flow 能力 | mortenx 对应 | 状态 | 说明 |
| --- | --- | --- | --- |
| AppConfig / config.yaml / 环境变量 | `mortenx-core::config` | ✅ | YAML + `$VAR`/`${VAR}` 展开 + 校验；见 01 |
| Message / ToolCall / ToolMessage | `mortenx-core::types` | ✅ | 文本/多模态内容、tool_calls、Usage、token 估算；见 01 |
| Run 事件信封与目录 | `mortenx-core::event` | ✅ | 信封字段对齐，核心事件类型；见 01/09 |
| 模型工厂 / OpenAI-compatible 提供者 | `mortenx-llm::openai` | ✅ | chat/completions、工具调用、SSE 流式增量、重试；见 02/28 |
| Mock 提供者（测试用） | `mortenx-llm::MockProvider` | ✅ | 脚本响应、延迟、请求记录；见 02 |
| 本地沙箱 / 路径约束 | `mortenx-harness::sandbox` | ✅ | canonicalize、拒绝 `..`/绝对/符号链接；见 03 |
| 文件工具（read/write/edit/list/glob/grep） | `mortenx-harness::tools::fs` | ✅ | 参数 schema、结果截断；见 03/04 |
| 受控 shell 工具 | `mortenx-harness::tools::shell` | ✅ | 默认禁用、allowlist、超时、取消；见 04 |
| 工具注册表与 schema 校验 | `mortenx-harness::tools` | ✅ | 必填参数校验、并发执行、超时；见 04 |
| Lead agent 循环 / 系统提示 | `mortenx-harness::agent` | ✅ | max_turns、取消、并行工具批处理与异步状态事件；见 05/30 |
| 中间件链（循环检测/错误处理/token 用量/预算） | `mortenx-harness::middleware` | ✅ | before/after model & tool 钩子；见 05 |
| Skills（SKILL.md 解析与激活） | `mortenx-harness::skills` | ✅ | frontmatter、目录发现、CRUD、斜杠激活、提示注入；见 06 |
| Memory（持久记忆注入/更新） | `mortenx-harness::memory` | ✅ | JSON 持久化、关键词检索、remember/recall 工具；见 06 |
| 上下文压缩 | `mortenx-harness::compaction` | ✅ | 确定性提取式摘要 + tool 配对边界；见 07 |
| 自动标题 | `TitleMiddleware` | ✅ | 首轮启发式标题 + custom 事件；见 07 |
| HITL 工具审批 | `ApprovalMiddleware` | ✅ | auto/always/never、规则 glob、回调；见 05/07 |
| 待办清单（plan mode） | `mortenx-harness::tools::todo` | ✅ | todo 工具 + custom 事件；见 07 |
| Subagents（task 工具） | `mortenx-harness::subagents` | 🟡 | 单层子智能体、并发信号量、工作区共享；无多类型/独立快照；见 08 |
| MCP stdio 客户端 | `mortenx-harness::mcp` | 🟡 | initialize/list/call、工具适配、失败跳过；仅 stdio；见 08 |
| SQLite 持久化 / checkpointer | `mortenx-runtime::store` | ✅ | 线程/运行/事件/检查点/项目/文档/上传/任务；见 09 |
| RunManager / 取消 / 事件广播 | `mortenx-runtime::manager` | ✅ | 幂等、多任务策略、SSE 回放+实时、取消；见 09 |
| Gateway 健康检查 / 模型 API | `mortenx-gateway` | ✅ | Bearer 鉴权、CORS、Trace-Id；见 10 |
| Gateway `/api/threads` `/api/runs` | `mortenx-gateway` | ✅ | 线程 CRUD/搜索/状态/历史/目标/活动；见 11 |
| LangGraph 兼容别名 `/api/langgraph/*` | `mortenx-gateway` | 🟡 | 核心线程/运行/流端点别名；非字节级完整兼容；见 11 |
| SSE 流式（values/messages/updates/custom/error/end） | `mortenx-gateway` | ✅ | 模型 token 级增量 `messages-tuple` 流 + 完整快照 + `tool_start`/`tool_result` 异步状态；`stream_mode` 未过滤；见 11/28/30 |
| 上传 / 产物 API | `mortenx-gateway` | 🟡 | multipart/JSON 上传、工作区产物读取/下载；无归档/交付校验；见 12 |
| Skills / Memory API | `mortenx-gateway` | ✅ | CRUD、导出、检索、禁用 503；见 12 |
| Projects / Trash API | `mortenx-gateway` | 🟡 | 项目/文档/归档/回收站/清除 + 会话归属移动与公共数据区域上传；无内容寻址与按天清理；见 12/29/31 |
| Scheduled tasks | `mortenx-gateway` / `mortenx-runtime` | 🟡 | CRUD + 手动触发 + 后台轮询自动运行（interval/@hourly/@daily/next_run_at）；无完整 cron 表达式；见 12/40/41 |
| CLI（init/doctor/serve/run/chat/threads/skills/search/stats/tasks） | `mortenx-cli` | ✅ | 见 13/32–40 |
| 集成/端到端测试 | 各 crate `tests/` | ✅ | runtime/gateway/cli 全覆盖 100+ 用例；见 14 |
| 桌面端聊天界面（侧边栏/线程/Markdown/流式/活动与文件面板） | `mortenx-desktop`（gpui-kit） | ✅ | 现代深/浅主题、Enter 发送、取消运行、产物预览；见 16–18 |
| 桌面端管理视图（Skills/Memory/Projects/Settings） | `mortenx-desktop` | ✅ | CRUD + 主题切换 + 配置概览；见 19 |
| 桌面端 Worker 桥接（harness/runtime 直连） | `mortenx-desktop::bridge` | ✅ | 独立线程 Tokio + futures mpsc + 事件映射；见 17 |
| 桌面端 UI 自动化测试 | gpui-kit headless test | ✅ | 渲染/导航/发送命令/流式状态收敛；见 20 |
| 桌面端国际化（中文 / English） | `mortenx-desktop::i18n` | ✅ | 类型安全双语表、实时切换、偏好持久化；见 27 |
| Next.js 前端 | — | ⬜ | 非目标 |
| IM 渠道（Slack/飞书/Telegram...） | — | ⬜ | 非目标 |
| 远程云沙箱（boxd/veFaaS/E2B...） | — | ⬜ | 非目标 |
| 知识库 / 向量检索 | — | ⬜ | 非目标 |
| 企业鉴权 / OAuth / 复杂 RBAC | — | ⬜ | 非目标（仅静态 API Key） |
| PostgreSQL/Redis 多进程运行时 | — | ⬜ | 非目标（单机 SQLite + 进程内运行） |
