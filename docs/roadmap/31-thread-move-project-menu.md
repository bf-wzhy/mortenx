# 功能 31：会话选项卡移入项目菜单（移动语义）

## 目标

在桌面端会话列表中，每个会话选项卡后增加一个小按钮；点击展开项目列表，
可将该会话移入选中的项目（移动语义：会话只能属于一个项目，移入新项目后自动从原项目移除），
也可选择“未加入项目”将其移出。

## 实现

### 桌面端（`mortenx-desktop/src/app.rs`、`i18n.rs`）

- 会话行新增文件夹图标小按钮（`move-<thread_id>`，位于删除按钮前），
  点击切换 `thread_project_menu` 展开/收起该项目列表。
- 展开面板：
  - 标题“移入项目 / Move to project”；
  - “未加入项目 / No project”选项，用于将会话移出当前项目；
  - 列出所有未删除项目，当前所属项目带“当前 / current”标记；
  - 点击项目即发送 `WorkerCommand::AssignThreadToProject { thread_id, project_id }`，
    面板自动收起；会话选中状态与运行状态不受影响。
- 会话行副标题显示当前所属项目名称（运行中时与耗时拼接）。
- 新增中英文 i18n 文案：`move_to_project`、`no_project`、`project_current_badge`。

### 移动语义

- 数据模型 `threads.project_id` 为单值，`PATCH /api/threads/{id}` 与
  `POST /api/projects/{id}/threads {thread_id}` 均覆盖写入 `project_id`：
  移入新项目后原项目 `GET /api/projects/{old}/threads` 不再包含该会话。
- 会话工作区随之切换为新项目的共享工作区 `shared/`，不再看到原项目公共文件。
- 桥接层 `AssignThreadToProject` 复用 `SqliteStore::update_thread`，随后重新加载线程列表。

## 测试

- 网关 `project_threads_and_shared_uploads_flow` 新增移动断言：
  - 将项目 1 中的会话移入项目 2 后，项目 1 列表为空、项目 2 包含该会话，`project_id` 为新项目；
  - 移动后原项目公共文件不可见，上传到新项目公共区域的 `shared/moved.txt` 可被该会话读取。
- 桌面 Headless UI 测试：
  - 渲染会话行后存在 `move-thread_ui_test` 按钮；
  - 点击后展开面板，存在“未加入项目”与项目选项；
  - 点击项目选项后向 worker 发出 `AssignThreadToProject { thread_id, project_id: Some(...) }`。
- 全工作区 `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。
