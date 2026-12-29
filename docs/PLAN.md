# 重写规划（Plan）

## 1. 目标

将 deer-flow 的 Python 实现重写为 Rust 项目 **mortenx**，交付两部分能力：

1. **Agent Harness SDK**：可嵌入其他 Rust 应用的库，提供模型抽象、消息与工具协议、
   中间件化 agent 循环、内置工具与工作区沙箱、技能（Skills）、记忆（Memory）、
   子智能体（Subagents）、上下文压缩、循环检测、人工审批（HITL）等。
2. **Agent 平台应用**：axum 实现的 Gateway HTTP/SSE 服务与 CLI，提供线程、
   运行、事件流、检查点、上传/产物、技能/记忆/项目等管理与 API，兼容
   deer-flow 的核心 REST 约定（`/api/threads`、`/api/threads/{id}/runs`、
   `/api/langgraph/*` 别名等）。

## 2. 范围与非目标

### 在范围内（本次重写覆盖）

| 领域 | 能力 |
| --- | --- |
| 核心领域模型 | Message/Content/ToolCall/ToolResult、Thread、Run、事件、错误、ID |
| 配置 | `config.yaml` + 环境变量替换、默认值、`config_version` |
| 模型 | Provider trait、OpenAI-compatible Chat Completions、Mock、流式增量、重试 |
| 沙箱工具 | 工作区路径约束、read/write/edit/list/glob/grep、受控 shell、命令超时与截断 |
| Agent 循环 | 系统提示、工具调用循环、最大轮数、取消、中间件管线 |
| 中间件 | 循环检测、工具错误处理、输出截断、token 用量、token 预算、HITL 审批、标题生成 |
| 技能 | SKILL.md frontmatter 解析、目录发现、按需加载、注入提示 |
| 记忆 | 文件/JSON 记忆存储、检索注入、更新去重 |
| 上下文管理 | 消息 token 估算、摘要压缩（LLM/截断两级） |
| 子智能体 | `task` 工具、受限子循环、并发上限、结果回填 |
| MCP | stdio JSON-RPC 客户端：initialize / tools/list / tools/call，工具注册 |
| 运行时 | 线程/运行持久化（SQLite）、检查点、事件日志（thread 内单调 seq）、SSE 回放 |
| 网关 | 健康检查、模型列表、线程 CRUD、运行创建/等待/取消/流式、事件、历史、上传、产物、技能、记忆、项目、定时任务（基础） |
| 鉴权 | 可选 Bearer API Key / PAT 风格令牌、CORS |
| CLI | `init`、`doctor`、`serve`、`chat`、`run`、`threads`、`skills` |

### 非目标（本轮不做，文档中显式标注）

- 前端 Next.js UI（仅提供 API 与 CLI）。
- 多租户 IM 渠道（Slack/飞书/Telegram 等）。
- 远程云沙箱（boxd/veFaaS/E2B 等）。
- 与 LangGraph SDK 的 100% 字节级兼容；保留核心端点与事件语义，差异见 FEATURE_MAP。
- 企业级 SSO、复杂 RBAC、OAuth、知识库向量检索。

## 3. 技术选型

| 组件 | 选择 | 理由 |
| --- | --- | --- |
| 工具链 | mise（rust stable） | 用户要求；仓库内 `mise.toml` 固定 |
| 异步运行时 | tokio | Rust 生态标准 |
| HTTP 服务 | axum + tower-http | 轻量、类型安全、原生 SSE |
| HTTP 客户端 | reqwest（rustls） | 无需系统 OpenSSL |
| 持久化 | rusqlite（bundled） | 单文件、零外部服务，可平滑换 Postgres 仓储层 |
| 序列化 | serde / serde_json / serde_yaml | 配置与 API |
| CLI | clap | 标准 |
| 日志 | tracing + tracing-subscriber | 结构化日志 |
| 错误 | thiserror / anyhow | 库层精确、应用层便捷 |

## 4. Crate 划分

```
mortenx/
├── Cargo.toml (workspace)
├── mise.toml
├── crates/
│   ├── mortenx-core/     # 领域类型、配置、错误、事件、工具协议
│   ├── mortenx-llm/      # ModelProvider、OpenAI-compatible、Mock
│   ├── mortenx-harness/  # 工具、沙箱、agent 循环、中间件、skills、memory、subagents、MCP
│   ├── mortenx-runtime/  # Thread/Run/Checkpoint/Event 存储与运行管理器
│   ├── mortenx-gateway/  # axum HTTP/SSE 服务
│   └── mortenx-cli/      # 命令行入口
└── docs/
```

依赖方向严格单向：`core ← llm / harness / runtime ← gateway ← cli`；`harness` 依赖 `core`、`llm`；
`runtime` 依赖 `core`、`harness`。

## 5. 里程碑与提交计划

每个条目 = 一个功能点 = 一次 Git 提交（源码 + 对应 `docs/features/*.md`）。

