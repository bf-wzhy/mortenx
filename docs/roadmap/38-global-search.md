# 功能 38：全局会话搜索（标题 + 消息内容）

## 用户建议

线程多了以后，只按标题搜索找不到「那次讨论过某个关键词」的会话。希望有一个全局搜索，
能同时匹配标题和对话内容，并给出上下文片段。

## 实现

- `mortenx-runtime::threads::search_threads(store, query, limit)`：
  - 大小写不敏感匹配线程标题与最新 checkpoint 的可见消息（排除 hidden）；
  - 每线程返回 `{thread_id, title, updated_at, matched_in, snippet, matches}`，
    `matched_in` 含 `title` / `message`，消息匹配含 `message_index` 与 `role`；
  - 结果 snippet 截取命中词前后上下文并合并换行；空查询返回参数错误，limit 限制 1..100。
- Gateway 新增 `GET /api/search?q=&limit=`，返回 `{query, results, total}`；
  空查询 422。
- CLI 新增 `mortenx search <query> [--limit N] [--json]`，文本模式输出
  `thread_id  title  [matched_in]  snippet`。
- 更新 `docs/API.md`。

## 测试

- `mortenx-runtime::threads::tests::search_threads_matches_titles_and_messages`
- `mortenx-gateway/tests/api.rs::global_search_finds_thread_titles_and_message_content`
- `mortenx-cli/tests/cli.rs::search_command_finds_title_and_message_content`
