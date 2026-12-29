# 产品迭代 Roadmap

由「用户建议 → 开发者实现」循环推进，每个条目对应一次本地提交与 `docs/roadmap/` 详细说明。

| 序号 | 用户建议 | 交付 | 状态 | 文档 |
| --- | --- | --- | --- | --- |
| 28 | 希望对话回复逐字流式输出 | 端到端 token 增量流（LLM → Harness → Runtime → Gateway / CLI / Desktop） | ✅ | [28-streaming-token-output.md](roadmap/28-streaming-token-output.md) |
| 29 | 希望把会话加入项目并共享项目数据 | 会话归属项目 + 跨会话公共数据区域与上传 | ✅ | [29-project-shared-data.md](roadmap/29-project-shared-data.md) |
| 30 | 希望多个工具调用并行执行并实时看到状态 | 工具批并发执行 + `tool_start`/`tool_result` 流式状态 | ✅ | [30-parallel-streaming-tools.md](roadmap/30-parallel-streaming-tools.md) |
| 31 | 希望桌面端把会话移动到项目 | 会话选项卡“移入项目”菜单（移动语义） | ✅ | [31-thread-move-project-menu.md](roadmap/31-thread-move-project-menu.md) |
| 32 | 给已有会话改名 | CLI `threads rename` | ✅ | [32-cli-thread-rename.md](roadmap/32-cli-thread-rename.md) |
| 33 | 想把会话导出保存或分享 | 线程导出 API（JSON / Markdown） | ✅ | [33-thread-export-api.md](roadmap/33-thread-export-api.md) |
| 34 | 想在终端里直接导出会话文件 | CLI `threads export`（Markdown/JSON、`--output`） | ✅ | [34-cli-thread-export.md](roadmap/34-cli-thread-export.md) |
| 35 | 想快速查看某个会话的历史消息 | 线程消息分页 API + CLI `threads messages` | ✅ | [35-thread-messages.md](roadmap/35-thread-messages.md) |
| 36 | 想从某段对话分叉出新会话做尝试 | 线程分叉 API（复制检查点、可截断） | ✅ | [36-thread-fork-api.md](roadmap/36-thread-fork-api.md) |
| 37 | 想在终端里快速分叉会话做实验 | CLI `threads fork`（`--title`、`--max-messages`） | ✅ | [37-cli-thread-fork.md](roadmap/37-cli-thread-fork.md) |
| 38 | 想搜索历史对话中出现过的内容 | 全局搜索 API + CLI `mortenx search` | ✅ | [38-global-search.md](roadmap/38-global-search.md) |
| 39 | 想直观看到总用量与运行状态 | 工作区统计 API + CLI `mortenx stats` | ✅ | [39-workspace-stats.md](roadmap/39-workspace-stats.md) |
| 40 | 想在终端管理并手动执行定时任务 | 定时任务运行时复用 + CLI `tasks list/create/delete/trigger` | ✅ | [40-tasks-cli.md](roadmap/40-tasks-cli.md) |
| 41 | 配置了定时任务却不会自动运行 | 后台调度循环（轮询到期任务、回写状态与下次时间） | ✅ | [41-background-scheduler.md](roadmap/41-background-scheduler.md) |
| 42 | 修复 Windows 下两个 harness 测试失败 | 符号链接/junction 测试跨平台；shell cwd 断言兼容 MSYS 路径映射 | ✅ | [42-windows-test-portability.md](roadmap/42-windows-test-portability.md) |
