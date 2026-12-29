# 功能 14：端到端验证与发布文档

## 目标

在全部功能点实现后补齐发布级文档、配置示例与统一验证，确保仓库可重复构建、
测试与运行，并明确记录与 deer-flow 的差异。

## 交付内容

- 根目录 `config.example.yaml`：完整字段示例（mock + OpenAI-compatible 模型、shell 关闭、
  MCP 注释示例、存储/记忆/技能/沙箱/调度/项目配置）
- 更新 `README.md`：快速开始、Crate 结构、CLI/网关用法、安全默认、已知差异
- 更新 `docs/FEATURE_MAP.md`：全部功能状态（✅/🟡/⬜）与差异说明
- 更新 `docs/API.md`：与实现一致的请求/响应、SSE 帧、资源 API、LangGraph 别名、错误码
- Clippy 清理：派生 Default、无多余 `let`、`too_many_arguments` 标注，
  `cargo clippy --workspace --all-targets -- -D warnings` 零告警
- 移除未使用依赖（sha2/hex/tokio-stream/anyhow），workspace 依赖更精简

## 验证

在 `~/Projects/mortenx` 下执行：

```bash
mise install
mise exec -- cargo test --workspace
mise exec -- cargo clippy --workspace --all-targets -- -D warnings
mise exec -- cargo build --workspace
cargo run -p mortenx-cli -- init
cargo run -p mortenx-cli -- doctor
cargo run -p mortenx-cli -- run "hello"
```

测试统计（约 100+ 用例，全部通过）：

| 层 | 测试位置 | 数量 |
| --- | --- | --- |
| core 单元测试 | `crates/mortenx-core` | 5 |
| llm 单元测试（含本地 axum 假 OpenAI 服务） | `crates/mortenx-llm` | 11 |
| harness 单元测试（沙箱/工具/agent/中间件/compaction/skills/memory/subagent/MCP） | `crates/mortenx-harness` | 53 |
| runtime 单元测试（store + manager 全链路） | `crates/mortenx-runtime` | 14 |
| gateway 单元测试（health/auth/CORS） | `crates/mortenx-gateway` | 3 |
| gateway API 集成测试（线程/运行/SSE/错误） | `crates/mortenx-gateway/tests/api.rs` | 6 |
| gateway 资源集成测试（上传/产物/技能/记忆/项目/任务） | `crates/mortenx-gateway/tests/resources.rs` | 6 |
| CLI 集成测试（init/doctor/run/chat/threads/skills/serve） | `crates/mortenx-cli/tests/cli.rs` | 4 |

## 端到端覆盖的关键路径

1. Mock/OpenAI-compatible 模型调用 → 工具调用（write_file 落盘）→ 最终回答
2. 技能/记忆上下文注入到 system prompt
3. 子智能体 `task` 工具执行并写共享工作区
4. MCP stdio 握手、工具发现、注册表调用
5. 上下文压缩事件与标题事件
6. SQLite 线程/运行/事件（线程级单调 seq）/检查点/项目/文档/任务
7. RunManager 后台执行、取消、幂等、多任务策略、SSE 回放与实时流
8. Gateway 鉴权/CORS/Trace、线程 CRUD、运行 wait/stream/cancel、LangGraph 别名
9. 上传（JSON+multipart）/产物读取下载/技能/记忆/项目回收站/定时任务触发
10. CLI 初始化、体检、一次性运行、REPL、线程/技能管理、启动服务健康检查

## 后续可扩展方向

- Provider：Anthropic/Gemini 原生、流式 token 增量、fallback 链、RPM/TPM 限流、
  prompt caching
- 运行时：PostgreSQL/Redis 后端、重启恢复、checkpoint 分支与 regenerate/edit、
  goal 续跑、运行中追加输入
- 平台：完整 PAT/多用户、插件系统、知识库检索、项目内容寻址文档库、cron 调度器
- 工具：更多内置工具（present_files、view_image、后台任务）、远程沙箱提供者
- 可观测性：结构化 JSON 日志、OpenTelemetry trace、运行指标
