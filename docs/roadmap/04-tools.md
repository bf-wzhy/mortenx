# 功能 4：工具注册表、内置文件工具与受控 Shell（mortenx-harness::tools）

## 目标

对齐 deer-flow `deerflow/tools/` 的工具协议与本地内置工具，提供统一注册、参数校验、
超时/取消控制与安全策略。

## 交付内容

- **`Tool` trait**：`name()`、`definition()`（JSON Schema）、`dangerous()`、
  `execute(call, ctx) -> Result<String>`
- **`ToolContext`**：工作区、thread/run id、shell 策略、结果截断字节数、取消令牌、
  可选人工审批回调 `ApprovalCallback`
- **`ToolRegistry`**
  - `with_builtins()` 注册：`read_file`、`write_file`、`edit_file`、`list_dir`、
    `glob`、`grep`、`bash`
  - `definitions()` 生成 OpenAI function 工具列表
  - `execute()`：未知工具、参数 schema requires 校验、错误统一转为 `ToolResult{is_error}`
  - 每个工具执行带超时（`context.default_timeout_secs`，默认 60s）与取消令牌竞争
  - `execute_many()` 并发执行并保持顺序
  - 结果 UTF-8 安全截断（`truncated N bytes` 标记）
- **文件工具**（`tools/fs.rs`）：映射功能 3 的文件原语，参数名与 deer-flow 常见调用一致
  （`old_string/new_string`，兼容 `old/new` 别名）
- **Shell 工具 `bash`**（`tools/shell.rs`）
  - 默认禁用，需 `tools.shell_enabled=true`
  - 支持 `shell_allowlist`（按可执行名或命令前缀）
  - `workdir` 限制在工作区内（经 `Workspace::resolve_existing` 校验）
  - `bash -lc` 执行，`kill_on_drop`，stdin 关闭
  - 超时（受配置上限钳制）与取消令牌；输出包含 `exit_code`、`stdout`、`stderr`，
    按 `max_result_bytes` 截断
  - `dangerous() == true`，供审批中间件识别

## 测试

- 工具注册/缺失必填参数/未知工具
- 执行超时与取消令牌
- UTF-8 截断安全
- 文件工具完整链路（写→读偏移→编辑→列目录→glob→grep→路径逃逸拒绝）
- Shell：禁用拒绝、工作区 cwd 执行、allowlist 拒绝、workdir 逃逸拒绝、超时

## 与 deer-flow 的差异

- shell 使用宿主 `bash` 进程而非容器；沙箱隔离依赖路径校验与显式启用策略。
- 未实现 `present_files`、`view_image`、`tool_search`、后台任务等工具（部分在后续功能）。
