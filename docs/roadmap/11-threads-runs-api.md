# 功能 11：线程、运行 REST 与 SSE API（mortenx-gateway）

## 目标

在 Gateway 中提供 deer-flow 核心会话生命周期 API 与 LangGraph 兼容别名，
覆盖线程 CRUD、运行创建/等待/流式/取消、检查点状态/历史、事件与消息查询。

## 交付内容

### 线程 API（`routes/threads.rs`）

| 方法 | 路径 | 行为 |
| --- | --- | --- |
| POST | `/api/threads` | 创建线程（`title`、`metadata`、`project_id`，校验项目存在且未删除），返回 `{thread_id,id,title,metadata,project_id,created_at,updated_at}` |
| POST | `/api/threads/search` | `{limit?,offset?,search?}` 搜索标题/ID/元数据，返回 `{threads,total}` |
| GET | `/api/threads/{id}` | 获取线程（软删除不可见） |
| PATCH | `/api/threads/{id}` | 更新标题/元数据/项目（`project_id:null` 可清除） |
| DELETE | `/api/threads/{id}` | 删除线程记录并清理线程目录（工作区/上传/输出） |
| GET | `/api/threads/{id}/state` | 最新检查点状态：`{values,next,config}`；空线程返回空消息 |
| POST | `/api/threads/{id}/history` | 检查点历史 `{limit?,before?}`，返回 `{checkpoints,history}`（倒序） |
| GET | `/api/threads/{id}/goal` | 最新检查点中的 goal（无则 null） |
| GET | `/api/threads/{id}/activity` | 最近运行状态摘要 |

### 运行 API（`routes/runs.rs`）

- `POST /api/threads/{id}/runs`：创建运行（支持 `Idempotency-Key`），返回运行记录
- `POST /api/threads/{id}/runs/wait`：创建并等待终态（最长 120s），返回
  `{thread_id,run_id,status,messages,error,stop_reason,title,usage}`；
  `error` 状态保证非空错误字符串；设置 `Content-Location`
- `POST /api/threads/{id}/runs/stream`：创建并 SSE 流式返回；设置
  `Content-Location: /api/threads/{id}/runs/{run_id}`；`on_disconnect` 默认 `cancel`
  （客户端断开时通过 Drop guard 取消运行），`continue` 保持运行
- `POST /api/runs/wait`、`POST /api/runs/stream`：无状态端点，自动创建线程
- `GET /api/threads/{id}/runs`：运行列表 `?limit=`
- `GET /api/threads/{id}/runs/{run_id}`：运行详情（含 output/messages/title/usage）
- `POST /api/threads/{id}/runs/{run_id}/cancel`：取消运行
- `GET|POST /api/threads/{id}/runs/{run_id}/stream`：订阅/回放 SSE；
  `?after_seq=` 断点续传；POST `?action=interrupt|rollback` 取消运行；非法 action 422
- `GET /api/threads/{id}/runs/{run_id}/join`：同 stream（观察者，不取消运行）
- `GET /api/threads/{id}/runs/{run_id}/events`：持久化事件列表（`after_seq`、`limit`）
- `GET /api/threads/{id}/runs/{run_id}/messages`：运行消息（output 或最新检查点，过滤 hidden）
- `POST /api/runs/{run_id}/cancel`、`GET /api/runs/{run_id}/messages` 全局便捷端点

### SSE 帧格式

响应头：`Content-Type: text/event-stream`、`Cache-Control: no-cache, no-transform`、
`Connection: keep-alive`、`X-Accel-Buffering: no`；事件帧 `event: <name>\ndata: <json>\n\n`：

| event | data |
| --- | --- |
| `metadata` | `{"run_id","thread_id"}` |
| `messages-tuple` | `[assistant_message, {"langgraph_node":"model","model":...}]` |
| `values` | `{"messages":[visible messages...]}` |
| `updates` | `{"node":"model"|"tools","update":{"messages":[...]}}` |
| `custom` | `{"name":"title"|"token_usage"|"todo"|"context_compacted"|"approval_request"|...,"data":{...}}` |
| `error` | `{"name":"RunError","message":"..."}` |
| `end` | `{"status":"success"|"error"|"cancelled","error":...,"stop_reason":...}` |

实时流先订阅广播再回放数据库事件（按 `seq` 去重）；本轮修复了终态竞态：
所有运行事件（含 `run.start`/`run.end`/`run.error`）统一持久化并广播，
消费循环优先排空已入队的实时帧，再检查终态，避免快速结束时丢失中间帧。

### LangGraph 兼容别名

注册与原生端点等价的 `/api/langgraph/threads`、`/api/langgraph/threads/{id}/state`、
`/history`、`/runs`、`/runs/wait`、`/runs/stream`、运行详情/取消/流/事件/消息，
以及 `/api/langgraph/runs/wait`、`/api/langgraph/runs/stream`（自动建线程）。

## 测试（网关集成测试 `tests/api.rs`）

- 线程 CRUD/搜索/空状态/历史/目标/活动/删除后 404
- 运行完整生命周期：wait、state、history、runs 列表、run 详情、events（run.start/
  message.assistant/run.end 顺序）、messages、activity、模型只调用一次
- SSE：响应头、Content-Location、metadata/messages-tuple/values/end 帧、
  join 回放完整内容
- LangGraph 别名与无状态端点
- 错误：非法 input 422、非法 stream_mode 422、非法 JSON 422、缺失线程 404、
  幂等键复用与输入冲突 409
- 取消：慢 provider 运行取消后状态为 cancelled

## 与 deer-flow 的差异

- 未实现运行分支/回放（regenerate/edit-regenerate）、fork/share、检查点级状态更新、
  goal 续跑、运行中追加输入（inputs/inbox）。
- 未实现 `stream_mode` 过滤（当前始终发送全部通道），也未实现 `messages` 增量 token
  流（按完整 assistant 消息发送 `messages-tuple`）。
- LangGraph 响应字段为子集兼容（保留 `thread_id`、`values`、`next`、`config` 等核心字段）。
