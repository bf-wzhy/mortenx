# 修复：模型配置 `name` 与上游 `model` 字段分离

## 问题

`models[].name` 在 deer-flow/mortenx 中应表示**本系统范围内的模型配置/展示名称**，
用于：

- `default_model` 与请求 `config.configurable.model_name` 的配置选择
- `/api/models` 返回的本地模型列表
- 运行记录的 `model_name`、事件与日志展示

而真正传给云端/上游模型 API 的模型标识应来自配置的 `models[].model` 字段
（OpenAI-compatible 请求体中的 `"model"`）。

修复前存在两个缺陷：

1. `AgentSettings::from_config` 把 `models[].name` 赋给了 `model_name`，导致
   `ChatRequest.model` 以及 OpenAI 请求体里的 `"model"` 发送的是本地配置名
   （例如 `name: "deepseek"` 会发送 `"model": "deepseek"`，而不是配置的
   `"deepseek-chat"`）。
2. `OpenAiProvider::build_body` 直接使用 `request.model`，没有用 provider 自身
   配置的 `model` 字段兜底，因此即使调用方传入的是本地名称也会同步到云端请求。

## 修复内容

- **`mortenx-harness`（`AgentSettings`）**
  - 新增 `model_config_name: String` 保存本地 `models[].name`
  - `model_name` 改为保存上游 `models[].model`（`ChatRequest.model` 使用它）
  - `from_config` 通过解析 `config.model(model_name)` 同时填充两者
  - `SubagentRunner` 构造的 `AgentSettings` 同步补齐字段
- **`mortenx-llm`（`OpenAiProvider`）**
  - `build_body` 请求体 `"model"` 固定使用 `self.model`（来自 `ModelConfig.model`），
    不再信任可能携带本地配置名的 `request.model`
- **`mortenx-runtime`（`RunManager`）**
  - 运行记录仍保存本地配置名 `model_name`（通过 `configurable.model_name` 选择）
  - 运行上下文 `ctx.model_name` 使用 `agent.settings.model_name`（上游 wire model）
- **`/api/models`** 行为保持：同时返回本地 `name` 与上游 `model`，不泄露 `api_key`

## 回归测试

| 层 | 测试 | 断言 |
| --- | --- | --- |
| `mortenx-llm` | `openai::tests::build_body_uses_configured_model_field_not_local_name` | 配置 `name=local-display-name`、`model=cloud-wire-model`，即使 `ChatRequest.model=local-display-name`，请求体 `model` 仍为 `cloud-wire-model` |
| `mortenx-harness` | `agent::tests::from_config_uses_wire_model_not_local_name` | `AgentSettings.model_config_name=local-display-name`、`model_name=cloud-wire-model-v1`；MockProvider 记录的请求 `model` 为上游值 |
| `mortenx-runtime` | `manager::tests::config_name_is_local_and_model_field_is_sent_upstream` | 运行记录 `model_name=local-alias`；provider 工厂收到完整 `ModelConfig{name, model}`；上游请求 `model=upstream-model-42` |

## 验证

```bash
mise exec -- cargo test --workspace
mise exec -- cargo clippy --workspace --all-targets -- -D warnings
```

全部测试通过，clippy 零告警。文档同步更新：`docs/CONFIG.md`、
`config.example.yaml`、`docs/API.md`、`docs/features/02-llm.md`、`docs/PLAN.md`、
`docs/features/14-release.md`。
