use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use mortenx_core::config::{LoopDetectionConfig, SummarizationConfig, TokenBudgetConfig};
use mortenx_core::{Message, MortenxError, Result, TodoItem, ToolCall, ToolResult, Usage};
use mortenx_llm::ModelResponse;
use parking_lot::Mutex;
use serde_json::{json, Value};

use crate::events::EventSink;
use crate::tools::{truncate_bytes, ApprovalCallback};

/// Per-run mutable context shared across middlewares and the agent loop.
pub struct RunContext {
    pub thread_id: String,
    pub run_id: String,
    pub model_name: String,
    pub thinking: bool,
    pub plan_mode: bool,
    pub max_turns: u32,
    pub turn: u32,
    pub total_usage: Usage,
    pub system_prompt: String,
    pub title: Option<String>,
    pub stop_requested: Option<String>,
    pub stop_reason: Option<String>,
    pub recent_tool_calls: VecDeque<String>,
    pub metadata: serde_json::Map<String, Value>,
    pub sink: Arc<dyn EventSink>,
    pub cancel: tokio_util::sync::CancellationToken,
    pub loop_detection: LoopDetectionConfig,
    pub token_budget: TokenBudgetConfig,
    pub tool_output_max_bytes: usize,
    pub budget_warning_sent: bool,
    pub workspace_root: Option<PathBuf>,
    pub dynamic_sections: Vec<String>,
    pub approver: Option<Arc<dyn ApprovalCallback>>,
    pub gate: Option<Arc<dyn RunGate>>,
    pub todo: Arc<Mutex<Vec<TodoItem>>>,
    pub last_user_query: Option<String>,
}

impl RunContext {
    pub fn new(thread_id: impl Into<String>, run_id: impl Into<String>) -> Self {
        Self {
            thread_id: thread_id.into(),
            run_id: run_id.into(),
            model_name: String::new(),
            thinking: false,
            plan_mode: false,
            max_turns: 0,
            turn: 0,
            total_usage: Usage::default(),
            system_prompt: String::new(),
            title: None,
            stop_requested: None,
            stop_reason: None,
            recent_tool_calls: VecDeque::new(),
            metadata: Default::default(),
            sink: Arc::new(crate::events::NoopSink),
            cancel: tokio_util::sync::CancellationToken::new(),
            loop_detection: LoopDetectionConfig::default(),
            token_budget: TokenBudgetConfig::default(),
            tool_output_max_bytes: 16384,
            budget_warning_sent: false,
            workspace_root: None,
            dynamic_sections: Vec::new(),
            approver: None,
            gate: None,
            todo: Arc::new(Mutex::new(Vec::new())),
            last_user_query: None,
        }
    }

    pub fn emit(&self, event: crate::events::AgentEvent) {
        self.sink.emit(event);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

/// Cooperative run gate used for pause / resume checkpoints.
#[async_trait]
pub trait RunGate: Send + Sync {
    /// Wait until the run may proceed; returns Cancelled if the run was stopped.
    async fn checkpoint(&self) -> Result<()>;
}

/// Decision returned by `before_tool` middleware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolDecision {
    Allow,
    Deny(String),
    /// Policy hard stop: abort the whole run instead of feeding an error back to the model.
    Stop(String),
}

/// Middleware hooks around model and tool execution.
#[async_trait]
pub trait Middleware: Send + Sync {
    fn name(&self) -> &str;

    async fn before_model(
        &self,
        _ctx: &mut RunContext,
        _messages: &mut Vec<Message>,
    ) -> Result<()> {
        Ok(())
    }

    async fn after_model(
        &self,
        _ctx: &mut RunContext,
        _response: &mut ModelResponse,
    ) -> Result<()> {
        Ok(())
    }

    async fn before_tool(&self, _ctx: &mut RunContext, _call: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }

    async fn after_tool(&self, _ctx: &mut RunContext, _result: &mut ToolResult) {}

