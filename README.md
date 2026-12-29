# mortenx

`mortenx` 是 [deer-flow](https://github.com/bytedance/deer-flow) 的 Rust 重写版本：
一套可嵌入的 **agent harness SDK** + 一个内置的 **agent 平台应用（Gateway + CLI）**。

项目使用 [mise](https://mise.jdx.dev/) 管理 Rust 工具链，使用 Git 管理版本；
每个基本功能点对应一次独立提交，提交中同时包含源码与该功能的文档。

## 快速开始

```bash
cd ~/Projects/mortenx
mise install          # 安装 mise.toml 中固定的 Rust 工具链
mise exec -- cargo build --workspace
mise exec -- cargo test --workspace
mise exec -- cargo run -p mortenx-cli -- --help
```

启动网关：

```bash
mise exec -- cargo run -p mortenx-cli -- init
mise exec -- cargo run -p mortenx-cli -- serve
# 默认监听 http://127.0.0.1:8001
```

发送一次对话运行：

```bash
mise exec -- cargo run -p mortenx-cli -- chat "你好，介绍一下你自己"
```

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/PLAN.md](docs/PLAN.md) | 重写规划、里程碑、提交计划与验收标准 |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | 整体架构与 crate 划分 |
| [docs/FEATURE_MAP.md](docs/FEATURE_MAP.md) | deer-flow → mortenx 功能对照矩阵 |
| [docs/CONFIG.md](docs/CONFIG.md) | `config.yaml` 配置参考 |
| [docs/API.md](docs/API.md) | Gateway HTTP / SSE API 参考 |
| [docs/FEATURES/](docs/features/) | 每个功能点的实现说明 |

## 设计原则

- **工具链可复现**：mise 固定工具链，Cargo.lock 固定依赖。
- **模块化**：SDK、模型、工具沙箱、运行时、网关、CLI 拆分为独立 crate。
- **可测试**：模型提供者抽象支持 Mock，核心逻辑不依赖外部服务即可测试。
- **安全默认**：文件/Shell 工具限制在工作区沙箱内，危险工具需显式开启或审批。
- **渐进式对齐**：优先覆盖 deer-flow 的核心 agent 链路与平台 API，差异显式记录在功能矩阵中。

## 许可证

MIT
