# Gateway API 参考

默认地址：`http://127.0.0.1:8001`。所有接口返回 JSON（SSE 端点除外），错误响应为
`{"detail": "错误说明"}`。

鉴权：当配置了 `server.api_key`、环境变量 `MORTENX_API_KEY` 或 `auth.api_keys` 时，
除 `/health`、`/api/health` 外所有请求需携带 `Authorization: Bearer <key>`。
响应头包含 `X-Trace-Id`（可复用请求头中的值）。CORS 按 `server.cors_origins` 配置。

## 通用

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/` | 服务名称、版本、模型数 |
| GET | `/health`、`/api/health` | `{"status":"ok","version":"0.1.0","models":n,"storage":"sqlite"}` |
| GET | `/api/stats` | 工作区统计：线程/运行状态/token 用量/模型/事件/项目/定时任务汇总 |
| GET | `/api/models` | `{"models":[{name,display_name,provider,model,base_url,max_tokens,supports_tools,supports_vision,thinking,default}],"default_model":"..."}` |
| GET | `/api/models/{name}` | 模型详情（含 API Key 是否配置，不泄露密钥） |
| GET | `/api/info` | 默认模型、agent、工具/沙箱/存储摘要 |
| GET | `/api/features` | 功能列表 |

## 线程 Threads

| 方法 | 路径 | 请求体 / 查询 | 响应 |
| --- | --- | --- | --- |
| GET | `/api/search?q=&limit=` | 全局搜索线程标题与最新 checkpoint 消息，返回 `{query, results, total}`，每项含 `thread_id/title/updated_at/matched_in/snippet/matches` |
| POST | `/api/threads` | `{title?, metadata?, project_id?}` | `{id, thread_id, title, metadata, project_id, created_at, updated_at}` |
| POST | `/api/threads/search` | `{limit?, offset?, search?}` | `{threads:[...], total}` |
| GET | `/api/threads/{id}` | — | 线程对象 |
| PATCH | `/api/threads/{id}` | `{title?, metadata?, project_id?}`（`project_id:null` 清除） | 线程对象 |
| DELETE | `/api/threads/{id}` | — | `{deleted:true, thread_id}`，同时清理线程目录 |
| GET | `/api/threads/{id}/state` | — | `{values:{messages,title?,...}, next:[], config:{configurable:{thread_id}}}` |
| POST | `/api/threads/{id}/history` | `{limit?, before?}` | `{checkpoints:[{thread_id,checkpoint_id,step,created_at,values}], history:[...]}` |
| POST | `/api/threads/{id}/fork` | 从最新 checkpoint 分叉新线程 `{title?, max_messages?}`，返回 `{thread, thread_id, source_thread_id, message_count}` |
| GET | `/api/threads/{id}/messages?limit=&offset=` | 分页列出最新 checkpoint 中的可见消息 `{thread_id, messages, total, limit, offset}` |
| GET | `/api/threads/{id}/export?format=json\|markdown` | 导出会话：`json` 返回线程/消息/运行记录，`markdown` 返回 Markdown 转录文本（`text/markdown` 附件） |
| GET | `/api/threads/{id}/goal` | — | `{thread_id, goal}` |
| GET | `/api/threads/{id}/activity` | — | `{thread_id, run_count, status, last_run}` |

## 运行 Runs

创建运行请求体：

```json
{
  "assistant_id": "lead_agent",
  "input": {"messages": [{"role": "user", "content": "hello"}]},
  "config": {
    "recursion_limit": 100,
    "configurable": {"model_name": "mock", "is_plan_mode": false, "thinking_enabled": false}
  },
  "context": {"locale": "zh-CN"},
  "stream_mode": ["values", "messages-tuple", "custom", "updates"],
  "on_disconnect": "cancel",
  "multitask_strategy": "reject",
  "metadata": {}
}
```

- `input` 可为字符串（自动包装为一条 user 消息）或 `{messages:[...]}`；消息需含 `role`，
  `content` 支持字符串或 content parts。
- 支持的 `stream_mode`：`values`、`messages-tuple`、`custom`、`updates`、`debug`、
  `tasks`、`checkpoints`；其他值返回 422。
- `on_disconnect`：`cancel`（默认，创建流断开时取消运行）或 `continue`。
- `multitask_strategy`：`reject`（默认，线程有活跃运行时 409）、`interrupt`、`rollback`。
- `Idempotency-Key` 请求头（≤255 字符）：同线程同键同输入复用已有运行；输入不同 409。
- 模型解析顺序：`config.configurable.model_name` → `config.context.model_name` →
  请求 `context.model_name` → `default_model`。这些值匹配的是配置中的本地
  `models[].name`（或 `display_name`）；真正发送给上游 API 的 `model` 字段始终取
  所选配置的 `models[].model`。运行记录的 `model_name` 保留本地配置名，`/api/models`
  同时返回本地 `name` 与上游 `model`。
- 运行状态：`pending | running | success | error | cancelled | interrupted`。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/api/threads/{id}/runs` | 创建运行（异步），返回运行记录 |
| POST | `/api/threads/{id}/runs/wait` | 创建并等待终态，响应含 `Content-Location` |
| POST | `/api/threads/{id}/runs/stream` | 创建并 SSE 流式返回，响应含 `Content-Location` |
| POST | `/api/runs/wait`、`/api/runs/stream` | 无状态端点，自动创建线程 |
| GET | `/api/threads/{id}/runs?limit=` | 运行列表 `{runs:[...]}` |
| GET | `/api/threads/{id}/runs/{run_id}` | 运行详情（含 output/messages/title/usage） |
| POST | `/api/threads/{id}/runs/{run_id}/cancel` | 取消运行 |
| GET/POST | `/api/threads/{id}/runs/{run_id}/stream?after_seq=` | 订阅/回放 SSE；POST 可带 `action=interrupt\|rollback` 取消 |
| GET | `/api/threads/{id}/runs/{run_id}/join` | 观察者流（不取消运行） |
| GET | `/api/threads/{id}/runs/{run_id}/events?after_seq=&limit=` | 持久化事件列表 `{events:[RunEvent...]}` |
| GET | `/api/threads/{id}/runs/{run_id}/messages` | 运行消息（过滤 hidden） |
| POST | `/api/runs/{run_id}/cancel` | 全局取消 |
| GET | `/api/runs/{run_id}/messages` | 全局运行消息 |