    async fn after_run(&self, _ctx: &mut RunContext) {}
}

/// Detects repeated identical tool calls within a sliding window.
pub struct LoopDetectionMiddleware {
    pub max_repeats: u32,
    pub window: usize,
}

impl LoopDetectionMiddleware {
    pub fn new(config: &LoopDetectionConfig) -> Self {
        Self {
            max_repeats: config.max_repeated_calls.max(1),
            window: config.window.max(1),
        }
    }

    pub fn signature(call: &ToolCall) -> String {
        format!("{}:{}", call.name, canonical_json(&call.arguments))
    }
}

pub fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", k, canonical_json(&map[*k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(arr) => format!(
            "[{}]",
            arr.iter().map(canonical_json).collect::<Vec<_>>().join(",")
        ),
        other => other.to_string(),
    }
}

#[async_trait]
impl Middleware for LoopDetectionMiddleware {
    fn name(&self) -> &str {
        "loop_detection"
    }

    async fn before_tool(&self, ctx: &mut RunContext, call: &ToolCall) -> Result<ToolDecision> {
        if !ctx.loop_detection.enabled {
            return Ok(ToolDecision::Allow);
        }
        let sig = Self::signature(call);
        let count = ctx
            .recent_tool_calls
            .iter()
            .rev()
            .take(ctx.loop_detection.window.max(1))
            .filter(|s| *s == &sig)
            .count() as u32;
        if count >= self.max_repeats {
            return Ok(ToolDecision::Deny(format!(
                "loop detected: tool `{}` called with identical arguments {} times; try a different approach",
                call.name,
                count + 1
            )));
        }
        Ok(ToolDecision::Allow)
    }
}

/// Record tool call signatures after execution (separate from before_tool deny).
pub struct ToolCallRecorder;

#[async_trait]
impl Middleware for ToolCallRecorder {
    fn name(&self) -> &str {
        "tool_call_recorder"
    }

    async fn before_tool(&self, ctx: &mut RunContext, call: &ToolCall) -> Result<ToolDecision> {
        let sig = LoopDetectionMiddleware::signature(call);
        ctx.recent_tool_calls.push_back(sig);
        let window = ctx.loop_detection.window.max(1) * 4;
        while ctx.recent_tool_calls.len() > window.max(64) {
            ctx.recent_tool_calls.pop_front();
        }
        Ok(ToolDecision::Allow)
    }
}

/// Truncates oversized tool results before they are fed back to the model.
pub struct ToolOutputBudgetMiddleware {
    pub max_bytes: usize,
}

#[async_trait]
impl Middleware for ToolOutputBudgetMiddleware {
    fn name(&self) -> &str {
        "tool_output_budget"
    }

    async fn after_tool(&self, _ctx: &mut RunContext, result: &mut ToolResult) {
        result.content = truncate_bytes(&result.content, self.max_bytes);
    }
}

/// Emits a custom `tool_error` event when tool execution fails.
pub struct ToolErrorHandlingMiddleware;

#[async_trait]
impl Middleware for ToolErrorHandlingMiddleware {
    fn name(&self) -> &str {
        "tool_error_handling"
    }

    async fn after_tool(&self, ctx: &mut RunContext, result: &mut ToolResult) {
        if result.is_error {
            ctx.emit(crate::events::AgentEvent::Custom {
                name: "tool_error".into(),
                data: json!({
                    "tool": result.name,
                    "tool_call_id": result.tool_call_id,
                    "error": result.content,
                }),
            });
        }
    }
}

/// Emits token usage custom events and tracks cumulative usage.
pub struct TokenUsageMiddleware;

#[async_trait]
impl Middleware for TokenUsageMiddleware {
    fn name(&self) -> &str {
        "token_usage"
    }

    async fn after_model(&self, ctx: &mut RunContext, response: &mut ModelResponse) -> Result<()> {
        ctx.emit(crate::events::AgentEvent::Custom {
            name: "token_usage".into(),
            data: json!({
                "turn": ctx.turn,
                "usage": response.usage,
                "total_usage": ctx.total_usage,
            }),
        });
        Ok(())
    }
}

