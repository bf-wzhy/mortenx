# 功能 17：Worker 桥接层与 UI 数据模型

## 目标

在 GPUI 主线程与 mortenx runtime 之间建立线程安全、事件驱动的桥接层，
将 harness/runtime 的线程、运行、流式事件、技能、记忆、项目与产物能力暴露给桌面 UI。

## 交付内容

### UI 数据模型（`types.rs`）

- `UiMessage` / `UiToolCall`：由 `mortenx_core::Message` 投影，过滤 `system` 与 `hidden`
- `ThreadSummary`、`ArtifactInfo`、`SkillInfo`、`MemoryItem`、`ProjectItem`、
  `UsageInfo`、`TodoView`、`ActivityEntry`、`ModelInfo`
- `models_from_config`：保留本地 `name`、显示名、上游 `model` 与能力标记
- `resolve_desktop_config(root, config_path)`：支持 `--root`、`--config`、`MORTENX_CONFIG`；
  配置文件缺失或解析失败时回退到内置 mock 配置（保证离线首次启动可用）
- `validate_thread_id`、`default_desktop_config` 等辅助函数

### 桥接层（`bridge.rs`）

- **`Bridge`**：`spawn(config, root)` 启动名为 `mortenx-desktop-worker` 的后台 OS 线程，
  在独立 Tokio runtime（2 worker）中运行 worker
- **双向通道**：`futures::channel::mpsc::unbounded`
  - `WorkerCommand`：RefreshThreads/CreateThread/SelectThread/DeleteThread/SendMessage/
    CancelRun/RefreshSkills/CreateSkill/DeleteSkill/RefreshMemory/SearchMemory/AddMemory/
    DeleteMemory/RefreshProjects/CreateProject/ArchiveProject/TrashProject/
    RefreshArtifacts/ReadArtifact
  - `WorkerEvent`：Ready/Threads/ThreadCreated/ThreadSelected/ThreadDeleted/Transcript/
    RunStarted/Activity/Usage/Title/Todo/RunError/RunFinished/Skills/Memory/Projects/
    Artifacts/ArtifactContent/Error
- **启动流程**：打开 `RunManager`（SQLite + workspace），构造 `SkillStore`/`MemoryStore`，
  发出 `Ready`（模型列表、默认模型、root、db 路径）并加载线程/技能/记忆/项目
- **发送消息与流式执行**：
  1. 自动创建线程（若未选择）并发出 `ThreadCreated`
  2. 发出 `ThreadSelected`（最新检查点消息 + 产物）与乐观 `Transcript`（追加用户消息）
  3. 调用 `RunManager::create_run`，发出 `RunStarted`，在 `tokio::spawn` 任务中消费
     `RunManager::stream_run`
  4. 流帧映射：
     - `values` → 解析完整消息快照并发出 `Transcript`
     - `updates(node=tools)` → Activity 记录
     - `custom(title)` → `Title`；`custom(token_usage)` → `Usage`；`custom(todo)` → `Todo`
     - `custom(context_compacted/tool_result/tool_error/approval_request/mcp_tools)` →
       Activity 时间线（错误置 `is_error`）
     - `error` → `RunError`；`end` → `RunFinished`（状态、错误、stop_reason、标题、用量）
     - 结束后刷新线程列表与产物
- **产物读取**：通过 `Workspace::resolve_existing` 校验路径，限制预览 256KB，
  二进制显示占位提示，路径穿越返回错误
- **辅助函数**：`status_label`、`run_status_str`

## 测试（10 项，全部通过）

- 类型转换：过滤 system/hidden、工具调用投影、本地名/上游 model 保留、默认配置回退、
  usage JSON 解析、线程 ID 校验
- 桥接集成（真实 worker 线程 + 真实 SQLite + mock 模型）：
  - 初始化 `Ready` 与空列表事件
  - 创建/选择/删除线程
  - 发送消息流式过程：Transcript 乐观用户消息 → 最终含 mock 回复、Title、Usage、
    RunFinished(success)、重新选择线程可加载持久化检查点
  - 技能创建/列表/删除、记忆添加/搜索/删除、项目创建/归档/恢复/回收站、
    产物列表/读取/路径穿越拒绝

## 与 deer-flow Web 的差异

- 桌面端直接嵌入 `RunManager`（不经过 Gateway HTTP/SSE），复用同一 runtime 与事件语义。
- 暂无上传命令（可在后续提交扩展），产物读取直接访问线程工作区。
