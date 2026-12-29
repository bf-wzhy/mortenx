# 功能 37：CLI 线程分叉

## 用户建议

API 支持分叉了，但终端用户也希望能一行命令完成：`mortenx threads fork <id> --title "分支" --max-messages 2`。

## 实现

- `mortenx-cli` 的 `ThreadsCommand` 新增 `Fork { id, title, max_messages, json }`：
  - 复用 `mortenx_runtime::fork_thread`，与 Gateway 行为一致；
  - 默认文本输出 `forked <source> -> <new> (N messages)`；
  - `--json` 输出 `{thread, thread_id, source_thread_id, message_count}`；
  - 空标题、`--max-messages 0`、未知线程均报错返回非 0 退出码。

## 测试

- `crates/mortenx-cli/tests/cli.rs::threads_fork_creates_new_thread_with_truncated_context`
  - 运行一次 mock 对话 → fork 并截断 2 条消息 → 校验新线程标题、来源 metadata、
    消息计数，以及源线程仍存在；非法 `--max-messages 0` 被拒绝。
