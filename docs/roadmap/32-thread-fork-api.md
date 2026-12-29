# 功能 32：线程分叉（Fork）API

## 用户建议

探索不同追问方向时，不想污染原来的会话。希望像 Git 分支一样从当前对话分叉一个新线程，
并且可以只保留前几条消息作为新对话的上下文。

## 实现

- `mortenx-runtime::threads::fork_thread(store, source_id, title, max_messages)`：
  - 复制源线程最新 checkpoint 的完整 state（包含隐藏消息以保证上下文完整）；
  - `max_messages` 可截断为前 N 条消息（0 或非整数为非法）；`message_count` 返回实际复制条数；
  - 新线程继承 `project_id` 与 metadata，并写入 `forked_from` / `forked_at` /
    `forked_max_messages`；
  - 标题默认复制源线程标题，可由参数覆盖（空标题拒绝）；源线程保持不变。
- Gateway 新增 `POST /api/threads/{id}/fork`，请求体 `{title?, max_messages?}`，
  返回 `{thread, thread_id, source_thread_id, message_count}`；未知源线程 404，
  非法规格 422。
- 更新 `docs/API.md`。

## 测试

- `mortenx-runtime::threads::tests::fork_copies_checkpoint_and_metadata`
- `mortenx-gateway/tests/api.rs::thread_fork_copies_messages_and_can_truncate`
