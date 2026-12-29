# mortenx

`mortenx` 是 [deer-flow](https://github.com/bytedance/deer-flow) 的 Rust 重写版本：
一套可嵌入的 **agent harness SDK** + 一个内置的 **agent 平台应用（Gateway + CLI）**。

- 工具链由 [mise](https://mise.jdx.dev/) 管理（`mise.toml` 固定 Rust stable）
- 版本由 Git 管理；每个基本功能点对应一次独立提交（源码 + 测试 + `docs/features/*.md`）
- 使用 Mock 模型即可离线运行完整链路（工具调用、子智能体、SQLite 检查点、SSE、网关）

## 快速开始

```bash
cd ~/Projects/mortenx
mise install                      # 安装 mise.toml 中的 Rust 工具链
mise exec -- cargo test --workspace
mise exec -- cargo clippy --workspace --all-targets -- -D warnings
mise exec -- cargo build --workspace
```

使用 CLI（默认 mock 离线模型）：

```bash
mise exec -- cargo run -p mortenx-cli -- init      # 生成 config.yaml + skills/
mise exec -- cargo run -p mortenx-cli -- doctor    # 环境体检
mise exec -- cargo run -p mortenx-cli -- run "你好，介绍一下你自己"
mise exec -- cargo run -p mortenx-cli -- chat      # 交互式对话（/new /threads /exit）
mise exec -- cargo run -p mortenx-cli -- serve     # 启动网关 http://127.0.0.1:8001
```

网关示例：

```bash
curl -s http://127.0.0.1:8001/health
curl -s http://127.0.0.1:8001/api/models

# 无状态等待运行
curl -s -X POST http://127.0.0.1:8001/api/runs/wait \
  -H 'Content-Type: application/json' \
  -d '{"input":"hello"}'

# SSE 流式运行
curl -N -X POST http://127.0.0.1:8001/api/threads/<thread_id>/runs/stream \
  -H 'Content-Type: application/json' \
  -d '{"input":"hello"}'
```

接入真实模型：复制 `config.example.yaml` 为 `config.yaml`，配置 OpenAI-compatible
模型（`provider: openai`、`base_url`、`api_key: "$DEEPSEEK_API_KEY"` 等）并设置
`default_model` 或运行请求中的 `config.configurable.model_name`。

## Crate 结构

| Crate | 职责 |
| --- | --- |
| `mortenx-core` | 领域类型（Message/ToolCall/RunEvent/RunStatus/Goal/Todo）、配置加载与环境变量展开、统一错误 |
| `mortenx-llm` | `ModelProvider` trait、OpenAI-compatible 客户端（重试/超时）、MockProvider、工厂 |
| `mortenx-harness` | 工作区沙箱、文件与 shell 工具、工具注册表、Agent 循环与中间件、Skills、Memory、上下文压缩、审批、Todo、子智能体、MCP stdio 客户端 |
| `mortenx-runtime` | SQLite 持久化（线程/运行/事件/检查点/项目/文档/上传/任务）、RunManager、取消、幂等、多任务策略、SSE 流与事件回放 |
| `mortenx-gateway` | axum HTTP/SSE 服务：鉴权/CORS/Trace、健康与模型、线程/运行、上传/产物、技能/记忆、项目/回收站、定时任务、LangGraph 别名 |
| `mortenx-cli` | `mortenx` 二进制：init/doctor/serve/run/chat/threads/skills |

依赖方向：`core ← llm/harness/runtime ← gateway ← cli`。

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/PLAN.md](docs/PLAN.md) | 重写规划、里程碑、提交计划与验收标准 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 整体架构、数据流、持久化表结构与安全模型 |
| [docs/FEATURE_MAP.md](docs/FEATURE_MAP.md) | deer-flow → mortenx 功能对照矩阵（含差异与未实现项） |
| [docs/CONFIG.md](docs/CONFIG.md) | `config.yaml` 配置参考 |
| [docs/API.md](docs/API.md) | Gateway HTTP / SSE API 参考 |
| [docs/features/](docs/features/) | 14 个功能点的实现说明与测试清单 |

## 安全默认

- 网关默认监听 `127.0.0.1:8001`；配置 `server.api_key` / `MORTENX_API_KEY` 后
  `/api/*` 需 `Authorization: Bearer`，`/health` 保持公开。
- 文件工具与 shell 工作目录被限制在线程工作区，拒绝绝对路径、`..` 与符号链接逃逸。
- Shell 默认关闭；支持 `shell_allowlist`、超时、取消与 glob 审批规则。
- 工具输出按字节上限截断（UTF-8 安全）；上传文件名净化并限制请求体大小。

## 已知差异（非目标或部分实现）

详见 [docs/FEATURE_MAP.md](docs/FEATURE_MAP.md)：未包含前端 UI、IM 渠道、云沙箱、
向量知识库、PostgreSQL/Redis 多进程运行时与完整企业鉴权；子智能体为单层、
MCP 仅 stdio、SSE 发送完整消息而非 token 增量、定时任务仅 CRUD + 手动触发。

## 许可证

MIT（见 [LICENSE](LICENSE)）。设计灵感来自 deer-flow（MIT）。
