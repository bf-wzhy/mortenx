# 功能 10：Gateway 基础、健康检查与模型 API（mortenx-gateway）

## 目标

搭建 axum 服务骨架，对齐 deer-flow Gateway 的基础运行面：配置注入、访问日志、CORS、
可选 Bearer 鉴权、健康检查、模型列表与平台元信息。

## 交付内容

- **`AppState`**（`state.rs`）
  - 由 `RunManager` 派生：`config`、`paths`、`skill_store`、`memory_store`
  - 认证密钥集合：`server.api_key`、`MORTENX_API_KEY`、`auth.api_keys[].key`
  - `auth_enabled()` / `is_valid_api_key()`
- **中间件栈**（`lib.rs` 的 `build_router`）
  - `trace_middleware`：复用或生成 `X-Trace-Id` 并写入响应头
  - `auth_middleware`：配置了任意 API Key 后，除 `/health`、`/api/health` 外
    所有请求需要 `Authorization: Bearer <key>`，失败返回 401 JSON
  - `CorsLayer`：按 `server.cors_origins` 配置（空或 `*` 允许任意源），允许全部方法/头，
    暴露 `Content-Location` 与 `X-Trace-Id`
  - `TraceLayer` 请求日志
- **错误处理**（`error.rs`）：`ApiError` 将 `MortenxError` 映射为 HTTP 状态码 +
  `{"detail": "..."}`；提供 `json_body` 反序列化辅助
- **路由**
  - `GET /`：服务名称/版本/模型数
  - `GET /health`、`GET /api/health`：`{"status":"ok","version":...,"models":n,"storage":"sqlite"}`
  - `GET /api/models`：模型列表（名称、显示名、provider、model、能力、是否默认）
  - `GET /api/models/{name}`：模型详情（含 API Key 是否配置，不泄露密钥）
  - `GET /api/info`：默认模型、agent、工具/沙箱/存储摘要
  - `GET /api/features`：已启用功能列表
  - 未知路由返回 404 JSON
- **`build_state(config, project_root)`** 与 **`serve(state)`**（绑定监听 + Ctrl-C 优雅退出）

## 测试

- `/health` 返回 status/models 与 `X-Trace-Id`
- `/api/models` 列表与 `default` 标记；`/` 与未知路由
- Bearer 鉴权：健康检查公开、缺 key/错 key 401、正确 key 200
- CORS 预检请求返回允许源

## 与 deer-flow 的差异

- 未实现浏览器会话 Cookie / PAT 管理 / CSRF / 多用户 RBAC，仅提供静态 API Key。
- 未实现 `/api/langgraph` 统一反代路径重写（通过路由别名直接注册，见功能 11）。
