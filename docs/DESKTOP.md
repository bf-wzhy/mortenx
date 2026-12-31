# 桌面端 Agent 应用规划（mortenx-desktop）

## 1. 目标

基于 **gpui-kit**（GPUI + GPUI Base + GPUI Component + 图标资源）与 **mortenx harness/runtime**
实现原生桌面 Agent 应用 `mortenx-desktop`，提供现代、流畅、离线可用的桌面体验。

## 2. 功能范围

### 核心会话

- 左侧边栏：品牌区、新建对话、线程搜索、线程列表（标题/时间/当前选中）、删除线程
- 对话区：消息列表（用户/助手/工具卡片）、Markdown 渲染、流式更新、自动滚动
- 输入区：多行输入框（自动增高）、Enter 发送 / Shift+Enter 换行、发送按钮、
  运行中取消按钮
- 顶部栏：线程标题、模型选择器、主题切换（深色/浅色）、右侧面板开关
- 右侧面板：
  - **Activity**：运行状态、模型、token 用量、工具调用/事件时间线、Todo 列表
  - **Files**：线程工作区产物列表、点击预览内容

### 管理视图

- **Skills**：列出/查看/创建/删除技能（SKILL.md frontmatter 语义）
- **Memory**：列出/搜索/添加/删除长期记忆
- **Projects**：项目列表/创建/归档/恢复/移入回收站
- **Settings**：配置概览（模型列表与上游 `model` 字段、provider、默认模型、
  沙箱/工具/存储/记忆/技能配置）、主题模式
- **主题**：默认亮色（银白/浅银灰）；暗色为提亮的银灰色（背景 `#343A44`），非纯黑
- **国际化**：支持简体中文 / English，侧边栏底部或 Settings 顶部按钮实时切换，
  偏好保存在 `<root>/.mortenx/preferences.json`，默认中文

### 桌面体验

- 默认亮色现代主题（银白/浅银灰调色板），支持切换至更亮的银灰色暗色主题
- 后台线程 + Tokio 运行时承载 harness/runtime，GPUI 主线程只做渲染，保证 120FPS 流畅
- 事件通过异步 channel 推送，UI 不轮询、不阻塞；流式帧增量更新
- 运行可取消；错误以顶部/行内提示展示

### 非目标（本阶段）

- 登录/多用户/权限管理
- 文件上传（工作区产物可预览；上传可后续通过 bridge 命令扩展）
- 定时任务 UI（后端 API 已具备）
- 与 Web 完全一致的布局/组件（桌面原生交互优先）

## 3. 架构

```
┌──────────────────────────── GPUI 主线程 ────────────────────────────┐
│  MortenxApp (Render)                                                │
│  ┌──────────┐  ┌─────────────────────────┐  ┌──────────────────┐   │
│  │ Sidebar  │  │ ChatView + Composer     │  │ RightPanel       │   │
│  │ threads  │  │ messages / streaming    │  │ Activity / Files │   │
│  │ nav tabs │  │ InputState / Textarea   │  │ preview          │   │
│  └──────────┘  └─────────────────────────┘  └──────────────────┘   │
└───────────────▲──────────────────────────────────┬─────────────────┘
                │ futures::mpsc::UnboundedReceiver  │ UnboundedSender
                │ WorkerEvent                      │ WorkerCommand
┌───────────────┴──────────────────────────────────▼─────────────────┐
│                    mortenx-worker OS 线程 + Tokio Runtime           │
│  - Arc<RunManager> (SQLite store + run execution + SSE stream)      │
│  - SkillStore / MemoryStore                                         │
│  - command loop: SendMessage -> create_run -> stream_run()          │
│  - stream frames -> WorkerEvent (Transcript / Activity / Usage /    │
│    Title / RunFinished / Artifacts)                                 │
└─────────────────────────────────────────────────────────────────────┘
```

### 线程安全与流畅性

- UI 线程从不执行 SQLite/模型/网络/文件 IO；所有命令发送到 worker。
- worker 使用 `futures::channel::mpsc::unbounded` 与 UI 双向通信，UI 通过
  `cx.spawn(async move |this, cx| while let Some(ev) = events.next().await { ... })`
  事件驱动更新并 `cx.notify()`，空闲时无定时器/无唤醒。
- 流式运行在独立 `tokio::spawn` 任务中消费 `RunManager::stream_run`，与命令循环并发，
  支持运行中取消、切换线程后后台完成并刷新线程列表。
- 消息列表仅在事件到达时更新；`values` 帧提供权威快照，Markdown 渲染使用
  gpui-component `TextView::markdown`。

## 4. 数据与事件映射

- `WorkerCommand`：RefreshThreads / CreateThread / SelectThread / DeleteThread /
  RenameThread / ForkThread / ExportThread / SearchThreads / RefreshStats /
  RefreshTasks / CreateTask / DeleteTask / ToggleTask / TriggerTask /
  SendMessage / CancelRun / RefreshSkills / CreateSkill / DeleteSkill /
  RefreshMemory / SearchMemory / AddMemory / DeleteMemory / RefreshProjects /
  CreateProject / ArchiveProject / RestoreProject / TrashProject /
  RefreshArtifacts / ReadArtifact
- `WorkerEvent`：Ready / Threads / ThreadSelected / ThreadCreated / ThreadDeleted /
  ThreadRenamed / ThreadForked / ThreadExported / SearchResults / Stats / Tasks /
  TaskTriggered / Transcript / RunStarted / Activity / Usage / Title / Todo /
  RunFinished / Skills / Memory / Projects / Artifacts / ArtifactContent / Error
