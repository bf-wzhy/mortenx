# 功能 44：工具权限控制与对话暂停 / 审批 / 恢复

## 实现

- 工具权限策略：
  - `tools.tool_permissions` 支持逐工具（或 `*`）配置 `allow` / `ask` / `deny`，优先于 `approval_mode` 默认策略。
  - `ApprovalMiddleware` 在每次工具调用前统一检查权限、循环检测与审批规则。
  - 策略为始终询问（Always / ask）时中断等待审批框确认；始终允许（Auto / allow）直接执行；
    始终拒绝（Never / deny）通过 `ToolDecision::Stop` 终止本次 run，写回 `stop_reason=tool_call_policy_denied` 并在桌面端提示“工具调用被策略拒绝”。
- 运行时审批与暂停：
  - `RunControl` 实现协作式 `RunGate` 暂停门；Agent 在模型轮次和工具批次前等待恢复。
  - `RunManager` 维护待审批表与等待者通道；审批请求通过 SSE `approval_request` 推送，
    审批结果通过 `approval_resolved` 推送；`approve_all_approvals` 一次性批准当前待审批并开启本 run 自动授权。
  - 运行事件：`run_paused` / `run_resumed` / `approval_request` / `approval_resolved`。
- Gateway API：
  - `POST /api/threads/{id}/runs/{run_id}/pause` / `resume`
  - `GET /api/threads/{id}/runs/{run_id}/approvals`
  - `POST /api/approvals/{approval_id}/resolve` `{approved: bool}`
  - `POST /api/threads/{id}/runs/{run_id}/approvals/approve-all`
- 桌面端：
  - 运行中显示暂停/恢复按钮；待审批工具调用显示在输入框上方，可逐条授权/拒绝或一键授权全部。

## 测试

- `mortenx-harness::middleware::tests::tool_permission_rules_control_allow_ask_deny`
- `mortenx-runtime::approval::tests::pause_gate_waits_until_resumed_or_cancelled`
- `mortenx-runtime::manager::tests::manual_tool_approval_and_approve_all_flow`
- `mortenx-runtime::manager::tests::pause_and_resume_run_between_model_and_tools`
- `mortenx-runtime::manager::tests::shell_tool_policy_always_allowed_ask_and_deny_stops_run`
