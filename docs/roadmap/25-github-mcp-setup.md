# 配置：GitHub MCP Server 接入

## 目标

在 `config.yaml`（本地、已被 `.gitignore` 忽略）中接入官方 GitHub MCP Server，
使桌面端 / CLI 运行时通过 mortenx 的 stdio MCP 客户端自动获得 GitHub 工具。

## 安装

- 官方发行版：`github/github-mcp-server` v2.4.2（Darwin arm64）
- 安装路径：`~/.local/bin/github-mcp-server`
- 校验：下载 `github-mcp-server_2.4.2_checksums.txt` 中
  `github-mcp-server_Darwin_arm64.tar.gz` 的 SHA-256 与应用安装包一致

## 配置（`config.yaml`）

```yaml
mcp:
  servers:
    - name: "github"
      command: "/Users/wzy/.local/bin/github-mcp-server"
      args: ["stdio", "--log-file", "/Users/wzy/.local/share/mortenx/github-mcp.log"]
      env:
        GITHUB_PERSONAL_ACCESS_TOKEN: "<fine-grained PAT>"
      enabled: true
```

说明：

- `mortenx-harness::mcp` 目前支持 **stdio** MCP 传输，因此使用官方二进制
  `github-mcp-server stdio`（而非远程 HTTP MCP 或 Docker）
- 工具暴露名为 `mcp__github__<tool>`（如 `mcp__github__get_me`、
  `mcp__github__create_issue` 等），由 `Agent::register_mcp_servers` 在每次
  run 开始时连接并注册
- 使用 `--log-file` 将服务端日志写入本地文件，减少终端输出
- **Token 安全**：`config.yaml` 已被 `.gitignore` 忽略，不要把包含 PAT 的配置提交到 Git；
  若 PAT 曾在聊天/公开渠道暴露，建议在 GitHub Settings → Developer settings →
  Personal access tokens 中吊销并重新生成

## 验证记录

- 直接使用 stdio JSON-RPC 测试：`initialize` 成功（协议版本 `2024-11-05`），
  `tools/list` 返回 **48** 个工具，`get_me` 返回当前账号 `bf-wzhy`
- 使用 `mortenx-cli run "hello mcp verification" --model mock` 走完整 `RunManager`
  链路：确认运行事件 `custom.mcp` 中注册了 48 个 `mcp__github__*` 工具
- `mortenx-cli doctor` 配置校验通过

## 使用

重启桌面端后发送任意消息即可触发 MCP 连接。Agent 在工具调用中可直接使用 GitHub 工具，
例如：

- `mcp__github__get_me` 查询当前 GitHub 账号
- `mcp__github__list_issues` / `mcp__github__create_issue`
- `mcp__github__search_repositories` / `mcp__github__get_file_contents`

（具体工具集由 `github-mcp-server` 默认 toolsets 决定，可用 `--toolsets` /
`--tools` / `--read-only` 参数进一步收紧权限。）
