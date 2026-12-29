# 产品迭代 Roadmap

由「用户建议 → 开发者实现」循环推进，每个条目对应一次本地提交与 `docs/roadmap/` 详细说明。

| 序号 | 用户建议 | 交付 | 状态 | 文档 |
| --- | --- | --- | --- | --- |
| 28 | 给已有会话改名 | CLI `threads rename` | ✅ | [28-cli-thread-rename.md](roadmap/28-cli-thread-rename.md) |
| 29 | 想把会话导出保存或分享 | 线程导出 API（JSON / Markdown） | ✅ | [29-thread-export-api.md](roadmap/29-thread-export-api.md) |
| 30 | 想在终端里直接导出会话文件 | CLI `threads export`（Markdown/JSON、`--output`） | ✅ | [30-cli-thread-export.md](roadmap/30-cli-thread-export.md) |
| 31 | 想快速查看某个会话的历史消息 | 线程消息分页 API + CLI `threads messages` | ✅ | [31-thread-messages.md](roadmap/31-thread-messages.md) |
| 32 | 想从某段对话分叉出新会话做尝试 | 线程分叉 API（复制检查点、可截断） | ✅ | [32-thread-fork-api.md](roadmap/32-thread-fork-api.md) |
| 33 | 想在终端里快速分叉会话做实验 | CLI `threads fork`（`--title`、`--max-messages`） | ✅ | [33-cli-thread-fork.md](roadmap/33-cli-thread-fork.md) |
| 34 | 想搜索历史对话中出现过的内容 | 全局搜索 API + CLI `mortenx search` | ✅ | [34-global-search.md](roadmap/34-global-search.md) |
| 35 | 想直观看到总用量与运行状态 | 工作区统计 API + CLI `mortenx stats` | ✅ | [35-workspace-stats.md](roadmap/35-workspace-stats.md) |
| 36 | 想在终端管理并手动执行定时任务 | 定时任务运行时复用 + CLI `tasks list/create/delete/trigger` | ✅ | [36-tasks-cli.md](roadmap/36-tasks-cli.md) |
| 37 | 配置了定时任务却不会自动运行 | 后台调度循环（轮询到期任务、回写状态与下次时间） | ✅ | [37-background-scheduler.md](roadmap/37-background-scheduler.md) |
| 38 | 修复 Windows 下两个 harness 测试失败 | 符号链接/junction 测试跨平台；shell cwd 断言兼容 MSYS 路径映射 | ✅ | [38-windows-test-portability.md](roadmap/38-windows-test-portability.md) |
