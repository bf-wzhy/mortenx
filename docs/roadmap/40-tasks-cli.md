# 功能 36：定时任务 CLI

## 用户建议

Gateway 有 `/api/scheduled-tasks`，但 CLI 用户没法创建/查看/触发定时任务，希望把日常检查
配置成任务并在终端一键手动执行。

## 实现

- 将「触发定时任务」逻辑从 Gateway 路由下沉到 `RunManager::trigger_scheduled_task(task_id)`：
  - 校验任务存在且 prompt 非空；
  - 复用任务绑定的 thread 或自动创建同名线程；
  - 支持任务 `model_name` 写入 `configurable.model_name`；
  - 返回 `(thread_id, RunRecord)`，供 Gateway 与 CLI 共用。
- Gateway `/api/scheduled-tasks/{id}/trigger` 改为调用该运行时方法，响应结构不变。
- CLI 新增 `mortenx tasks` 子命令：
  - `list [--json]`
  - `create <name> --schedule <expr> [--prompt] [--description] [--thread] [--model] [--disabled] [--json]`
  - `delete <id>`
  - `trigger <id> [--json]`（空 prompt 任务报错）
- 更新 `docs/roadmap/36-tasks-cli.md`。

## 测试

- `crates/mortenx-cli/tests/cli.rs::tasks_cli_create_list_trigger_delete`
  - 创建任务（JSON）→ 列表文本/JSON → 手动触发得到 run/thread → 空 prompt 触发失败 →
    删除后列表不再包含。
- 原 Gateway 定时任务触发测试继续通过（回归）。