运行记录字段：`{id, run_id, thread_id, status, error, stop_reason, model_name,
created_at, started_at, finished_at, metadata}`（详情额外含 `output/messages/title/usage`）。

`/wait` 响应：

```json
{
  "thread_id": "thread_...",
  "run_id": "run_...",
  "status": "success",
  "messages": [{"role":"user","content":"..."},{"role":"assistant","content":"..."}],
  "error": null,
  "stop_reason": null,
  "title": "hello",
  "usage": {"input_tokens": 0, "output_tokens": 0, "total_tokens": 0}
}
```

`status=error` 时 `error` 保证为非空字符串（默认 `"Run failed."`）。

### SSE 事件

响应头：`Content-Type: text/event-stream`、`Cache-Control: no-cache, no-transform`、
`Connection: keep-alive`、`X-Accel-Buffering: no`。每帧：

```
event: <channel>
data: <json>

```

| event | data |
| --- | --- |
| `metadata` | `{"run_id":"...","thread_id":"..."}` |
| `values` | `{"messages":[...]}`（每轮模型/工具后的可见消息快照） |
| `messages-tuple` | `[assistant_message, {"langgraph_node":"model","model":"...","turn":1,"delta":true}]`（增量 token 片段；完整消息的 metadata 不含 `delta:true`） |
| `updates` | `{"node":"model"\|"tools","update":{"messages":[...]}}` |
| `custom` | `{"name":"title"\|"token_usage"\|"todo"\|"context_compacted"\|"tool_start"\|"tool_error"\|"approval_request"\|"mcp_tools"\|"tool_result","data":{...}}` |
| `error` | `{"name":"RunError","message":"..."}` |
| `end` | `{"status":"success"\|"error"\|"cancelled","error":...,"stop_reason":...}` |

