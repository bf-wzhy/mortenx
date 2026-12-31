# 功能 46：Subagents 上下文继承、隔离执行、自动回收与会话选项卡

## 实现

- 上下文继承与隔离：
  - `SubagentsConfig.inherit_context` / `max_context_messages` 控制继承最近父上下文条数。
  - `Agent` 在工具批次前将父会话可见消息快照写入 `ToolContext.parent_context`；
    子智能体获得隔离副本（排除父 system prompt），并追加委派任务消息，不修改父上下文。
- 环境共享与自动回收：
  - 子智能体复用父工作区（同一沙箱环境）与工具注册表（不含 task，避免递归）；
  - 运行结束即释放子智能体 Agent 实例与并发许可，实现临时创建/自动回收。
- 生命周期事件：
  - `subagent_started` / `subagent_completed`（含 subagent_id、parent_thread_id/run_id、
    task、status、report/error、usage、reclaimed、时间戳），持久化到会话事件。
- 桌面端：
  - 右侧面板新增 Subagents 选项卡，实时显示当前会话子智能体工作状态、任务、结果与回收状态；
    切换线程时从历史事件恢复列表。

## 测试

- `mortenx-harness::subagents::tests::delegated_subagent_inherits_isolated_parent_context`
- `mortenx-harness::subagents::tests::task_tool_emits_subagent_lifecycle_events_with_shared_workspace`
