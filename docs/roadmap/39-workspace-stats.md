# 功能 35：工作区统计 API 与 CLI

## 用户建议

用了一段时间后，我想知道一共聊了多少会话、运行成功/失败各多少、花了多少 token，
以及各模型的使用分布，而不是逐个线程去翻。

## 实现

- `SqliteStore::stats()` 汇总：
  - 活跃线程数、运行总数与按状态分布（`by_status`、`active`）；
  - 从 runs.output_json 的 `usage` 汇总 `tokens.{input,output,total}`；
  - 按 `model_name` 聚合模型运行次数与 token；
  - 事件数、检查点数、项目（active/archived/trashed）、定时任务（total/enabled）。
- Gateway 新增 `GET /api/stats`。
- CLI 新增 `mortenx stats [--json]`：文本模式输出线程、运行状态、token、模型、
  事件/检查点、项目与任务摘要；`--json` 输出原始统计对象。
- 更新 `docs/API.md`。

## 测试

- `mortenx-runtime::store::tests::stats_aggregates_runs_and_usage`
- `mortenx-gateway/tests/api.rs::stats_endpoint_summarizes_workspace_usage`
- `mortenx-cli/tests/cli.rs::stats_command_reports_workspace_summary`
