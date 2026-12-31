# 功能 43：用户系统（注册 / 登录 / 本地免密缓存）

## 实现

- `mortenx-runtime::users`：
  - `UserRecord` / `UserInfo` / `AuthResponse`；用户名与邮箱规范化校验、密码加盐多轮 SHA-256 哈希。
  - `UserRepository` 异步 trait 作为数据库边界，Gateway/Desktop 仅依赖 trait；
    `SqliteStore` 提供 SQLite 实现（`users` / `user_sessions` 表），后续可替换其他数据库实现。
  - `UserService`：`register` / `login` / `authenticate` / `require_auth` / `logout`，
    会话 token 随机生成，数据库仅存 SHA-256 摘要，默认 30 天过期。
- Gateway API：
  - `POST /api/auth/register`、`POST /api/auth/login`
  - `GET /api/auth/me`（Bearer token）
  - `POST /api/auth/logout`
- 桌面端：
  - 侧边栏 Management → Account 视图，支持登录/注册切换、退出登录。
  - 登录成功后 token 写入 `.mortenx/session.json`，下次启动 worker 自动校验并恢复登录态；失效自动清理。

## 测试

- `mortenx-runtime::users::service_tests::register_login_authenticate_logout_flow`
- `mortenx-gateway::tests::auth_flow_and_agent_crud_endpoints`
- `mortenx-desktop::bridge::tests::bridge_auth_register_login_cached_session_and_logout`
