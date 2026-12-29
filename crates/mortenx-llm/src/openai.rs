use std::time::Duration;

use async_trait::async_trait;
use mortenx_core::{Content, Message, ModelConfig, MortenxError, Result, Role, ToolCall, Usage};
use serde_json::{json, Value};

use crate::{
    is_retryable_error, parse_arguments, ChatRequest, ModelProvider, ModelResponse, RetryConfig,
};

/// OpenAI-compatible Chat Completions provider.
pub struct OpenAiProvider {
    model: String,
    display_name: String,
    base_url: String,
    api_key: Option<String>,
    client: reqwest::Client,
    retry: RetryConfig,
}

impl OpenAiProvider {
    pub fn from_config(config: &ModelConfig) -> Result<Self> {
        let base_url = config
            .base_url
            .clone()
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| MortenxError::Config(format!("failed to build http client: {e}")))?;
        Ok(Self {
            model: config.model.clone(),
            display_name: config.name.clone(),
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: config.api_key.clone().filter(|k| !k.is_empty()),
            client,
            retry: RetryConfig::default(),
        })
    }

    pub fn with_retry(mut self, retry: RetryConfig) -> Self {
        self.retry = retry;
        self
    }

    /// Build the request JSON body for a chat completion call.
    pub fn build_body(&self, request: &ChatRequest) -> Value {
        let messages: Vec<Value> = request.messages.iter().map(message_to_openai).collect();
        // The configured `models[].model` is the upstream model identifier;
        // `request.model` may carry a local configuration/display name, so the
        // provider always sends its own configured wire model.
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "stream": false,
        });
        if !request.tools.is_empty() {
            body["tools"] =
                Value::Array(request.tools.iter().map(|t| t.to_openai_json()).collect());
            body["tool_choice"] = json!("auto");
        }
        if let Some(max) = request.max_tokens {
            body["max_tokens"] = json!(max);
        }
        if let Some(temp) = request.temperature {
            body["temperature"] = json!(temp);
        }
        if let Some(p) = request.top_p {
            body["top_p"] = json!(p);
        }
        if request.thinking {
            body["thinking"] = json!({"type": "enabled"});
        }
        if let Value::Object(extra) = &request.extra {
            if let Some(obj) = body.as_object_mut() {
                for (k, v) in extra {
                    obj.insert(k.clone(), v.clone());
                }
            }
        }
        body
    }

    async fn call_once(&self, request: &ChatRequest) -> Result<ModelResponse> {
        let url = format!("{}/chat/completions", self.base_url);
        let body = self.build_body(request);
        let mut builder = self.client.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            builder = builder.bearer_auth(key);
        }
        let resp = builder.send().await.map_err(|e| {
            if e.is_timeout() {
                MortenxError::Model("request timeout".into())
            } else {
                MortenxError::Model(format!("connection error: {e}"))
            }
        })?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let snippet: String = text.chars().take(500).collect();
            return Err(MortenxError::Model(format!(
                "HTTP {}: {}",
                status.as_u16(),
                snippet
            )));
        }
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| MortenxError::Model(format!("invalid JSON response: {e}")))?;
        parse_response(&value, &self.display_name)
    }
}

#[async_trait]
impl ModelProvider for OpenAiProvider {
    fn provider_name(&self) -> &str {
        "openai"
    }

    fn model_name(&self) -> &str {
        &self.model
    }

    async fn chat(&self, request: ChatRequest) -> Result<ModelResponse> {
        let retry = self.retry;
        let request = request.clone();
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            match self.call_once(&request).await {
                Ok(resp) => return Ok(resp),
                Err(e) if attempt < retry.max_attempts && is_retryable_error(&e) => {
                    let delay = retry
                        .base_delay_ms
                        .saturating_mul(1u64 << (attempt - 1).min(16))
                        .min(retry.max_delay_ms);
                    tracing::warn!(attempt, delay_ms = delay, error = %e, "retrying model request");
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

/// Convert an internal message into OpenAI chat message JSON.
pub fn message_to_openai(message: &Message) -> Value {
    let mut obj = json!({
        "role": message.role.as_str(),
        "content": message.content.to_openai_json(),
    });
    if let Some(name) = &message.name {
        obj["name"] = json!(name);
    }
    if message.role == Role::Tool {
        if let Some(id) = &message.tool_call_id {
            obj["tool_call_id"] = json!(id);
        }
        // Some providers reject `name` on tool messages; keep only id + content.
        obj.as_object_mut().map(|m| m.remove("name"));
    }
    if message.role == Role::Assistant && !message.tool_calls.is_empty() {
        let calls: Vec<Value> = message
            .tool_calls
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "type": "function",
                    "function": {
                        "name": c.name,
                        "arguments": serde_json::to_string(&c.arguments).unwrap_or_else(|_| "{}".into()),
                    }
                })
            })
            .collect();
        obj["tool_calls"] = Value::Array(calls);
        if message.content.is_empty() {
            obj["content"] = Value::Null;
        }
    }
    obj
}

