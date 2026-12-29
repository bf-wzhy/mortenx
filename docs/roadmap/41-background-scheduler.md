# 功能 41：后台定时任务调度循环

## 用户建议

我在 `scheduled-tasks` 里建了任务，但除了手动点 trigger 之外它永远不会自己跑。
希望服务启动后能按时间自动执行，并且能看到上次运行结果和下次运行时间。

## 实现

- `mortenx-runtime::scheduler`：
  - `parse_interval_secs` / `next_run_after`：支持 `every 30s`、`every 5m`、
    `every 2h`、`every 1d`（大小写不敏感、单位支持 s/m/h/d 及全称）、
    `@hourly` / `@daily` / `@weekly`；也接受显式 RFC3339 `next_run_at`。
  - `run_scheduler_tick(manager, now)`：遍历启用的任务：
    - 无 `next_run_at` 的 interval 任务首次发现时初始化下次时间（不立即执行）；
    - 到期任务调用 `RunManager::trigger_scheduled_task`，成功记 `last_status=triggered`
      并推进 `next_run_at`，失败记 `last_status=error` 且不阻塞其他任务；
    - 未到期/禁用任务跳过。
  - `spawn_scheduler(manager)`：按 `scheduler.poll_interval_secs`（最小 1s）循环执行 tick。
- `SqliteStore` 新增 `set_scheduled_next_run` 与 `record_scheduled_run`。
- `mortenx serve` 在 `scheduler.enabled=true` 时启动后台调度任务；关闭时保持原行为。
- 文档更新 `CONFIG.md` / `API.md` / `FEATURE_MAP.md`。

## 测试

- `mortenx-runtime::scheduler::tests::parses_interval_schedules`
- `mortenx-runtime::scheduler::tests::scheduler_tick_triggers_due_tasks_and_advances_next_run`
  - 到期任务触发 1 次并回写状态/时间；同刻再次 tick 不重复触发；
  - 禁用任务与未来任务不触发；mock provider 运行最终成功。
