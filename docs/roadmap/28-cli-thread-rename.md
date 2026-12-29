# 功能 28：CLI 重命名线程

## 用户建议

在终端里整理会话时，经常需要给已有线程改一个清晰标题；目前 CLI 只能 `create`/`get`/`delete`，
每次改名都得手动编辑数据库，希望提供 `mortenx threads rename <id> <title>`。

## 实现

- `mortenx-cli` 的 `ThreadsCommand` 新增 `Rename { id, title }` 子命令。
- 标题自动去除首尾空白；空标题返回参数错误（退出码非 0）。
- 复用 `SqliteStore::update_thread` 只更新标题，保留 metadata 与 project 绑定，
  并刷新 `updated_at`。
- 成功输出 `renamed <thread_id> -> <title>` 并返回成功退出码。

## 测试

- `crates/mortenx-cli/tests/cli.rs`：创建线程 → `threads rename` → `threads get` 验证新标题；
  空标题被拒绝。

## 使用

```bash
mortenx threads rename thread_xxx "发布计划讨论"
```