/// Enforces per-run token budget: warns at threshold and stops at hard stop.
pub struct TokenBudgetMiddleware {
    pub config: TokenBudgetConfig,
}

#[async_trait]
impl Middleware for TokenBudgetMiddleware {
    fn name(&self) -> &str {
        "token_budget"
    }

    async fn before_model(&self, ctx: &mut RunContext, messages: &mut Vec<Message>) -> Result<()> {
        let cfg = &ctx.token_budget;
        if !cfg.enabled {
            return Ok(());
        }
        let used = ctx.total_usage.total();
        let hard = (cfg.max_tokens as f64 * cfg.hard_stop_threshold as f64) as u64;
        let warn = (cfg.max_tokens as f64 * cfg.warn_threshold as f64) as u64;
        if hard > 0 && used >= hard {
            ctx.stop_requested = Some("token_budget_exceeded".into());
            ctx.stop_reason = Some("token_budget_exceeded".into());
            return Ok(());
        }
        if warn > 0 && used >= warn && !ctx.budget_warning_sent {
            ctx.budget_warning_sent = true;
            messages.push(Message::system(format!(
                "Token budget warning: {used} of {} tokens used. Wrap up and produce a final answer soon.",
                cfg.max_tokens
            )));
        }
        Ok(())
    }
}

/// Human-in-the-loop approval middleware: requires approval for dangerous tools or
/// configured approval rules based on `tools.approval_mode`.
pub struct ApprovalMiddleware {
    pub mode: mortenx_core::config::ApprovalMode,
    pub rules: Vec<mortenx_core::config::ApprovalRule>,
    pub tool_permissions: Vec<mortenx_core::config::ToolPermissionRule>,
}

impl ApprovalMiddleware {
    pub fn new(tools: &mortenx_core::config::ToolsConfig) -> Self {
        Self {
            mode: tools.approval_mode,
            rules: tools.approval_rules.clone(),
            tool_permissions: tools.tool_permissions.clone(),
        }
    }

    pub fn permission_for(&self, tool: &str) -> Option<mortenx_core::config::ToolPermissionAction> {
        self.tool_permissions
            .iter()
            .find(|r| r.tool == tool || r.tool == "*")
            .map(|r| r.action)
    }

