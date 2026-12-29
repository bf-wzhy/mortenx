# 功能 13：命令行工具（mortenx-cli）

## 目标

提供开箱即用的终端入口，覆盖配置初始化、环境体检、网关启动、一次性/交互式对话、
线程与技能管理；所有命令默认以当前目录为项目根，可通过 `--root` / `--config` 覆盖。

## 交付内容（二进制名 `mortenx`）

| 命令 | 说明 |
| --- | --- |
| `init [--force]` | 写入带注释的默认 `config.yaml`（mock 离线模型）、创建 `skills/` 与 `.mortenx/`；已存在时报错，`--force` 覆盖 |
| `doctor [--json]` | 检查配置存在/可解析/校验通过、模型配置与缺失 API Key 警告、storage 可写、sandbox 可创建、技能数量、记忆路径；任意失败时退出码 1 |
| `serve [--host] [--port] [--api-key]` | 加载配置并覆盖 host/port/api_key，初始化 tracing，构建 `AppState` 启动 Gateway；监听地址打印到 stdout，Ctrl-C 优雅退出 |
| `run <message> [--thread ID] [--model NAME] [--json] [--timeout SECS]` | 直接通过 `RunManager` 执行一次对话；`--json` 输出 `{thread_id,run_id,status,error,stop_reason,assistant,messages}`；失败退出码 1 |
| `chat [--thread ID] [--model NAME]` | 交互式 REPL（逐行读取 stdin）：打印 assistant 回复，支持 `/new` 新建线程、`/threads` 列出最近线程、`/exit` 退出；也支持管道输入 |
| `threads list [--limit] [--offset] [--search] [--json]` | 列出线程 |
| `threads create [--title]` / `get <id>` / `delete <id>` | 创建（输出 JSON）/查看/删除线程（含清理线程目录） |
| `skills list [--json]` / `show <name>` / `create <name> --description --body` / `delete <name>` | 技能发现与管理，名称自动规范化 |

## 全局参数与环境变量

- `--root <dir>`：项目根（默认当前目录，canonicalize）
- `--config <path>` 或 `MORTENX_CONFIG`：配置文件路径，默认 `<root>/config.yaml`
- `RUST_LOG`：覆盖 `log_level`（tracing EnvFilter）
- 未执行 `init` 且缺少配置时，`run`/`serve`/`threads`/`skills` 返回明确错误提示

## 默认配置模板

包含 server（host/port/api_key/cors）、mock 模型示例与 OpenAI-compatible 注释示例、
agent、tools（shell 默认关闭）、sandbox、memory、skills、subagents、summarization、
loop_detection、token_budget、storage（SQLite）、mcp、scheduler、projects 全套字段。

## 测试（`crates/mortenx-cli/tests/cli.rs`，4 项）

- `init` 创建配置与 skills 目录、重复执行失败、`--force` 成功
- `doctor --json` 合格配置 `ok=true` 且含 config 检查；空目录缺配置 `ok=false`；
  `run "hello"` 输出 `[mock] hello`；`run --json` 字段校验
- `chat` 管道输入对话、`threads create/list/get/delete`、`skills create/list/show/delete`
- `serve --port <free>` 启动后轮询 `/health` 返回 `status=ok`，随后终止进程

## 与 deer-flow 的差异

- deer-flow 的 TUI（Textual）与 `make setup` 交互式向导未实现；mortenx 提供精简 REPL 与
  `init` 一键生成默认配置。
- 未实现配置升级迁移、`.env` 自动加载（环境变量展开已支持）、多 profile 切换。
- 对话使用持久化线程历史，但未实现终端富文本/Markdown 渲染、工具调用可视化。
