# 配置参考（CONFIG）

配置文件默认路径为项目根目录的 `config.yaml`，可通过 `--config` 或环境变量
`MORTENX_CONFIG` 指定。所有字符串值支持 `$VAR` / `${VAR}` 环境变量替换；未定义变量替换为空字符串。

运行数据默认存放在 `.mortenx/`（可用 `MORTENX_HOME` 覆盖）。

## 完整示例

```yaml
config_version: 1

server:
  host: "127.0.0.1"
  port: 8001
  api_key: null            # 设置后 /api/* 需要 Authorization: Bearer <key>
  cors_origins: ["http://localhost:3000"]

log_level: info

models:
  - name: "mock"
    display_name: "Mock Model"
    provider: "mock"
    model: "mock-1"
    api_key: null
    base_url: null
    max_tokens: 4096
    temperature: 0.7
    supports_tools: true
  - name: "deepseek"
    provider: "openai"
    model: "deepseek-chat"
    base_url: "https://api.deepseek.com/v1"
    api_key: "$DEEPSEEK_API_KEY"
    supports_tools: true

default_model: "mock"

agent:
  name: "lead_agent"
  max_turns: 50
  system_prompt: null          # 覆盖默认系统提示
  max_output_tokens: 8192
  tool_output_max_bytes: 16384
  plan_mode: false

tools:
  shell_enabled: false         # 默认关闭 shell
  shell_timeout_secs: 30
  shell_allowlist: []          # 为空表示允许任意命令（仅在启用 shell 时）
  approval_mode: "auto"        # auto | always | never
  approval_rules: []           # [{tool: "bash", argument_key: "command", patterns: ["rm -rf*"]}]
  tool_permissions: []         # 每工具 allow / ask / deny（支持 tool="*"）
  max_result_bytes: 16384

sandbox:
  root: ".mortenx/workspace"   # 工作区根目录（相对项目根）
  allow_symlinks: false

memory:
  enabled: true
  path: ".mortenx/memory.json"
  max_entries: 200
  inject_top_k: 8

skills:
  enabled: true
  dirs: ["skills"]

subagents:
  enabled: true
  max_concurrent: 3
  max_turns: 20
  max_depth: 2
  inherit_context: true
  max_context_messages: 20

summarization:
  enabled: true
  max_context_tokens: 64000
  keep_last_messages: 6

loop_detection:
  enabled: true
  max_repeated_calls: 3

token_budget:
  enabled: false
  max_tokens: 200000
  warn_threshold: 0.8
  hard_stop_threshold: 1.0

storage:
  backend: "sqlite"
  path: ".mortenx/mortenx.db"

acp:
  enabled: true
  agents: []                   # [{name, command, args, env}] 自定义本地 ACP CLI

mcp:
  servers: []                  # [{name, command, args, env}]

scheduler:
  poll_interval_secs: 15

projects:
  trash_retention_days: 30
  shelf_index_max_entries: 20
  shelf_index_max_bytes: 4096
```


## 模型名称与上游模型字段（重要）

- `models[].name`：**本系统范围内的模型配置名/展示名**。用于 `default_model`、
  请求 `config.configurable.model_name`、`/api/models` 列表与运行记录
  `model_name`，也用于模型选择与日志展示。
- `models[].model`：**传给云端/上游模型 API 的真实模型标识**（如
  `deepseek-chat`、`gpt-4o-mini`），最终作为 OpenAI-compatible 请求体中的
  `"model"` 字段发送。

示例：

```yaml
models:
  - name: "deepseek-chat"        # 本地/展示名（可在 UI 与 API 中引用）
    provider: "openai"
    model: "deepseek-chat"       # 实际发给 DeepSeek API 的 model 字段
```

两者可以不同，例如：

```yaml
models:
  - name: "fast"                 # 本系统内引用名
    provider: "openai"
    model: "gpt-4o-mini"         # 实际发送给上游的模型标识
```

## 字段说明

| 字段 | 默认值 | 说明 |
| --- | --- | --- |
| `server.host` / `server.port` | `127.0.0.1` / `8001` | 网关监听地址 |
| `server.api_key` | `null` | 设置后启用 Bearer 鉴权 |
| `models[].name` | — | 本系统范围内的模型配置/展示名（用于选择和展示） |
| `models[].model` | — | 传给上游/云端 API 的真实模型标识（请求体 `model` 字段） |
| `default_model` | 第一个模型 | 默认模型名 |
| `agent.max_turns` | `50` | 单次 run 最大模型调用轮数 |
| `agent.plan_mode` | `false` | 启用 todo 工具 |
| `tools.shell_enabled` | `false` | 是否开放 shell 工具 |
| `tools.approval_mode` | `auto` | `auto` 自动允许非危险命令、`always` 需要审批、`never` 直接拒绝 |
| `tools.tool_permissions` | `[]` | 逐工具（或 `*`）策略：`allow` / `ask` / `deny` |
| `subagents.inherit_context` | `true` | 子智能体继承父会话最近上下文的隔离副本 |
| `acp.agents` | `[]` | 额外本地 ACP CLI 定义，配合发现与代理型 Agent |
| `sandbox.root` | `.mortenx/workspace` | 文件工具工作区根 |
| `memory.enabled` | `true` | 启用文件记忆 |
| `skills.dirs` | `["skills"]` | SKILL.md 搜索目录 |
| `storage.path` | `.mortenx/mortenx.db` | SQLite 数据库路径 |
| `config_version` | `1` | 配置版本，用于兼容性检查 |

## GitHub MCP 配置示例

`mcp.servers` 配置 MCP stdio 服务（详见 `docs/roadmap/25-github-mcp-setup.md`）：

```yaml
mcp:
  servers:
    - name: "github"
      command: "/Users/<user>/.local/bin/github-mcp-server"
      args: ["stdio", "--log-file", "/Users/<user>/.local/share/mortenx/github-mcp.log"]
      env:
        GITHUB_PERSONAL_ACCESS_TOKEN: "$GITHUB_PERSONAL_ACCESS_TOKEN"
      enabled: true
```

- `command` 为 GitHub MCP Server 可执行文件绝对路径（`github/github-mcp-server` 发行版）
- `env.GITHUB_PERSONAL_ACCESS_TOKEN` 为 fine-grained PAT；建议用环境变量注入，
  或仅写入本地被 gitignore 的 `config.yaml`
- 工具会以 `mcp__github__<tool>` 名称注册到 Agent