流实现：先订阅广播再回放已持久化事件（按 `seq` 去重），随后推送实时帧；
消费循环先排空已入队帧再检查终态，避免快速结束时丢帧。`?after_seq=N` 可从指定序号续传。
创建流客户端提前断开且 `on_disconnect=cancel` 时运行会被取消。

模型侧使用 SSE（`stream: true`）逐 token 消费上游响应，并经 `messages-tuple`
增量帧实时推送给客户端；完整消息轮次结束后再发送完整 `messages-tuple` 与 `values` 快照。


### LangGraph 兼容别名

`/api/langgraph` 前缀注册了与原生等价的端点：

- `POST /api/langgraph/threads`、`POST /api/langgraph/threads/search`
- `GET|PATCH|DELETE /api/langgraph/threads/{id}`
- `GET /api/langgraph/threads/{id}/state`、`POST .../history`
- `GET|POST /api/langgraph/threads/{id}/runs`、`POST .../runs/wait`、`POST .../runs/stream`
- `GET /api/langgraph/threads/{id}/runs/{run_id}` 及 `cancel/stream/join/events/messages` 子路由
- `POST /api/langgraph/runs/wait`、`POST /api/langgraph/runs/stream`（自动建线程）

## 资源 API

### 上传与产物

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/api/threads/{id}/uploads` | multipart `files` 或 JSON `{name, content}` / `{files:[{name,content}]}`；文件名净化、重名自动加后缀；返回 `{files:[{id,thread_id,name,size,created_at}], uploads:[...]}` |
| GET | `/api/threads/{id}/uploads` | `{uploads:[UploadRecord...]}` |
| GET | `/api/threads/{id}/artifacts` | 递归列出线程工作区文件：`{artifacts:[{path,size}]}` |
| GET | `/api/threads/{id}/artifacts/{*path}` | 读取产物（沙箱路径校验，按扩展名设置 Content-Type） |
| GET | `/api/threads/{id}/artifacts/{*path}/download` | 同上并带 `Content-Disposition: attachment` |

### 技能

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/skills` | `{skills:[...], dirs:[...]}` |
| POST | `/api/skills` | `{name, description?, body?/content?, allowed_tools?, metadata?}` 或 `{markdown: "---..."}` 原始 SKILL.md；重名 409 |
| GET | `/api/skills/{name}` | 技能对象（含 `body` 与 `content`） |
| PUT/PATCH | `/api/skills/{name}` | 局部更新 |
| DELETE | `/api/skills/{name}` | `{deleted:true, name}` |
| GET | `/api/skills/{name}/export` | 导出 SKILL.md 文本 |

