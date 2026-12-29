//! mortenx-llm: model provider abstraction with OpenAI-compatible and mock backends.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mortenx_core::{
    Content, Message, ModelConfig, MortenxError, Result, Role, ToolCall, ToolDefinition, Usage,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub mod openai;
pub use openai::OpenAiProvider;

/// A single model invocation request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub tools: Vec<ToolDefinition>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
    #[serde(default)]
    pub thinking: bool,
    #[serde(default)]
    pub extra: Value,
}

impl ChatRequest {
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            model: model.into(),
            messages,
            tools: Vec::new(),
            max_tokens: None,
            temperature: None,
            top_p: None,
            thinking: false,
            extra: Value::Null,
        }
    }

    pub fn with_tools(mut self, tools: Vec<ToolDefinition>) -> Self {
        self.tools = tools;
        self
    }
}

/// A model response (normalized across providers).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelResponse {
    pub message: Message,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub raw: Value,
}

impl ModelResponse {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            message: Message::assistant(text),
            usage: Usage::default(),
            finish_reason: Some("stop".into()),
            raw: Value::Null,
        }
    }

    pub fn tool_calls(calls: Vec<ToolCall>) -> Self {
        Self {
            message: Message::assistant_tool_calls(Content::Text(String::new()), calls),
            usage: Usage::default(),
            finish_reason: Some("tool_calls".into()),
            raw: Value::Null,
        }
    }
}

/// Callback invoked for each incremental text chunk while streaming a response.
pub type DeltaSink = Arc<dyn Fn(&str) + Send + Sync>;

/// Provider abstraction. Implementations must be cheaply cloneable/shareable.
#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn provider_name(&self) -> &str;
    fn model_name(&self) -> &str;
    async fn chat(&self, request: ChatRequest) -> Result<ModelResponse>;

    /// Streaming variant of [`Self::chat`].
    ///
    /// Calls `on_delta` for each incremental text chunk and returns the complete
    /// normalized response once the stream finishes. The default implementation
    /// falls back to the non-streaming [`Self::chat`] and emits the full text once.
    async fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: Option<DeltaSink>,
    ) -> Result<ModelResponse> {
        let response = self.chat(request).await?;
        if let Some(sink) = on_delta {
            let text = response.message.text();
            if !text.is_empty() {
                sink(&text);
            }
        }
        Ok(response)
    }
}

/// Retry/backoff configuration for transient model failures.
#[derive(Debug, Clone, Copy)]
pub struct RetryConfig {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay_ms: 300,
            max_delay_ms: 4000,
        }
    }
}

/// Whether an error is worth retrying.
pub fn is_retryable_error(err: &MortenxError) -> bool {
    match err {
        MortenxError::Model(msg) => {
            let m = msg.to_ascii_lowercase();
            m.contains("429")
                || m.contains("500")
                || m.contains("502")
                || m.contains("503")
                || m.contains("504")
                || m.contains("timeout")
                || m.contains("connection")
                || m.contains("rate limit")
                || m.contains("temporarily")
        }
        MortenxError::Io(_) => true,
        _ => false,
    }
}

/// Execute an async operation with exponential backoff retries.
pub async fn with_retry<F, Fut, T>(config: RetryConfig, mut op: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) if attempt < config.max_attempts && is_retryable_error(&e) => {
                let delay = config
                    .base_delay_ms
                    .saturating_mul(1u64 << (attempt - 1).min(16))
                    .min(config.max_delay_ms);
                tracing::warn!(attempt, delay_ms = delay, error = %e, "retrying model request");
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Scriptable mock provider for tests and offline development.
pub struct MockProvider {
    model: String,
    responses: Mutex<VecDeque<ModelResponse>>,
    requests: Mutex<Vec<ChatRequest>>,
    delay_ms: u64,
}

impl MockProvider {
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            responses: Mutex::new(VecDeque::new()),
            requests: Mutex::new(Vec::new()),
            delay_ms: 0,
        }
    }

    pub fn with_delay_ms(mut self, ms: u64) -> Self {
        self.delay_ms = ms;
        self
    }

    pub fn push(&self, response: ModelResponse) -> &Self {
        self.responses.lock().push_back(response);
        self
    }

    pub fn push_text(&self, text: impl Into<String>) -> &Self {
        self.push(ModelResponse::text(text))
    }

    pub fn push_tool_calls(&self, calls: Vec<ToolCall>) -> &Self {
        self.push(ModelResponse::tool_calls(calls))
    }

    pub fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.requests.lock().clone()
    }
}