| # | 提交主题 | 主要交付 |
| --- | --- | --- |
| 0 | `chore: bootstrap repository and planning docs` | 规划/架构/功能矩阵/配置/API 文档、mise、workspace、LICENSE |
| 1 | `feat(core): domain types and configuration` | 消息/内容/工具/错误/事件类型，YAML 配置与环境变量展开 |
| 2 | `feat(llm): provider abstraction and OpenAI-compatible client` | Provider trait、OpenAI 兼容请求/响应/流式解析、Mock、重试策略 |
| 3 | `feat(sandbox): workspace confinement and filesystem tools` | Workspace 路径沙箱、read/write/edit/list/glob/grep |
| 4 | `feat(tools): shell and tool registry` | 受控 shell 工具、工具注册表、JSON Schema 参数、工具执行超时 |
| 5 | `feat(agent): loop, middleware pipeline and prompt` | 系统提示构建、agent 循环、中间件链、循环检测、错误处理、token 预算/用量 |
| 6 | `feat(harness): skills and memory` | SKILL.md 解析/发现/激活、记忆存储与检索、注入 |
| 7 | `feat(harness): context compaction, title and approvals` | 摘要压缩、自动标题、HITL 审批、目标/待办工具 |
| 8 | `feat(harness): subagents and MCP stdio client` | task 子智能体工具、并发控制、MCP JSON-RPC stdio 客户端 |
| 9 | `feat(runtime): sqlite persistence, runs, checkpoints and events` | Thread/Run/Event/Checkpoint 仓储、RunManager、取消、事件流 |
| 10 | `feat(gateway): server foundation, health and models API` | axum 服务、配置注入、中间件（trace/CORS/鉴权）、健康检查、模型列表 |
| 11 | `feat(gateway): threads and runs REST + SSE API` | 线程 CRUD/搜索、运行创建/wait/stream/cancel、LangGraph 别名、事件/历史 |
| 12 | `feat(gateway): resources API` | 上传/产物、技能、记忆、项目与回收站、定时任务基础 |
| 13 | `feat(cli): init, doctor, serve, chat and thread commands` | CLI 全命令与交互式对话 |
| 14 | `test: end-to-end coverage and release docs` | 集成测试、示例配置、最终文档与一致性检查 |

## 6. 验收标准

- `mise exec -- cargo test --workspace` 全部通过。
- `mise exec -- cargo clippy --workspace --all-targets -- -D warnings` 无告警（尽力保持）。
- 使用 Mock 模型可以无网络完成一次完整 chat（工具调用 + 最终回答）。
- Gateway 提供：`/health`、`/api/models`、线程 CRUD、run 创建/stream/wait/cancel、
  事件与历史查询、上传/产物、skills/memory/projects/scheduled-tasks 基础 API。
- 每个功能提交均包含：实现源码、对应单元测试、`docs/features/*.md` 说明，并更新
  `FEATURE_MAP.md` 状态。

## 7. 验证方法

- 单元测试覆盖每个 crate 的核心逻辑。
- 网关测试使用 `tower::ServiceExt::oneshot`，不占用真实端口。
- 端到端测试使用 Mock provider + 临时 SQLite，覆盖 thread → run → SSE → checkpoint 全链路。
- 安全测试覆盖路径穿越、符号链接逃逸、命令审批。

## 8. 风险与对策

| 风险 | 对策 |
| --- | --- |
| deer-flow 体量巨大，无法逐文件对齐 | 以能力域为单位对齐核心链路，FEATURE_MAP 明确差异 |
| 外部 LLM 不可用导致测试不稳定 | 默认 MockProvider；真实 provider 仅集成测试显式开启 |
| Rust 依赖编译耗时 | 精简依赖；避免重型 schema/ORM 库 |
| 工具执行安全 | 沙箱路径 canonicalize 校验；shell 默认禁用/需审批；输出截断 |

## 9. 执行结果（最终状态）

全部 15 个提交（规划 + 14 个功能/发布提交）已完成，每个功能提交均包含源码、
测试与对应 `docs/features/01..14-*.md` 文档：

- `cargo test --workspace`：全部通过（约 100+ 用例）
- `cargo clippy --workspace --all-targets -- -D warnings`：零告警
- CLI 与网关均可离线使用 Mock 模型端到端运行
- 与 deer-flow 的差异与未实现项见 `docs/FEATURE_MAP.md` 与各功能文档“与 deer-flow 的差异”章节

## 10. 修复记录

- 修复模型配置名称语义：`models[].name` 仅作为本系统内模型配置/展示名，
  传给上游 API 的请求体 `model` 字段使用 `models[].model`（见
  `docs/features/15-fix-model-name.md`）。

## 11. 桌面端扩展（后续里程碑）

在 SDK/平台应用之上新增基于 **gpui-kit** 的原生桌面应用 `mortenx-desktop`，
参考 deer-flow Web 应用实现聊天、流式运行、Activity/Files 面板及
Skills/Memory/Projects/Settings 管理视图。规划见 `docs/DESKTOP.md`，
实现与验证见 `docs/features/16..20-*.md`。
