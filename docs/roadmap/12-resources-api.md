# 功能 12：资源管理 API（上传、产物、技能、记忆、项目/回收站、定时任务）

## 目标

补齐 deer-flow Gateway 的资源类 API，使平台可管理线程文件、技能、记忆、项目文档、
回收站与定时任务基础能力。

## 交付内容

### 上传（`routes/uploads.rs`）

- `POST /api/threads/{id}/uploads`
  - 支持 `multipart/form-data`（取 `file_name` 或字段名）与 JSON
    `{name, content}` / `{files:[{name, content}]}`
  - 文件名净化：去路径分隔符、控制字符、截断 200 字符；拒绝空/`.`/`..`；
    同名自动追加 `-1` 等后缀；不覆盖工作区外文件
  - 写入 `.mortenx/threads/<id>/uploads/`，记录到 `uploads` 表（`size`、`stored_path`）
  - 超过 `server.max_body_bytes` 拒绝
- `GET /api/threads/{id}/uploads`：列出上传记录

### 产物（`routes/artifacts.rs`）

- `GET /api/threads/{id}/artifacts`：递归列出线程工作区文件（过滤目录与隐藏文件），
  返回 `{path, size}`
- `GET /api/threads/{id}/artifacts/{*path}`：读取文件内容（经 `Workspace` 沙箱校验，
  UTF-8 文本/JSON/代码给出对应 Content-Type）
- 路径以 `/download` 结尾时返回附件头 `Content-Disposition: attachment; filename=...`
- 路径穿越与符号链接逃逸被沙箱拒绝（400/404）

### 技能（`routes/skills.rs`）

- `GET /api/skills`：列出已发现技能与搜索目录
- `POST /api/skills`：创建技能；支持字段式 `{name, description, body/content,
  allowed_tools, metadata}`，或直接 `{markdown}` 解析 `SKILL.md`；重名 409
- `GET /api/skills/{name}`：读取技能（返回 body/content 别名）
- `PUT|PATCH /api/skills/{name}`：局部更新
- `DELETE /api/skills/{name}`：删除技能目录
- `GET /api/skills/{name}/export`：导出 `SKILL.md` 文本

### 记忆（`routes/memory.rs`）

- `GET /api/memory`：按更新时间列出记忆
- `POST /api/memory`：添加 `{content, category?}`（自动去重、截断）
- `GET /api/memory/search?q=&top_k=`：关键词检索
- `DELETE /api/memory/{id}`、`DELETE /api/memory`（清空）
- `memory.enabled=false` 时返回 `503 service unavailable`

### 项目、文档与回收站（`routes/projects.rs`）

- `POST/GET /api/projects`：创建/列出（`include_archived`、`include_trashed` 查询参数）
- `GET/PATCH/DELETE /api/projects/{id}`：详情/更新/软删除进入回收站
- `POST /api/projects/{id}/archive`、`/restore`：归档与恢复（`active|archived`）
- 会话归属与公共数据区域（功能 29 新增）：`GET/POST /api/projects/{id}/threads`、
  `DELETE /api/projects/{id}/threads/{thread_id}`、`GET/POST /api/projects/{id}/uploads`、
  `DELETE /api/projects/{id}/uploads/{upload_id}`
- `POST /api/projects/{id}/documents`：添加文档（`summary` 为首个非空行，截断 120 字符）
- `GET /api/projects/{id}/documents`、`GET .../{doc_id}`、`DELETE .../{doc_id}`（移入回收站）
- `GET /api/trash`：回收站中的项目与文档
- `POST /api/trash/purge`：清空回收站并返回清除数量
- `POST /api/trash/{kind}/{id}/restore`、`/purge`：单项恢复/永久清除（`projects|documents` 及单数别名）

### 定时任务（`routes/scheduled.rs`）

- `GET/POST /api/scheduled-tasks`：列表/创建（`name`、`schedule`、`prompt`、
  `timezone`、`enabled`、`thread_id`、`model_name`、`next_run_at`）
- `GET/PATCH/DELETE /api/scheduled-tasks/{id}`：详情/更新/删除
- `POST /api/scheduled-tasks/{id}/trigger`：立即执行一次（复用或新建线程，
  创建运行并返回 `{task_id, thread_id, run_id}`）
- 存储层 CRUD 已在功能 9 完成；后台 cron 轮询未启用

## 测试（网关集成测试 `tests/resources.rs`，6 项）

- 上传：JSON 路径穿越名被净化、JSON 文件数组重名重命名、multipart 解析、
  列表与非法请求 422
- 产物：工具运行写入文件 → 列表/读取/下载头 Content-Disposition、穿越尝试被拒绝
- 技能：空列表、创建规范化、重复 409、读取、PATCH、导出、原始 SKILL.md 创建、删除
- 记忆：列表、添加、去重、搜索、落盘文件、删除、禁用配置返回 503
- 项目：创建/更新/归档隐藏/恢复/文档摘要/回收站/恢复/软删除/清空回收站
- 定时任务：创建/列表/更新/触发运行成功/删除/404

## 与 deer-flow 的差异

- 上传未做病毒扫描/类型白名单/分片与断点续传；产物未实现 `present_files` 交付校验、
  归档打包与分享链接。
- 技能未实现审核/变更历史/安全扫描/容器镜像来源。
- 项目文档为 SQLite 文本存储（未实现内容寻址文件布局、摘要 LLM 后台任务、
  文档归档转换）；回收站未实现按保留天数自动清理。
- 定时任务未实现 cron 解析与后台调度器（仅 CRUD 与手动触发）；未实现运行历史表。