    pub fn matches_rule(&self, call: &ToolCall) -> bool {
        for rule in &self.rules {
            if rule.tool != call.name && rule.tool != "*" {
                continue;
            }
            let value = call
                .arguments
                .get(&rule.argument_key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            for pattern in &rule.patterns {
                if let Ok(g) = glob::Pattern::new(pattern) {
                    if g.matches(&value) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

#[async_trait]
impl Middleware for ApprovalMiddleware {
    fn name(&self) -> &str {
        "approval"
    }

    async fn before_tool(&self, ctx: &mut RunContext, call: &ToolCall) -> Result<ToolDecision> {
        use mortenx_core::config::{ApprovalMode, ToolPermissionAction};
        let permission = self.permission_for(&call.name);
        match permission {
            Some(ToolPermissionAction::Allow) => return Ok(ToolDecision::Allow),
            Some(ToolPermissionAction::Deny) => {
                return Ok(ToolDecision::Stop(format!(
                    "tool call denied by policy: tool `{}` is blocked by tool permission policy",
                    call.name
                )));
            }
            _ => {}
        }
        let dangerous =
            call.name == "bash" || matches!(call.name.as_str(), "delete_file" | "write_file");
        let needs_approval = match permission {
            Some(ToolPermissionAction::Ask) => true,
            _ => match self.mode {
                ApprovalMode::Always => true,
                ApprovalMode::Never => dangerous || self.matches_rule(call),
                ApprovalMode::Auto => self.matches_rule(call),
            },
        };
        if !needs_approval {
            return Ok(ToolDecision::Allow);
        }
        if self.mode == ApprovalMode::Never && permission != Some(ToolPermissionAction::Ask) {
            return Ok(ToolDecision::Stop(format!(
                "tool call denied by policy: tool `{}` is denied by approval policy (approval_mode=never)",
                call.name
            )));
        }
        match &ctx.approver {
            Some(approver) => {
                let approved = tokio::select! {
                    _ = ctx.cancel.cancelled() => Err(MortenxError::Cancelled(
                        "run cancelled while awaiting approval".into(),
                    )),
                    res = approver.approve(call) => res,
                };
                match approved {
                    Ok(()) => Ok(ToolDecision::Allow),
                    Err(e) => Ok(ToolDecision::Deny(format!("approval denied: {e}"))),
                }
            }
            None => {
                if self.mode == ApprovalMode::Always
                    || permission == Some(ToolPermissionAction::Ask)
                {
                    Ok(ToolDecision::Deny(format!(
                        "tool `{}` requires approval but no approval handler is configured",
                        call.name
                    )))
                } else {
                    Ok(ToolDecision::Allow)
                }
            }
        }
    }
}

/// Compacts old messages when the estimated context exceeds the configured budget.
pub struct SummarizationMiddleware {
    pub config: SummarizationConfig,
}

impl SummarizationMiddleware {
    pub fn new(config: &SummarizationConfig) -> Self {
        Self {
            config: config.clone(),
        }
    }
}

#[async_trait]
impl Middleware for SummarizationMiddleware {
    fn name(&self) -> &str {
        "summarization"
    }

    async fn before_model(&self, ctx: &mut RunContext, messages: &mut Vec<Message>) -> Result<()> {
        let result = crate::compaction::compact_messages(
            messages,
            self.config.max_context_tokens,
            self.config.keep_last_messages,
            self.config.max_summary_chars,
        );
        if result.compacted {
            *messages = result.messages;
            ctx.emit(crate::events::AgentEvent::Custom {
                name: "context_compacted".into(),
                data: json!({
                    "summarized_messages": result.summarized,
                    "estimated_tokens": crate::compaction::total_tokens(messages),
                }),
            });
        }
        Ok(())
    }
}

/// Derives a short conversation title from the first user turn and response.
pub struct TitleMiddleware;

pub fn derive_title(query: &str, response: &str) -> String {
    fn clean(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    let mut q = query.trim().to_string();
    if let Some(rest) = q.strip_prefix('/') {
        // Strip leading slash skill command.
        if let Some(idx) = rest.find(char::is_whitespace) {
            q = rest[idx..].trim().to_string();
        } else {
            q.clear();
        }
    }
    let source = if !q.is_empty() {
        q
    } else {
        response.lines().next().unwrap_or("").to_string()
    };
    let cleaned = clean(&source);
    let title: String = cleaned.chars().take(40).collect();
    let title = title
        .trim_end_matches(['.', '。', ',', '，', ':', '：'])
        .trim()
        .to_string();
    if title.is_empty() {
        "New Conversation".into()
    } else if cleaned.chars().count() > 40 {
        format!("{title}…")
    } else {
        title
    }
}

#[async_trait]
impl Middleware for TitleMiddleware {
    fn name(&self) -> &str {
        "title"
    }

    async fn after_model(&self, ctx: &mut RunContext, response: &mut ModelResponse) -> Result<()> {
        if ctx.title.is_some() || ctx.turn != 1 {
            return Ok(());
        }
        let query = ctx.last_user_query.clone().unwrap_or_default();
        let title = derive_title(&query, &response.message.text());
        ctx.title = Some(title.clone());
        ctx.emit(crate::events::AgentEvent::Custom {
            name: "title".into(),
            data: json!({"title": title}),
        });
        Ok(())
    }
}

/// Ordered middleware chain.
#[derive(Clone, Default)]
pub struct MiddlewareChain {
    items: Vec<Arc<dyn Middleware>>,
}

impl MiddlewareChain {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn default_chain(
        tools_cfg: &mortenx_core::config::ToolsConfig,
        loop_cfg: &LoopDetectionConfig,
    ) -> Self {
        Self::default_chain_with_budget(tools_cfg, loop_cfg, TokenBudgetConfig::default())
    }

    pub fn default_chain_with_budget(
        tools_cfg: &mortenx_core::config::ToolsConfig,
        loop_cfg: &LoopDetectionConfig,
        token_budget: TokenBudgetConfig,
    ) -> Self {
        let mut chain = Self::new();
        chain.push(Arc::new(ApprovalMiddleware::new(tools_cfg)));
        chain.push(Arc::new(LoopDetectionMiddleware::new(loop_cfg)));
        chain.push(Arc::new(ToolCallRecorder));
        chain.push(Arc::new(ToolOutputBudgetMiddleware {
            max_bytes: tools_cfg.max_result_bytes,
        }));
        chain.push(Arc::new(ToolErrorHandlingMiddleware));
        chain.push(Arc::new(TokenUsageMiddleware));
        chain.push(Arc::new(TokenBudgetMiddleware {
            config: token_budget,
        }));
        chain
    }

    pub fn for_config(config: &mortenx_core::AppConfig) -> Self {
        let mut chain = Self::default_chain_with_budget(
            &config.tools,
            &config.loop_detection,
            config.token_budget.clone(),
        );
        if config.summarization.enabled {
            chain.insert_front(Arc::new(SummarizationMiddleware::new(
                &config.summarization,
            )));
        }
        chain.push(Arc::new(TitleMiddleware));
        chain
    }

    pub fn push(&mut self, mw: Arc<dyn Middleware>) {
        self.items.push(mw);
    }

    pub fn insert_front(&mut self, mw: Arc<dyn Middleware>) {
        self.items.insert(0, mw);
    }

    pub fn items(&self) -> &[Arc<dyn Middleware>] {
        &self.items
    }

    pub async fn before_model(
        &self,
        ctx: &mut RunContext,
        messages: &mut Vec<Message>,
    ) -> Result<()> {
        for mw in &self.items {
            mw.before_model(ctx, messages).await?;
        }
        Ok(())
    }

    pub async fn after_model(
        &self,
        ctx: &mut RunContext,
        response: &mut ModelResponse,
    ) -> Result<()> {
        for mw in &self.items {
            mw.after_model(ctx, response).await?;
        }
        Ok(())
    }

    pub async fn before_tool(&self, ctx: &mut RunContext, call: &ToolCall) -> Result<ToolDecision> {
        for mw in &self.items {
            match mw.before_tool(ctx, call).await? {
                ToolDecision::Allow => {}
                deny => return Ok(deny),
            }
        }
        Ok(ToolDecision::Allow)
    }

    pub async fn after_tool(&self, ctx: &mut RunContext, result: &mut ToolResult) {
        for mw in &self.items {
            mw.after_tool(ctx, result).await;
        }
    }

    pub async fn after_run(&self, ctx: &mut RunContext) {
        for mw in &self.items {
            mw.after_run(ctx).await;
        }
    }
}

/// Cancellation token helper shared by runtime and agent.
pub fn cancelled_error() -> MortenxError {
    MortenxError::Cancelled("run cancelled".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mortenx_core::config::{ApprovalMode, LoopDetectionConfig, ToolsConfig};
    use mortenx_core::ToolResult;
    use serde_json::json;

    #[tokio::test]
    async fn loop_detection_denies_repeats() {
        let cfg = LoopDetectionConfig {
            enabled: true,
            max_repeated_calls: 2,
            window: 10,
        };
        let mw = LoopDetectionMiddleware::new(&cfg);
        let mut ctx = RunContext::new("t", "r");
        let call = ToolCall::new("1", "read_file", json!({"path":"a.txt"}));
        for _ in 0..2 {
            assert_eq!(
                mw.before_tool(&mut ctx, &call).await.unwrap(),
                ToolDecision::Allow
            );
            ToolCallRecorder.before_tool(&mut ctx, &call).await.unwrap();
        }
        assert!(matches!(
            mw.before_tool(&mut ctx, &call).await.unwrap(),
            ToolDecision::Deny(_)
        ));
        // Different args are fine.
        let other = ToolCall::new("2", "read_file", json!({"path":"b.txt"}));
        assert_eq!(
            mw.before_tool(&mut ctx, &other).await.unwrap(),
            ToolDecision::Allow
        );
    }

    #[tokio::test]
    async fn tool_output_budget_truncates() {
        let mw = ToolOutputBudgetMiddleware { max_bytes: 8 };
        let mut ctx = RunContext::new("t", "r");
        let mut result = ToolResult::ok("1", "grep", "0123456789abcdef");
        mw.after_tool(&mut ctx, &mut result).await;
        assert!(result.content.contains("truncated"));
        assert!(result.content.len() < 60);
    }

    #[tokio::test]
    async fn token_budget_warns_then_stops() {
        let mut ctx = RunContext::new("t", "r");
        ctx.token_budget = TokenBudgetConfig {
            enabled: true,
            max_tokens: 100,
            warn_threshold: 0.5,
            hard_stop_threshold: 1.0,
            ..Default::default()
        };
        ctx.total_usage.total_tokens = 60;
        let mw = TokenBudgetMiddleware {
            config: ctx.token_budget.clone(),
        };
        let mut messages = vec![];
        mw.before_model(&mut ctx, &mut messages).await.unwrap();
        assert_eq!(messages.len(), 1);
        assert!(messages[0].text().contains("warning"));
        ctx.total_usage.total_tokens = 120;
        mw.before_model(&mut ctx, &mut messages).await.unwrap();
        assert_eq!(ctx.stop_reason.as_deref(), Some("token_budget_exceeded"));
        assert!(ctx.stop_requested.is_some());
    }

    struct DenyAll;
    #[async_trait]
    impl ApprovalCallback for DenyAll {
        async fn approve(&self, _call: &ToolCall) -> Result<()> {
            Err(MortenxError::Forbidden("no".into()))
        }
    }

    #[tokio::test]
    async fn approval_middleware_rules() {
        let tools = ToolsConfig {
            approval_mode: ApprovalMode::Auto,
            approval_rules: vec![mortenx_core::config::ApprovalRule {
                tool: "bash".into(),
                argument_key: "command".into(),
                patterns: vec!["rm -rf*".into()],
            }],
            ..Default::default()
        };
        let mw = ApprovalMiddleware::new(&tools);
        let mut ctx = RunContext::new("t", "r");
        let safe = ToolCall::new("1", "bash", json!({"command":"echo hi"}));
        assert_eq!(
            mw.before_tool(&mut ctx, &safe).await.unwrap(),
            ToolDecision::Allow
        );
        let risky = ToolCall::new("2", "bash", json!({"command":"rm -rf /tmp/x"}));
        // No approver in auto mode -> allowed by default.
        assert_eq!(
            mw.before_tool(&mut ctx, &risky).await.unwrap(),
            ToolDecision::Allow
        );
        ctx.approver = Some(Arc::new(DenyAll));
        assert!(matches!(
            mw.before_tool(&mut ctx, &risky).await.unwrap(),
            ToolDecision::Deny(_)
        ));

        let never = ApprovalMiddleware {
            mode: ApprovalMode::Never,
            rules: vec![],
            tool_permissions: vec![],
        };
        let mut ctx2 = RunContext::new("t", "r");
        assert!(matches!(
            never.before_tool(&mut ctx2, &risky).await.unwrap(),
            ToolDecision::Stop(_)
        ));
        // Never-denied shell stops even when an approver exists.
        ctx2.approver = Some(Arc::new(AllowAll));
        assert!(matches!(
            never.before_tool(&mut ctx2, &risky).await.unwrap(),
            ToolDecision::Stop(_)
        ));
    }

    #[tokio::test]
    async fn summarization_middleware_compacts_and_emits_event() {
        use crate::events::CollectingSink;
        let sink = Arc::new(CollectingSink::new());
        let mut ctx = RunContext::new("t", "r");
        ctx.sink = sink.clone();
        let mw = SummarizationMiddleware::new(&SummarizationConfig {
            enabled: true,
            max_context_tokens: 50,
            keep_last_messages: 2,
            max_summary_chars: 500,
        });
        let mut msgs = vec![Message::system("system")];
        for i in 0..6 {
            msgs.push(Message::user(format!(
                "old message {i} {}",
                "padding ".repeat(20)
            )));
        }
        let before = msgs.len();
        mw.before_model(&mut ctx, &mut msgs).await.unwrap();
        assert!(msgs.len() < before);
        assert!(sink.events().iter().any(|e| matches!(e, crate::events::AgentEvent::Custom { name, .. } if name == "context_compacted")));
    }

    #[tokio::test]
    async fn title_middleware_derives_title_once() {
        use crate::events::CollectingSink;
        use mortenx_llm::ModelResponse;
        let sink = Arc::new(CollectingSink::new());
        let mut ctx = RunContext::new("t", "r");
        ctx.sink = sink.clone();
        ctx.turn = 1;
        ctx.last_user_query = Some("/research explain rust ownership please".into());
        let mut resp = ModelResponse::text("ok");
        TitleMiddleware
            .after_model(&mut ctx, &mut resp)
            .await
            .unwrap();
        assert_eq!(ctx.title.as_deref(), Some("explain rust ownership please"));
        assert!(sink.events().iter().any(
            |e| matches!(e, crate::events::AgentEvent::Custom { name, .. } if name == "title")
        ));
        // second turn does not overwrite
        ctx.turn = 2;
        ctx.last_user_query = Some("other".into());
        TitleMiddleware
            .after_model(&mut ctx, &mut resp)
            .await
            .unwrap();
        assert_eq!(ctx.title.as_deref(), Some("explain rust ownership please"));
        assert_eq!(derive_title("", ""), "New Conversation");
    }

    struct AllowAll;
    #[async_trait]
    impl ApprovalCallback for AllowAll {
        async fn approve(&self, _call: &ToolCall) -> Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn tool_permission_rules_control_allow_ask_deny() {
        use mortenx_core::config::{ToolPermissionAction, ToolPermissionRule};
        let tools = ToolsConfig {
            approval_mode: ApprovalMode::Always,
            tool_permissions: vec![
                ToolPermissionRule {
                    tool: "read_file".into(),
                    action: ToolPermissionAction::Allow,
                },
                ToolPermissionRule {
                    tool: "bash".into(),
                    action: ToolPermissionAction::Deny,
                },
                ToolPermissionRule {
                    tool: "write_file".into(),
                    action: ToolPermissionAction::Ask,
                },
            ],
            ..Default::default()
        };
        let mw = ApprovalMiddleware::new(&tools);
        let mut ctx = RunContext::new("t", "r");
        let read = ToolCall::new("1", "read_file", json!({"path": "a"}));
        assert_eq!(
            mw.before_tool(&mut ctx, &read).await.unwrap(),
            ToolDecision::Allow
        );
        let bash = ToolCall::new("2", "bash", json!({"command": "echo hi"}));
        assert!(matches!(
            mw.before_tool(&mut ctx, &bash).await.unwrap(),
            ToolDecision::Stop(_)
        ));
        let write = ToolCall::new("3", "write_file", json!({"path": "a"}));
        // Explicit ask without a handler is denied rather than silently allowed.
        assert!(matches!(
            mw.before_tool(&mut ctx, &write).await.unwrap(),
            ToolDecision::Deny(_)
        ));
        ctx.approver = Some(Arc::new(DenyAll));
        assert!(matches!(
            mw.before_tool(&mut ctx, &write).await.unwrap(),
            ToolDecision::Deny(_)
        ));
        ctx.approver = Some(Arc::new(AllowAll));
        assert_eq!(
            mw.before_tool(&mut ctx, &write).await.unwrap(),
            ToolDecision::Allow
        );
    }
}
