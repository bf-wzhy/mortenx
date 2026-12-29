# 功能 29：会话加入项目与跨会话公共数据区域

## 目标

支持把会话（thread）加入项目；项目内所有会话共享一个跨会话的公共数据区域，
用户可以向该公共数据区域上传文件，项目会话的智能体与产物接口都能看到这些文件。

## 实现

### 1. 运行时存储与路径（`mortenx-runtime`）

- `RuntimePaths` 新增：
  - `project_dir(id)` = `.mortenx/projects/<id>`
  - `project_workspace(id)` = `.mortenx/projects/<id>/workspace`（项目共享工作区）
  - `project_shared(id)` = `<project_workspace>/shared`（公共数据区域）
  - `ensure_project_dirs` / `delete_project_dir`
- `SqliteStore` 新增表 `project_uploads` 与记录 `ProjectUpload`：
  - `add_project_upload` / `list_project_uploads` / `get_project_upload` /
    `delete_project_upload`
  - `list_project_threads(project_id, limit)`
  - `purge_project` 同步清理 `project_uploads` 并解绑线程
- `RunManager::thread_workspace_dir(thread_id)`：归属项目的线程使用项目共享工作区，
  否则使用原线程工作区。`execute_run` 使用该目录作为智能体沙箱根目录，因此
  `shared/` 对项目内所有会话互通；系统提示注入项目名称/描述/指令与公共文件清单。
- 清理回收站项目时同步删除 `.mortenx/projects/<id>` 目录。

### 2. 网关 API（`mortenx-gateway`）

- 会话归属：
  - `GET /api/projects/{id}/threads`：列出项目会话
  - `POST /api/projects/{id}/threads`：加入已有会话 `{thread_id}` 或直接新建
    `{title?, metadata?}`
  - `DELETE /api/projects/{id}/threads/{thread_id}`：移出项目
  - 原有 `POST /api/threads`、`PATCH /api/threads/{id}` 继续支持 `project_id`
- 公共数据区域上传：
  - `POST /api/projects/{id}/uploads`：复用线程上传解析（multipart `files` 或 JSON
    `{name, content}` / `{files:[...]}`），写入 `project_shared` 目录并登记
    `project_uploads`；文件名净化、重名自动 `-1` 后缀
  - `GET /api/projects/{id}/uploads`：列出公共文件
  - `DELETE /api/projects/{id}/uploads/{upload_id}`：删除记录并安全删除共享目录内文件
- 产物接口 `artifacts.rs` 通过 `thread_workspace_dir` 解析项目共享工作区，
  项目会话可 `GET /api/threads/{id}/artifacts/shared/<name>` 读取公共文件。

### 3. 桌面端（`mortenx-desktop`）

- `ThreadSummary` 增加 `project_id`。
- 桥接新增命令/事件：
  - `AssignThreadToProject { thread_id, project_id }`
  - `RefreshProjectUploads` / `UploadProjectFile` / `DeleteProjectUpload`
    → `WorkerEvent::ProjectUploads`
  - 产物列表与读取统一使用 `thread_workspace_dir`
- Projects 视图：项目卡片可展开管理面板，列出全部会话并一键加入/移出项目；
  展示公共文件列表（`shared/<name>`、大小、删除按钮）与公共文件上传表单
  （文件名 + 文本内容）。中英文 i18n 文案同步补充。

## 测试

- 网关集成测试 `project_threads_and_shared_uploads_flow`：项目会话加入/新建/列表/移出、
  JSON 与 multipart 公共上传、重名后缀、项目内两个会话均可通过产物接口读取
  `shared/plan.md`、删除上传移除记录与磁盘文件。
- 运行时测试 `project_threads_share_workspace_data_and_prompt_context`：项目内两个会话
  工作区相同、系统提示包含项目信息与公共文件清单、工具可读取公共数据区域文件。
- 桌面桥接测试：会话加入项目后 `Threads` 事件携带 `project_id`；上传公共文件后
  `ProjectUploads` 事件包含 `shared/shared.txt` 且落盘内容正确；产物读取走项目工作区。
- `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。