- 运行流帧处理：
  - `values` → 解析 `messages` 为 `UiMessage` 快照（过滤 system/hidden）
  - `updates` + `custom(tool_result/tool_error/approval_request/...)` → Activity 时间线
  - `custom(title)` → 更新线程标题与顶部栏
  - `custom(token_usage)` → 更新 token 用量
  - `custom(todo)` → 更新 Todo 卡片
  - `error` / `end` → 错误与终态；随后刷新线程列表和产物
- 模型配置：UI 只选择本地 `models[].name`；发送 `model_name` 到 runtime，
  上游请求使用 `models[].model`（已由修复提交保证）。

## 5. 界面视觉规范

- 间距 4/8/12/16/24px；圆角使用主题 `radius` / `radius_lg`
- **卡片式布局**：根背景较暗（亮色 `#E6EAF0` / 暗色 `#2B3038`），侧边栏、主区域、
  右侧面板为 16px 圆角卡片，带细边框与轻阴影，区域间 12px 间距；内层卡片使用更亮表面与 `shadow_xs`
- 圆角规范：控件 10px（`theme.radius`），卡片 16px（`theme.radius_lg`）
- 颜色全部来自主题 token（`cx.theme()`）以支持深浅主题：
  `background/sidebar/card/border/muted/muted_foreground/primary/primary_foreground/success/warning/danger`
- 用户消息右对齐、primary 背景圆角气泡；助手消息左对齐、卡片/透明背景 +
  Markdown；工具消息使用等宽字体紧凑卡片，错误红色边框
- 侧边栏线程项 hover/选中高亮；导航 tab 选中使用 sidebar_accent
- 右侧面板分区卡片、等宽字体显示路径/代码预览
- 顶部细状态条显示模型、运行状态（dot + 文案）、token 用量

## 6. 提交计划

| # | 提交 | 内容 |
| --- | --- | --- |
| 16 | `docs(desktop): plan desktop app and scaffold gpui-kit crate` | 规划文档、crate 骨架、gpui-kit 依赖编译验证 |
| 17 | `feat(desktop): worker bridge and UI data model` | `types.rs` / `bridge.rs`、事件映射、mock 集成测试 |
| 18 | `feat(desktop): modern chat UI with streaming` | 应用外壳、侧边栏、聊天区、输入框、流式渲染、右面板 |
| 19 | `feat(desktop): skills, memory, projects and settings views` | 管理视图与交互、主题切换、产物预览 |
| 20 | `test(desktop): UI integration tests and documentation` | headless UI 测试（如可行）、逻辑测试、文档与最终验证 |

## 7. 验收标准

- `mise exec -- cargo test --workspace` 全部通过（含 desktop bridge 测试）
- `mise exec -- cargo clippy --workspace --all-targets -- -D warnings` 零告警
- `mise exec -- cargo check -p mortenx-desktop` 通过
- 使用 mock 模型可完成：新建线程 → 发送消息 → 流式更新 → 标题/用量/产物显示 →
  取消运行；技能/记忆/项目可增删改查
- 文档：`docs/DESKTOP.md`、`docs/roadmap/16..20-*.md`、README 更新

## 8. 实现状态与使用方式（已完成）

桌面端已完成实现并通过验证：

- 启动：`mise exec -- cargo run -p mortenx-desktop`（可选 `--root` / `--config`）
- 无 `config.yaml` 时自动回退到内置 mock 配置，可离线体验完整聊天/工具/流式链路
- 已完成视图：Chats（线程搜索/新建/删除/切换、重命名、分叉、导出 Markdown/JSON、
  流式聊天、Markdown、工具卡片、取消运行）、Search（跨线程标题与消息内容全局搜索）、
  Tasks（定时任务创建/启用暂停/手动触发/删除，后台调度）、Stats（线程/运行/Token/模型统计）、
  Skills（创建/查看/删除）、Memory（添加/搜索/删除）、Projects（创建/归档/恢复/回收站）、
  Settings（模型表、运行时配置、主题切换）
- 右侧面板：Activity（状态/用量/Todo/时间线）、Files（产物列表/预览）
- 测试：`crates/mortenx-desktop` 11 项（10 项类型与真实 worker 桥接集成 + 1 项
  gpui-kit headless UI 集成测试），全 workspace 测试与 clippy 零告警
- 详细实现见 `docs/roadmap/16-desktop-scaffold.md` ~ `27-i18n.md`

## 9. 用户、审批、ACP 与子智能体（新增）

- **Account 视图**：Management 分组下支持注册/登录/退出；登录 token 缓存在 `.mortenx/session.json`，
  下次启动自动恢复登录态（无效自动清理）。
- **工具权限与审批**：运行中支持暂停/恢复；待审批工具调用显示在输入框上方，可逐条授权/拒绝或一键授权全部。
- **ACP 代理 Agent**：Agents 视图支持“发现本地 ACP CLI”，将可用 CLI 一键添加为代理型 Agent；
  选择代理 Agent 发起对话即通过 ACP stdio 协议调用本地 CLI。
- **Subagents 选项卡**：右侧面板新增 Subagents 标签，展示本会话子智能体任务、运行/完成/失败状态、
  结果与回收状态；子智能体继承父上下文隔离副本、共享工作区、完成后自动回收。

## 10. 全局技能库与知识库

- Skills 视图支持标准 SKILL.md 完整在线 CRUD（含 license、compatibility、allowed-tools、metadata）。
- Management → Knowledge Base 为全新知识库视图：新建知识库、知识库列表、文件树、添加/导入/预览/删除文件。
- Agent 配置表单可从全局技能库多选技能，并从全局知识库多选一个或多个知识库。

