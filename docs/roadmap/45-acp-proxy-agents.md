# 功能 45：ACP 本地 Agent CLI 发现与代理型 Agent

## 实现

- `mortenx-harness::acp`：
  - JSON-RPC 2.0 stdio ACP 客户端：`initialize` / `session/new` / `session/prompt` / `session/cancel`；
    收集 `session/update` 增量文本，自动处理 `session/request_permission`。
  - `discover_acp_candidates` 扫描配置与已知 CLI（claude-code-acp、codex-acp、gemini、qwen、opencode、goose）；
    `discover_and_probe_acp` 通过 initialize 握手验证可用性并返回 agentInfo / 协议版本。
  - `prompt_acp_agent` 可直接拉起本地 ACP CLI 完成一次会话调用。
- 配置与代理型 Agent：
  - `config.acp` 支持自定义本地 ACP CLI 命令、参数与环境变量。
  - 代理 Agent 使用 `kind="proxy"` 且 `config={"protocol":"acp","command":...,"args":[...],"env":{...}}`。
  - `RunManager` 识别 ACP 代理 Agent：`configurable.agent_id` 指定代理时，
    直接通过 ACP 协议执行并流式回写 message.delta / assistant 消息 / checkpoint。
- Gateway 与桌面端：
  - `GET/POST /api/agents`、`/api/agents/{id}`、`GET /api/agents/discover-acp`、`POST /api/agents/{id}/prompt`。
  - 桌面端 Agents 视图新增“发现本地 ACP CLI”，可一键添加为代理型 Agent；
    选择该 Agent 发起对话即通过 ACP 调用本地 CLI。

## 测试

- `mortenx-harness::acp::tests::acp_client_connects_prompts_and_handles_permission_request`
- `mortenx-harness::acp::tests::acp_discovery_probes_configured_executable`
- `mortenx-runtime::manager::tests::acp_proxy_agent_run_invokes_local_cli`