### 记忆

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/memory` | `{memories:[MemoryEntry...]}`；`memory.enabled=false` 时 503 |
| POST | `/api/memory` | `{content, category?}`，相同内容去重 |
| GET | `/api/memory/search?q=&top_k=` | `{memories:[...], query}` |
| DELETE | `/api/memory/{id}` | 删除条目 |
| DELETE | `/api/memory` | 清空记忆 |

### 项目、文档与回收站

项目会话共享项目工作区 `.mortenx/projects/{id}/workspace`，其中 `shared/` 为跨会话
公共数据区域：项目公共上传文件、任一项目会话写入的 `shared/` 文件对所有项目会话可见
（通过 `GET /api/threads/{id}/artifacts` 读取 `shared/<name>`，智能体也可用文件工具
直接读写）。运行项目会话时系统提示会注入项目名称/说明/指令及公共文件清单。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET/POST | `/api/projects` | 列表（`?include_archived=true&include_trashed=true`）/ 创建 `{name, description?, instructions?}` |
| GET/PATCH/DELETE | `/api/projects/{id}` | 详情 / 更新 / 软删除进入回收站 |
| POST | `/api/projects/{id}/archive`、`/restore` | 归档 / 恢复为 active |
| GET/POST | `/api/projects/{id}/threads` | 项目会话列表 / 加入已有会话 `{thread_id}`（移动语义：若已属于其他项目则自动移出原项目）或新建会话 `{title?, metadata?}` |
| DELETE | `/api/projects/{id}/threads/{thread_id}` | 将会话移出项目（`project_id` 置空） |
| GET/POST | `/api/projects/{id}/uploads` | 项目公共数据区域文件列表 / 上传（multipart `files` 或 JSON `{name, content}` / `{files:[...]}`） |
| DELETE | `/api/projects/{id}/uploads/{upload_id}` | 删除公共文件（同时移除磁盘文件与记录） |
| GET/POST | `/api/projects/{id}/documents` | 文档列表 / 添加 `{name, content}`（summary 为首个非空行） |
| GET/DELETE | `/api/projects/{id}/documents/{doc_id}` | 读取 / 移入回收站 |
| GET | `/api/trash` | `{projects:[...], documents:[...]}` |
| POST | `/api/trash/purge` | 清空回收站，返回 `{purged_projects, purged_documents}` |
| POST | `/api/trash/{kind}/{id}/restore`、`/purge` | `kind` 为 `projects` 或 `documents`（兼容单数） |

### 定时任务

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET/POST | `/api/scheduled-tasks` | 列表 `{tasks:[...]}` / 创建 `{name, schedule, prompt?, description?, timezone?, enabled?, thread_id?, model_name?, next_run_at?}` |
| GET/PATCH/DELETE | `/api/scheduled-tasks/{id}` | 详情 / 局部更新 / 删除 |
| POST | `/api/scheduled-tasks/{id}/trigger` | 立即执行一次：`{task_id, thread_id, run_id, status}` |

后台调度：`serve` 启动后在 `scheduler.enabled=true` 时按 `poll_interval_secs` 轮询，支持 `every 30s/5m/2h/1d`、`@hourly`、`@daily` 以及显式 RFC3339 `next_run_at`；到点自动创建 run，并回写 `last_run_at`/`last_status`/`next_run_at`。

## 错误响应

| 状态码 | 含义 |
| --- | --- |
| 400 | 请求体格式/工具参数错误 |
| 401 | 缺少或错误的 Bearer 凭据 |
| 403 | 被策略拒绝（如 shell allowlist、审批） |
| 404 | 资源不存在 |
| 409 | 冲突（线程忙、幂等键输入冲突、重名技能） |
| 422 | 参数校验失败（非法 input/stream_mode/JSON） |
| 500 | 内部错误 |
| 502 | 模型提供者错误 |
| 503 | 服务不可用（如记忆被禁用） |

## 用户 / 审批 / 智能体（新增）

### 用户认证
- `POST /api/auth/register` — `{username, email, password, display_name?}` → `{user, token, expires_at}`
- `POST /api/auth/login` — `{username|email, password}` → `{user, token, expires_at}`
- `GET /api/auth/me` — `Authorization: Bearer <token>` → `{user}`
- `POST /api/auth/logout` — 注销当前会话 token

### 工具审批与暂停
- `POST /api/threads/{id}/runs/{run_id}/pause` / `resume`
- `GET /api/threads/{id}/runs/{run_id}/approvals` → `{approvals: [...]}`
- `POST /api/approvals/{approval_id}/resolve` — `{approved: bool}`
- `POST /api/threads/{id}/runs/{run_id}/approvals/approve-all` — 一键批准全部并开启自动授权

### 智能体 / ACP
- `GET/POST /api/agents`、`GET/PATCH/DELETE /api/agents/{id}`
- `GET /api/agents/discover-acp` — 探测本地 ACP CLI 候选
- `POST /api/agents/{id}/prompt` — `{prompt, cwd?}` 直接通过 ACP 调用本地 CLI

### 知识库
- `GET/POST /api/knowledge-bases` — 列出 / 创建知识库
- `GET/DELETE /api/knowledge-bases/{id}` — 详情（含文件列表）/ 删除
- `GET/POST /api/knowledge-bases/{id}/files` — 文件树 / 添加文件 `{path, content}`
- `GET/DELETE /api/knowledge-bases/{id}/files/{*path}` — 读取预览 / 删除文件

技能 API 新增可选字段 `license`、`compatibility`；SKILL.md frontmatter 要求非空 `name` 与 `description`。

