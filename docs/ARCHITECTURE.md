# 架构设计（Architecture）

## 1. 总览

```
┌──────────────────────────────────────────────────────────────────────┐
│                        mortenx-cli                                   │
│  init / doctor / serve / chat / run / threads / skills               │
└───────────────┬──────────────────────────────────────────────────────┘
                │
┌───────────────▼──────────────────────────────────────────────────────┐
│                        mortenx-gateway                               │
│  axum: REST + SSE   /api/*  /api/langgraph/*                         │
│  middleware: Trace -> CORS -> Auth(optional) -> Router               │
│  state: AppState { config, runtime: RunManager, storage, ... }       │
└───────────────┬──────────────────────────────────────────────────────┘
                │
┌───────────────▼──────────────────────────────────────────────────────┐
│                        mortenx-runtime                               │
│  RunManager: 并发运行、取消令牌、事件广播、SSE 订阅/回放              │
│  SqliteStore: threads / runs / events(seq) / checkpoints / projects  │
│  uploads / artifacts / scheduled_tasks                               │
└───────────────┬──────────────────────────────────────────────────────┘
                │
┌───────────────▼──────────────────────────────────────────────────────┐
│                        mortenx-harness                               │
│  Agent: 循环 + 中间件管线                                            │
│  Tools: Registry + builtin(fs/shell/task/todo/...)+MCP              │
│  Sandbox: Workspace 路径约束 + 命令策略                              │
│  Skills / Memory / Compaction / Approvals / Prompt                   │
└───────────────┬──────────────────────────────────────────────────────┘
                │
      ┌─────────┴─────────┐
      ▼                   ▼
┌──────────────┐   ┌──────────────┐
│ mortenx-llm  │   │ mortenx-core │
│ Provider     │   │ types/config │
│ OpenAI/Mock  │   │ events/error │
└──────────────┘   └──────────────┘
```

## 2. 核心数据流（一次 Run）

1. 客户端 `POST /api/threads/{thread_id}/runs`（或 `/api/langgraph/...`）。
2. Gateway 校验请求，`RunManager::create_run` 写入 `runs` 表（status=`pending`）。
3. 后台 task 获取运行权，把状态置为 `running`，发布 `run.start` 事件。
4. Agent 从 Checkpoint 恢复消息历史，追加本次输入消息。
5. 进入 agent 循环：
   - 中间件 `before_model`（记忆注入、技能提示、上下文压缩、token 预算）
   - 调用 `ModelProvider::chat`
   - 中间件 `after_model`（循环检测、标题、用量统计）
   - 若返回 tool calls：执行工具（带审批/超时/沙箱），追加 ToolMessage，发布 `tools` 事件，继续循环
   - 否则终止：保存 Checkpoint，发布 `values`/`messages`/`run.end` 事件
6. `RunManager` 更新 run 终态，广播给所有 SSE 订阅者；`/wait` 返回最终状态。

## 3. 状态模型

- **Thread**：会话容器，拥有消息历史检查点、元数据、标题、项目归属。
- **Run**：一次执行，状态机 `pending → running → success | error | cancelled | interrupted`。
- **Checkpoint**：不可变的消息 + 状态快照，单调 `checkpoint_id`，用于历史与回放。
- **RunEvent**：线程内单调递增 `seq`，字段与 deer-flow 契约保持一致：
  `{thread_id, run_id, seq, event_type, category, content, metadata, created_at}`。
- **StreamFrame**：SSE 帧，`event: <channel>\ndata: <json>\n\n`，支持 `values`、
  `messages-tuple`/`messages`、`updates`、`custom`、`error`、`end`。

## 4. Agent 中间件管线

中间件是 `trait Middleware`，围绕模型调用与工具执行提供钩子：

```rust
#[async_trait]
pub trait Middleware: Send + Sync {
    async fn before_model(&self, ctx: &mut RunContext, messages: &mut Vec<Message>) -> Result<()>;
    async fn after_model(&self, ctx: &mut RunContext, response: &mut ModelResponse) -> Result<()>;
    async fn before_tool(&self, ctx: &mut RunContext, call: &ToolCall) -> Result<ToolDecision>;
    async fn after_tool(&self, ctx: &mut RunContext, result: &mut ToolResult);
}
```

内置中间件：`LoopDetection`、`ToolErrorHandling`、`ToolOutputBudget`、`TokenUsage`、
`TokenBudget`、`Summarization`、`Title`、`MemoryInjection`、`SkillContext`、
`Approval`、`Todo`、`Guardrails`。

## 5. 沙箱与工具

- `Workspace` 将根路径 canonicalize；所有文件工具解析目标路径时必须仍位于根内
  （同时检查 `..` 与符号链接逃逸）。
- 工具声明 JSON Schema 参数；Agent 调用前校验参数类型。
- Shell 工具支持超时、输出字节上限、工作目录限制、可选审批模式（allow/deny/ask）。
- 工具结果统一截断并保留 `tool_call_id`，错误以 `is_error` 结果返回给模型。

## 6. 持久化

SQLite 表（`mortenx-runtime`）：

```
threads(id, title, metadata_json, project_id, created_at, updated_at, deleted_at)
runs(id, thread_id, status, input_json, output_json, error, stop_reason,
     model_name, created_at, started_at, finished_at, metadata_json)
run_events(thread_id, run_id, seq, event_type, category, content_json,
           metadata_json, created_at, PRIMARY KEY(thread_id, seq))
checkpoints(thread_id, checkpoint_id, step, state_json, created_at,
            PRIMARY KEY(thread_id, checkpoint_id))
projects(...), project_documents(...), uploads(...), artifacts(...),
scheduled_tasks(...), skills_state(...), memory_entries(...)
```

## 7. 安全

- 默认监听 `127.0.0.1:8001`。
- 可选 `server.api_key` / `MORTENX_API_KEY`；配置后所有 `/api/*` 需要 `Authorization: Bearer`。
- CORS 可配置源；默认仅本机开发。
- 工具在沙箱内运行；shell 默认关闭，需配置显式启用。
- 上传文件名清理路径分隔符并限制大小。

## 8. 与 deer-flow 的映射

见 [FEATURE_MAP.md](FEATURE_MAP.md)。API 命名、事件信封、线程/运行生命周期尽量对齐，
前端与 LangGraph SDK 常见调用路径（`/api/langgraph/threads/...`）由路由别名支持。