#[async_trait]
impl ModelProvider for MockProvider {
    fn provider_name(&self) -> &str {
        "mock"
    }

    fn model_name(&self) -> &str {
        &self.model
    }

    async fn chat(&self, request: ChatRequest) -> Result<ModelResponse> {
        self.requests.lock().push(request.clone());
        if self.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
        }
        if let Some(resp) = self.responses.lock().pop_front() {
            return Ok(resp);
        }
        // Default offline behavior: echo the last user message.
        let last = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(|m| m.text())
            .unwrap_or_default();
        Ok(ModelResponse::text(format!("[mock] {last}")))
    }

    async fn chat_stream(
        &self,
        request: ChatRequest,
        on_delta: Option<DeltaSink>,
    ) -> Result<ModelResponse> {
        let response = self.chat(request).await?;
        if let Some(sink) = on_delta {
            // Simulate token-level streaming by splitting text into small chunks.
            let text = response.message.text();
            for chunk in mock_delta_chunks(&text) {
                sink(&chunk);
                if self.delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(self.delay_ms.min(20))).await;
                }
            }
        }
        Ok(response)
    }
}

/// Split text into small character chunks for mock streaming.
fn mock_delta_chunks(text: &str) -> Vec<String> {
    const CHUNK: usize = 4;
    let chars: Vec<char> = text.chars().collect();
    chars
        .chunks(CHUNK)
        .map(|c| c.iter().collect::<String>())
        .collect()
}

/// Create a provider from model configuration.
pub fn create_provider(config: &ModelConfig) -> Result<Arc<dyn ModelProvider>> {
    match config.provider.as_str() {
        "mock" => Ok(Arc::new(MockProvider::new(config.model.clone()))),
        "openai" | "openai-compatible" | "deepseek" | "vllm" | "ollama" => {
            Ok(Arc::new(OpenAiProvider::from_config(config)?))
        }
        other => Err(MortenxError::Config(format!(
            "unknown model provider `{other}`"
        ))),
    }
}

/// Normalize a tool call arguments value into an object.
pub fn parse_arguments(raw: &str) -> Value {
    if raw.trim().is_empty() {
        return json!({});
    }
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_echoes_last_user_message() {
        let provider = MockProvider::new("mock-1");
        let req = ChatRequest::new("mock-1", vec![Message::user("hello")]);
        let resp = provider.chat(req).await.unwrap();
        assert_eq!(resp.message.text(), "[mock] hello");
    }

    #[tokio::test]
    async fn mock_returns_scripted_responses_in_order() {
        let provider = MockProvider::new("mock-1");
        provider.push_tool_calls(vec![ToolCall::new("c1", "ping", json!({}))]);
        provider.push_text("done");
        let req = ChatRequest::new("mock-1", vec![Message::user("go")]);
        let first = provider.chat(req.clone()).await.unwrap();
        assert_eq!(first.message.tool_calls.len(), 1);
        let second = provider.chat(req).await.unwrap();
        assert_eq!(second.message.text(), "done");
        assert_eq!(provider.recorded_requests().len(), 2);
    }

    #[tokio::test]
    async fn retry_retries_retryable_errors() {
        let attempts = Arc::new(Mutex::new(0u32));
        let a = attempts.clone();
        let result: Result<u32> = with_retry(
            RetryConfig {
                max_attempts: 3,
                base_delay_ms: 1,
                max_delay_ms: 5,
            },
            move || {
                let a = a.clone();
                async move {
                    let mut n = a.lock();
                    *n += 1;
                    if *n < 3 {
                        Err(MortenxError::Model("503 service unavailable".into()))
                    } else {
                        Ok(42)
                    }
                }
            },
        )
        .await;
        assert_eq!(result.unwrap(), 42);
        assert_eq!(*attempts.lock(), 3);
    }

    #[tokio::test]
    async fn retry_does_not_retry_non_retryable() {
        let attempts = Arc::new(Mutex::new(0u32));
        let a = attempts.clone();
        let result: Result<u32> = with_retry(
            RetryConfig {
                max_attempts: 3,
                base_delay_ms: 1,
                max_delay_ms: 5,
            },
            move || {
                let a = a.clone();
                async move {
                    *a.lock() += 1;
                    Err(MortenxError::Model("400 bad request".into()))
                }
            },
        )
        .await;
        assert!(result.is_err());
        assert_eq!(*attempts.lock(), 1);
    }
}