/// Parse an OpenAI chat completion JSON response into a normalized ModelResponse.
pub fn parse_response(value: &Value, default_name: &str) -> Result<ModelResponse> {
    let choice = value
        .get("choices")
        .and_then(|c| c.get(0))
        .ok_or_else(|| MortenxError::Model("response missing choices[0]".into()))?;
    let message = choice.get("message").cloned().unwrap_or(Value::Null);
    let content = match message.get("content") {
        Some(Value::String(s)) => Content::Text(s.clone()),
        Some(Value::Array(parts)) => {
            let mut out = Vec::new();
            for p in parts {
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    out.push(mortenx_core::message::ContentPart::Text {
                        text: t.to_string(),
                    });
                }
            }
            if out.is_empty() {
                Content::Text(String::new())
            } else {
                Content::Parts(out)
            }
        }
        _ => Content::Text(String::new()),
    };
    let mut tool_calls = Vec::new();
    if let Some(calls) = message.get("tool_calls").and_then(|v| v.as_array()) {
        for c in calls {
            let id = c
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let func = c.get("function").unwrap_or(&Value::Null);
            let name = func
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let raw_args = match func.get("arguments") {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => String::new(),
            };
            tool_calls.push(ToolCall::new(id, name, parse_arguments(&raw_args)));
        }
    }
    let mut msg = if !tool_calls.is_empty() {
        Message::assistant_tool_calls(content, tool_calls)
    } else {
        let mut m = Message::assistant("");
        m.content = content;
        m
    };
    msg.name = Some(default_name.to_string());

    let usage = value
        .get("usage")
        .map(|u| Usage {
            input_tokens: u.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            output_tokens: u
                .get("completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            total_tokens: u.get("total_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
        })
        .unwrap_or_default();

    Ok(ModelResponse {
        message: msg,
        usage,
        finish_reason: choice
            .get("finish_reason")
            .and_then(|v| v.as_str())
            .map(String::from),
        raw: value.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mortenx_core::ToolDefinition;

    fn cfg() -> ModelConfig {
        ModelConfig {
            name: "test".into(),
            provider: "openai".into(),
            model: "gpt-test".into(),
            api_key: Some("sk-test".into()),
            base_url: Some("http://localhost:9999/v1/".into()),
            ..Default::default()
        }
    }

    #[test]
    fn build_body_serializes_messages_tools_and_options() {
        let provider = OpenAiProvider::from_config(&cfg()).unwrap();
        let mut req = ChatRequest::new(
            "gpt-test",
            vec![
                Message::system("be nice"),
                Message::user("hi"),
                Message::assistant_tool_calls(
                    Content::Text(String::new()),
                    vec![ToolCall::new(
                        "call_1",
                        "read_file",
                        json!({"path": "a.txt"}),
                    )],
                ),
                Message::tool_result("call_1", "read_file", "content"),
            ],
        );
        req.tools = vec![ToolDefinition::new(
            "read_file",
            "read",
            json!({"type": "object"}),
        )];
        req.max_tokens = Some(100);
        req.temperature = Some(0.2);
        let body = provider.build_body(&req);
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], "be nice");
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["name"],
            "read_file"
        );
        assert_eq!(body["messages"][3]["tool_call_id"], "call_1");
        assert!(body["messages"][3].get("name").is_none());
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        assert_eq!(body["max_tokens"], 100);
        assert_eq!(body["stream"], false);
    }

    #[test]
    fn build_body_uses_configured_model_field_not_local_name() {
        let mut c = cfg();
        c.name = "local-display-name".into();
        c.model = "cloud-wire-model".into();
        let provider = OpenAiProvider::from_config(&c).unwrap();
        let req = ChatRequest::new("local-display-name", vec![Message::user("hi")]);
        let body = provider.build_body(&req);
        assert_eq!(body["model"], "cloud-wire-model");
    }

    #[test]
    fn parse_text_response() {
        let raw = json!({
            "choices": [{"message": {"role": "assistant", "content": "hello"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12}
        });
        let resp = parse_response(&raw, "test").unwrap();
        assert_eq!(resp.message.text(), "hello");
        assert_eq!(resp.usage.total(), 12);
        assert_eq!(resp.finish_reason.as_deref(), Some("stop"));
        assert!(resp.message.tool_calls.is_empty());
    }

    #[test]
    fn parse_tool_call_response() {
        let raw = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_9",
                        "type": "function",
                        "function": {"name": "ls", "arguments": "{\"path\":\".\"}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }]
        });
        let resp = parse_response(&raw, "test").unwrap();
        assert_eq!(resp.message.tool_calls.len(), 1);
        let c = &resp.message.tool_calls[0];
        assert_eq!(c.id, "call_9");
        assert_eq!(c.name, "ls");
        assert_eq!(c.arguments["path"], ".");
        assert!(resp.message.content.is_empty());
    }

    #[test]
    fn parse_invalid_arguments_falls_back_to_raw() {
        let v = parse_arguments("not-json");
        assert_eq!(v["raw"], "not-json");
        assert_eq!(parse_arguments("").as_object().unwrap().len(), 0);
    }

    #[test]
    fn parse_missing_choices_errors() {
        assert!(parse_response(&json!({}), "test").is_err());
    }

    #[test]
    fn unknown_provider_rejected() {
        let mut c = cfg();
        c.provider = "nope".into();
        assert!(crate::create_provider(&c).is_err());
    }

    #[tokio::test]
    async fn openai_provider_hits_compatible_endpoint() {
        use axum::{routing::post, Json, Router};
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["model"], "gpt-test");
                Json(json!({
                    "choices": [{"message": {"role": "assistant", "content": "pong"}, "finish_reason": "stop"}]
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let mut c = cfg();
        c.base_url = Some(format!("http://{addr}/v1"));
        let provider = OpenAiProvider::from_config(&c).unwrap();
        let resp = provider
            .chat(ChatRequest::new("gpt-test", vec![Message::user("ping")]))
            .await
            .unwrap();
        assert_eq!(resp.message.text(), "pong");
        server.abort();
    }
}
