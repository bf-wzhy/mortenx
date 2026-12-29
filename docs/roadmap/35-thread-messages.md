# 功能 31：线程历史消息 API 与 CLI

## 用户建议

`threads get` 只给我线程元数据，想回看某个会话到底聊了什么必须打开数据库或桌面端。
希望有一个只读接口和命令，按分页列出可见消息。

## 实现

- Gateway 新增 `GET /api/threads/{id}/messages?limit=&offset=`：
  - 读取最新 checkpoint 并过滤 `hidden` 消息（复用 runtime `visible_messages`）；
  - `limit` 默认 50，范围 1..=200；`offset` 默认 0；
  - 返回 `{thread_id, messages, total, limit, offset}`，未知线程 404。
- CLI 新增 `mortenx threads messages <id> [--limit N] [--offset N] [--json]`：
  - 文本模式输出 `[role] (name): content`，assistant 有工具调用时标注数量；
  - `--json` 输出与 API 相同的分页结构。
- 更新 `docs/API.md`。

## 测试

- `mortenx-gateway/tests/api.rs::thread_messages_list_pagination`
- `mortenx-cli/tests/cli.rs::threads_messages_shows_history_and_pagination`
