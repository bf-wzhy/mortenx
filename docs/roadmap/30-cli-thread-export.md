# 功能 30：CLI 导出线程

## 用户建议

导出的能力不应该只有启动服务后才能用；在终端里也希望能直接
`mortenx threads export <id> --format markdown --output chat.md`，方便归档和分享。

## 实现

- `mortenx-cli` 的 `ThreadsCommand` 新增 `Export { id, format, output }`：
  - `--format markdown|md`（默认）或 `json`，其他格式返回参数错误；
  - `--output/-o <path>` 写入文件（自动创建父目录）并输出 `exported <id> to <path>`；
  - 未指定 `--output` 时直接输出到标准输出，可重定向。
- 复用 `mortenx-runtime` 功能 29 的导出模块，保证 CLI 与 Gateway 输出一致。
- 导出文件名/线程内容不受工作区沙箱限制（只读导出，由用户指定路径）。

## 测试

- `crates/mortenx-cli/tests/cli.rs::threads_export_markdown_json_and_file`
  - 运行 mock 对话后导出 Markdown 含用户与助手消息；
  - JSON 导出包含 `thread.id` 与 `message_count`；
  - `--output` 写出文件；非法格式失败并提示。
