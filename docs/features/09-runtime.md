# 功能 9：运行时持久化、运行管理、检查点与事件流（mortenx-runtime）

## 目标

对齐 deer-flow `app/gateway` 内嵌运行时与 `deerflow/runtime` 的核心：
线程/运行/检查点/事件持久化（SQLite）、RunManager 生命周期、取消、幂等、多任务策略与 SSE 回放。

## 交付内容

### SQLite 存储（`store.rs`）

表结构：`threads`、`runs`、`run_events`、`run_event_thread_seq`、`checkpoints`、
`projects`、`project_documents`、`uploads`、`scheduled_tasks`；WAL + 外键；
`SqliteStore::open(path)` / `open_in_memory()`。

- **线程**：`create_thread`、`get_thread`（软删除过滤）、`list_threads(limit, offset, search)`、
  `update_thread`、`set_thread_title_if_empty`、`delete_thread`（级联 runs/events/checkpoints/uploads）
- **运行**：`create_run`（支持 `Idempotency-Key` 唯一索引与输入一致性检查，冲突返回
  `Conflict`）、`get_run`、`get_run_in_thread`、`list_runs`、`active_run_for_thread`、
  `mark_run_running`、`finish_run`
- **事件**：`append_event` 在同一事务内分配**线程级单调递增 `seq`**
  （`run_event_thread_seq` 高水位，删除运行不会复用序号）、`list_events(thread, run?, after_seq, limit)`
- **检查点**：`save_checkpoint`（step 自增）、`latest_checkpoint`、`list_checkpoints(limit, before)`
- **项目/文档/回收站**：项目 CRUD、归档/恢复、软删除到回收站、文档添加（首行摘要）、
  文档列表/回收站/恢复/清除，回收站清空按项目/文档分级
- **上传记录**：`add_upload`、`list_uploads`
- **定时任务**：`create/get/list/update/delete_scheduled_task`

### 路径布局（`paths.rs`）

- `RuntimePaths`：home=`<project>/.mortenx`
  - 线程工作区：`<sandbox.root>/<thread_id>`（`Workspace` 沙箱根）
  - 线程上传：`.mortenx/threads/<id>/uploads`
  - 线程产物输出：`.mortenx/threads/<id>/outputs`
  - ID 校验仅允许字母数字、`_`、`-`（防路径穿越），删除线程时清理目录

### RunManager（`manager.rs`）

- 配置注入 `AppConfig`，默认 provider 工厂 `create_provider`，测试可注入 `ProviderFactory`
- `create_run(thread_id, RunCreateRequest, idempotency_key)`：
  - 校验 `stream_mode`（values/messages-tuple/custom/updates/debug/tasks/checkpoints，
    拒绝 messages/events/tools）、`on_disconnect`（cancel/continue）、
    `multitask_strategy`（reject/rollback/interrupt）
  - 解析 `input`（字符串或 `{messages:[...]}`）为 `Message` 列表
  - 解析模型：`config.configurable.model_name` → `config.context.model_name` →
    请求 `context.model_name` → `default_model`
  - 幂等键复用已有 run，输入不一致返回 409
  - 线程已有活跃 run：`reject` 返回 409；`interrupt/rollback` 取消旧 run 后继续
  - 插入 active 取消令牌并后台 `tokio::spawn` 执行
- `execute_run`：
  1. `mark_run_running` + `run.start` 事件
  2. 创建线程工作区、模型 provider，组装 `Agent`（注入 `RunEventSink`）
  3. 自动连接 `mcp.servers`（失败跳过）并记录 `custom.mcp` 事件
  4. 读取最新检查点消息历史，追加本次输入，`agent.enrich_context` 注入技能/记忆
  5. 运行 Agent；保存检查点（messages/title/usage/stop_reason/turns/metadata），
     新线程自动写入标题
  6. `finish_run` 写入终态/output，再追加 `run.end` 事件；执行失败路径追加
     `run.error` + `run.end` 并置 `status=error`
- `cancel_run`：活跃运行触发取消令牌（Agent 循环与工具选择取消），非活跃未终态直接标记 cancelled
- `wait_run(run_id, timeout)`：轮询至终态
- `stream_run(thread, run, after_seq)`：
  - 先订阅广播频道再回放数据库事件（避免竞态），按 `seq` 去重
  - 将持久事件映射为 SSE 帧：`metadata`（run.start）、`messages-tuple`、
    `values`、`updates`、`custom`、`error`、`end`（run.end）
  - 处理 broadcast lag（按 `seq` 从数据库补发）、终态补齐 `end` 帧
  - 返回 `Stream<Item=Result<StreamFrame>>`，天然支持多观察者/断线重连

### 事件映射

`agent_event_to_run_event` / `run_event_to_frame`：Agent 事件 →
`message.assistant`（category=message）、`state.values`（outputs）、`graph.update`（trace）、
`tool.result`（trace）、`custom.<name>`（middleware）；`run.start` / `run.end` / `run.error`。

## 测试（14 项）

- Store：线程 CRUD/搜索/删除、运行幂等冲突/状态、事件线程级 seq 单调与过滤、
  检查点顺序/最新/分页、项目归档/回收站/文档、定时任务 CRUD
- Manager：输入解析（字符串/对象/非法）、完整 run 端到端（事件/检查点/标题/SSE 回放
  与 after_seq）、工具调用落盘线程工作区、取消、幂等键复用与冲突、多任务
  reject/interrupt、非法选项 422、provider 失败 → error 事件序列

## 与 deer-flow 的差异

- 未实现 PostgreSQL/Redis 后端与多进程 run 所有权/租约；SQLite 单文件 + 进程内 active 令牌。
- 未实现运行恢复（重启后 pending/running 续跑）、checkpoint 分支/回放、跨进程流桥。
- 事件契约保留核心信封与常用事件类型，未完全覆盖全部 50+ 目录事件名。
- 调度器仅提供 CRUD 存储，未内置 cron 解析与后台调度执行（CLI/网关后续可扩展）。
