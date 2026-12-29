# Gateway API 参考

默认地址：`http://127.0.0.1:8001`。所有接口返回 JSON（SSE 端点除外）。

鉴权：当配置了 `server.api_key`（或环境变量 `MORTENX_API_KEY`）时，所有 `/api/*`
请求需携带 `Authorization: Bearer <key>`；`/health` 始终公开。

## 通用

### GET /health

```json
{"status":"ok","version":"0.1.0","models":1}
```

### GET /api/models

```json
{"models":[{"name":"mock","display_name":"Mock Model","provider":"mock","model":"mock-1","supports_tools":true}]}
```

## 线程 Threads

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/api/threads` | 创建线程，body `{metadata?, title?, project_id?}` |
| POST | `/api/threads/search` | 列出/搜索线程，body `{limit?, offset?, search?}` |
| GET | `/api/threads/{id}` | 获取线程 |
| PATCH | `/api/threads/{id}` | 更新标题/元数据 |
| DELETE | `/api/threads/{id}` | 删除线程（级联运行/事件/检查点） |
| GET | `/api/threads/{id}/state` | 最新检查点状态 `{values,next,config}` |
| POST | `/api/threads/{id}/history` | 检查点历史，body `{limit?, before?}` |
| GET | `/api/threads/{id}/runs` | 线程的运行列表 |
| POST | `/api/threads/{id}/runs` | 创建运行（异步） |
| POST | `/api/threads/{id}/runs/stream` | 创建运行并 SSE 流式返回 |
| POST | `/api/threads/{id}/runs/wait` | 创建运行并等待终态 |
| POST | `/api/threads/{id}/runs/{run_id}/cancel` | 取消运行 |
| GET | `/api/threads/{id}/runs/{run_id}` | 查询运行 |
| POST | `/api/threads/{id}/runs/{run_id}/stream` | 订阅/回放运行事件流 |
| GET | `/api/threads/{id}/runs/{run_id}/events` | 运行持久化事件列表 `?after_seq=` |
| GET | `/api/threads/{id}/runs/{run_id}/messages` | 运行结束时消息列表 |
| GET | `/api/threads/{id}/runs/{run_id}/join` | 同 stream（GET，观察者） |
| GET | `/api/threads/{id}/goal` | 获取目标状态 |
| GET | `/api/threads/{id}/activity` | 最近运行活动摘要 |

### LangGraph 兼容别名

以下路径映射到原生 API（保留查询串与请求体）：

- `POST /api/langgraph/threads` → `POST /api/threads`
- `GET|DELETE /api/langgraph/threads/{id}` → `/api/threads/{id}`
- `GET /api/langgraph/threads/{id}/state` → `/api/threads/{id}/state`
- `POST /api/langgraph/threads/{id}/history` → `/api/threads/{id}/history`
- `POST /api/langgraph/threads/{id}/runs` → `/api/threads/{id}/runs`
- `POST /api/langgraph/threads/{id}/runs/stream` → `/api/threads/{id}/runs/stream`
- `POST /api/langgraph/threads/{id}/runs/wait` → `/api/threads/{id}/runs/wait`
- `POST /api/langgraph/runs/stream` → `POST /api/runs/stream`（自动建线程）
- `POST /api/langgraph/runs/wait` → `POST /api/runs/wait`
- `GET|POST /api/langgraph/threads/{id}/runs/{run_id}/stream` → 原生 stream
- `POST /api/threads/{id}/runs/{run_id}/stream` 携带 `?action=interrupt` 可取消运行

## 运行 Runs

创建运行请求体：

```json
{
  "assistant_id": "lead_agent",
  "input": {
    "messages": [{"role": "user", "content": "hello"}],
    "goal": null
  },
  "config": {
    "recursion_limit": 100,
    "configurable": {"model_name": "mock", "is_plan_mode": false}
  },
  "context": {"locale": "zh-CN"},
  "stream_mode": ["values", "messages-tuple", "updates", "custom"],
  "on_disconnect": "cancel"
}
```

- `input.messages` 也支持 `input` 为字符串（自动包装为一条 user 消息）。
- 支持 `Idempotency-Key`（同一线程内幂等复用）。
- `on_disconnect`（stream/wait）：`cancel`（默认）或 `continue`。
- 非法 `stream_mode` 返回 `422`。

`/wait` 返回：

```json
{"thread_id":"...","run_id":"...","status":"success","messages":[...],"error":null,"stop_reason":null}
```

`/runs/{run_id}` 返回运行记录：

```json
{"run_id":"...","thread_id":"...","status":"success","error":null,"stop_reason":null,
 "created_at":"...","started_at":"...","finished_at":"...","metadata":{}}
```

### SSE 事件

`Content-Type: text/event-stream`，每帧：

```
event: <channel>
data: <json>

```

通道：

| event | data |
| --- | --- |
| `metadata` | `{"run_id":"...","thread_id":"..."}` |
| `values` | `{"messages":[...]}`（每轮模型后的状态） |
| `messages-tuple` | `[message_chunk, metadata]`（模型增量） |
| `updates` | `{"node":"model"|"tools","update":{...}}` |
| `custom` | 中间件自定义事件（如 `title`、`todo`、`approval_request`） |
| `error` | `{"name":"...","message":"..."}` |
| `end` | `{"status":"success"}` |

## 资源 API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/api/threads/{id}/uploads` | 上传文件（multipart `files`，或 JSON `{name, content}`） |
| GET | `/api/threads/{id}/uploads` | 列出上传文件 |
| GET | `/api/threads/{id}/artifacts` | 列出工作区产物 |
| GET | `/api/threads/{id}/artifacts/{path}` | 读取产物内容 |
| GET | `/api/threads/{id}/artifacts/{path}/download` | 下载产物 |
| GET | `/api/skills` | 列出发现的技能 |
| POST | `/api/skills` | 创建技能 `{name, description, body, ...}` |
| GET | `/api/skills/{name}` | 读取技能 |
| DELETE | `/api/skills/{name}` | 删除技能 |
| GET | `/api/memory` | 列出记忆条目 |
| POST | `/api/memory` | 添加记忆 `{content, category?}` |
| DELETE | `/api/memory/{id}` | 删除记忆 |
| GET | `/api/memory/search?q=` | 搜索记忆 |
| GET/POST | `/api/projects` | 项目列表 / 创建 |
| GET/PATCH/DELETE | `/api/projects/{id}` | 项目详情 / 更新 / 软删除 |
| POST | `/api/projects/{id}/archive`、`/restore` | 归档 / 恢复 |
| POST | `/api/projects/{id}/documents` | 添加文档 `{name, content}` |
| GET | `/api/projects/{id}/documents` | 列出文档 |
| GET | `/api/trash` | 回收站列表 |
| POST | `/api/trash/purge` | 清空回收站 |
| POST | `/api/trash/{kind}/{id}/restore` | 恢复 |
| GET/POST | `/api/scheduled-tasks` | 定时任务列表 / 创建 |
| GET/PATCH/DELETE | `/api/scheduled-tasks/{id}` | 定时任务详情 / 更新 / 删除 |

## 错误响应

```json
{"detail":"错误说明"}
```

| 状态码 | 含义 |
| --- | --- |
| 400 | 请求体格式错误 |
| 401 | 缺少或错误的鉴权凭据 |
| 404 | 资源不存在 |
| 409 | 冲突（线程忙、幂等键冲突） |
| 422 | 参数校验失败 |
| 500 | 内部错误 |
