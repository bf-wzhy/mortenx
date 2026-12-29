# 功能 29：线程导出 API（JSON / Markdown）

## 用户建议

希望把一段有价值的对话保存下来或发给同事，而不是只看到零散的运行结果；最好能导出为
Markdown 方便阅读，也能导出 JSON 供脚本处理。

## 实现

- `mortenx-runtime::export` 新增共享导出模块：
  - `visible_messages`：读取线程最新 checkpoint 中的消息并过滤隐藏消息。
  - `build_thread_export`：生成 `{export_version, exported_at, thread, checkpoint, messages,
    message_count, runs}` 结构化数据。
  - `render_markdown`：渲染带标题、时间与角色分节的 Markdown 转录，包含 assistant 的
    tool_calls 参数代码块。
  - `export_thread_markdown`：组合导出与渲染。
- Gateway 新增 `GET /api/threads/{id}/export?format=json|markdown`：
  - 默认 `json`，返回 `application/json`；
  - `markdown` / `md` 返回 `text/markdown; charset=utf-8` 并带附件 `Content-Disposition`；
  - 不支持的格式返回 422，未知线程返回 404；沿用既有鉴权/CORS/Trace 中间件。
- 文档更新 `docs/API.md`。

## 测试

- `mortenx-runtime::export::tests::export_includes_messages_and_renders_markdown`
- `mortenx-gateway/tests/api.rs::thread_export_json_and_markdown`
