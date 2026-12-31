use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Configuration loading error.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to parse config: {0}")]
    Parse(#[from] serde_yaml::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}

/// Top-level `config.yaml` schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub log_level: String,
    pub server: ServerConfig,
    pub models: Vec<ModelConfig>,
    pub default_model: Option<String>,
    pub agent: AgentConfig,
    pub tools: ToolsConfig,
    pub sandbox: SandboxConfig,
    pub memory: MemoryConfig,
    pub skills: SkillsConfig,
    pub subagents: SubagentsConfig,
    pub summarization: SummarizationConfig,
    pub loop_detection: LoopDetectionConfig,
    pub token_budget: TokenBudgetConfig,
    pub storage: StorageConfig,
    pub mcp: McpAppConfig,
    pub acp: AcpConfig,
    pub scheduler: SchedulerConfig,
    pub projects: ProjectsConfig,
    pub auth: AuthConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: 1,
            log_level: "info".into(),
            server: ServerConfig::default(),
            models: Vec::new(),
            default_model: None,
            agent: AgentConfig::default(),
            tools: ToolsConfig::default(),
            sandbox: SandboxConfig::default(),
            memory: MemoryConfig::default(),
            skills: SkillsConfig::default(),
            subagents: SubagentsConfig::default(),
            summarization: SummarizationConfig::default(),
            loop_detection: LoopDetectionConfig::default(),
            token_budget: TokenBudgetConfig::default(),
            storage: StorageConfig::default(),
            mcp: McpAppConfig::default(),
            acp: AcpConfig::default(),
            scheduler: SchedulerConfig::default(),
            projects: ProjectsConfig::default(),
            auth: AuthConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub api_key: Option<String>,
    pub cors_origins: Vec<String>,
    pub max_body_bytes: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8001,
            api_key: None,
            cors_origins: vec![
                "http://localhost:3000".into(),
                "http://127.0.0.1:3000".into(),
            ],
            max_body_bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelConfig {
    pub name: String,
    pub display_name: Option<String>,
    pub provider: String,
    pub model: String,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub supports_tools: bool,
    pub supports_vision: bool,
    pub thinking: bool,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            display_name: None,
            provider: "openai".into(),
            model: String::new(),
            api_key: None,
            base_url: None,
            max_tokens: Some(4096),
            temperature: Some(0.7),
            top_p: None,
            supports_tools: true,
            supports_vision: false,
            thinking: false,
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub name: String,
    pub max_turns: u32,
    pub system_prompt: Option<String>,
    pub max_output_tokens: u32,
    pub tool_output_max_bytes: usize,
    pub plan_mode: bool,
    pub max_tool_calls_per_turn: u32,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            name: "lead_agent".into(),
            max_turns: 50,
            system_prompt: None,
            max_output_tokens: 8192,
            tool_output_max_bytes: 16384,
            plan_mode: false,
            max_tool_calls_per_turn: 16,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsConfig {
    pub shell_enabled: bool,
    pub shell_timeout_secs: u64,
    pub shell_allowlist: Vec<String>,
    pub approval_mode: ApprovalMode,
    pub approval_rules: Vec<ApprovalRule>,
    /// Per-tool permission policies evaluated before execution. Supports the
    /// tool name or `*` for all tools. First matching rule wins; unmatched
    /// calls fall back to `approval_mode`.
    pub tool_permissions: Vec<ToolPermissionRule>,
    pub max_result_bytes: usize,
    pub max_concurrent: usize,
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            shell_enabled: false,
            shell_timeout_secs: 30,
            shell_allowlist: Vec::new(),
            approval_mode: ApprovalMode::Auto,
            approval_rules: Vec::new(),
            tool_permissions: Vec::new(),
            max_result_bytes: 16384,
            max_concurrent: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalMode {
    /// Allow safe tools; dangerous tools requested by model require configured policy.
    #[default]
    Auto,
    /// Every tool call requires an external approval decision.
    Always,
    /// Dangerous tools are always denied.
    Never,
}

/// Permission action for a tool permission rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolPermissionAction {
    #[default]
    Allow,
    Ask,
    Deny,
}

/// Per-tool permission policy (allow / ask / deny).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPermissionRule {
    /// Exact tool name or `*` for all tools.
    pub tool: String,
    pub action: ToolPermissionAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRule {
    pub tool: String,
    /// Glob patterns on a stringified argument field (default: `command`).
    #[serde(default = "default_argument_key")]
    pub argument_key: String,
    /// If any pattern matches, the call requires approval (or is denied in Never mode).
    #[serde(default)]
    pub patterns: Vec<String>,
}

fn default_argument_key() -> String {
    "command".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SandboxConfig {
    pub root: String,
    pub allow_symlinks: bool,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            root: ".mortenx/workspace".into(),
            allow_symlinks: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryConfig {
    pub enabled: bool,
    pub path: String,
    pub max_entries: usize,
    pub inject_top_k: usize,
    pub max_entry_chars: usize,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            path: ".mortenx/memory.json".into(),
            max_entries: 200,
            inject_top_k: 8,
            max_entry_chars: 1000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillsConfig {
    pub enabled: bool,
    pub dirs: Vec<String>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            dirs: vec!["skills".into()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SubagentsConfig {
    pub enabled: bool,
    pub max_concurrent: usize,
    pub max_turns: u32,
    pub max_depth: u32,
    /// Clone recent parent conversation context into each sub-agent (isolated copy).
    pub inherit_context: bool,
    pub max_context_messages: usize,
}

impl Default for SubagentsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_concurrent: 3,
            max_turns: 20,
            max_depth: 2,
            inherit_context: true,
            max_context_messages: 20,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SummarizationConfig {
    pub enabled: bool,
    pub max_context_tokens: usize,
    pub keep_last_messages: usize,
    pub max_summary_chars: usize,
}

impl Default for SummarizationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_context_tokens: 64_000,
            keep_last_messages: 6,
            max_summary_chars: 4000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LoopDetectionConfig {
    pub enabled: bool,
    pub max_repeated_calls: u32,
    pub window: usize,
}

impl Default for LoopDetectionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_repeated_calls: 3,
            window: 12,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TokenBudgetConfig {
    pub enabled: bool,
    pub max_tokens: u64,
    pub max_input_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub warn_threshold: f32,
    pub hard_stop_threshold: f32,
}

impl Default for TokenBudgetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_tokens: 200_000,
            max_input_tokens: None,
            max_output_tokens: None,
            warn_threshold: 0.8,
            hard_stop_threshold: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    pub backend: String,
    pub path: String,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            backend: "sqlite".into(),
            path: ".mortenx/mortenx.db".into(),
        }
    }
}

/// ACP (Agent Client Protocol) local agent CLI configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AcpConfig {
    pub enabled: bool,
    /// Additional local ACP CLI definitions to consider during discovery.
    pub agents: Vec<AcpAgentConfig>,
}

impl Default for AcpConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            agents: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpAgentConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct McpAppConfig {
    pub servers: Vec<McpServerConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SchedulerConfig {
    pub poll_interval_secs: u64,
    pub enabled: bool,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            poll_interval_secs: 15,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectsConfig {
    pub trash_retention_days: u32,
    pub shelf_index_max_entries: usize,
    pub shelf_index_max_bytes: usize,
}

impl Default for ProjectsConfig {
    fn default() -> Self {
        Self {
            trash_retention_days: 30,
            shelf_index_max_entries: 20,
            shelf_index_max_bytes: 4096,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthConfig {
    pub enabled: bool,
    pub api_keys: Vec<ApiKeyConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyConfig {
    pub name: String,
    pub key: String,
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl AppConfig {
    /// Resolve a model config by name (supports display name fallback).
    pub fn model(&self, name: Option<&str>) -> Option<&ModelConfig> {
        if self.models.is_empty() {
            return None;
        }
        let want = name.or(self.default_model.as_deref());
        match want {
            Some(n) => self
                .models
                .iter()
                .find(|m| m.name == n || m.display_name.as_deref() == Some(n))
                .or_else(|| self.models.first()),
            None => self.models.first(),
        }
    }

    pub fn default_model_name(&self) -> Option<&str> {
        self.model(None).map(|m| m.name.as_str())
    }

    /// Resolve a configured path relative to `root` unless absolute.
    pub fn resolve_path(&self, root: &Path, path: &str) -> PathBuf {
        let p = PathBuf::from(path);
        if p.is_absolute() {
            p
        } else {
            root.join(p)
        }
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.config_version > 1 {
            return Err(ConfigError::Invalid(format!(
                "unsupported config_version {} (max supported: 1)",
                self.config_version
            )));
        }
        let mut seen = std::collections::HashSet::new();
        for m in &self.models {
            if m.name.trim().is_empty() {
                return Err(ConfigError::Invalid(
                    "model entry requires non-empty `name`".into(),
                ));
            }
            if !seen.insert(m.name.clone()) {
                return Err(ConfigError::Invalid(format!(
                    "duplicate model name `{}`",
                    m.name
                )));
            }
        }
        if let Some(dm) = &self.default_model {
            if !self.models.iter().any(|m| &m.name == dm) {
                return Err(ConfigError::Invalid(format!(
                    "default_model `{dm}` is not configured"
                )));
            }
        }
        if self.agent.max_turns == 0 {
            return Err(ConfigError::Invalid("agent.max_turns must be > 0".into()));
        }
        if let Some(m) = &self.default_model {
            let _ = m;
        }
        Ok(())
    }
}

/// Expand `$VAR` and `${VAR}` references with environment variables.
/// Unknown variables expand to the empty string (matching deer-flow behavior).
pub fn expand_env(input: &str) -> String {
    let re =
        regex::Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    re.replace_all(input, |caps: &regex::Captures| {
        let name = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
        std::env::var(name).unwrap_or_default()
    })
    .into_owned()
}

fn expand_yaml_strings(
    value: serde_yaml::Value,
    env: &HashMap<String, String>,
) -> serde_yaml::Value {
    use serde_yaml::Value;
    let re =
        regex::Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    match value {
        Value::String(s) => Value::String(
            re.replace_all(&s, |caps: &regex::Captures| {
                let name = caps
                    .get(1)
                    .or_else(|| caps.get(2))
                    .map(|m| m.as_str())
                    .unwrap_or("");
                env.get(name)
                    .cloned()
                    .or_else(|| std::env::var(name).ok())
                    .unwrap_or_default()
            })
            .into_owned(),
        ),
        Value::Sequence(seq) => Value::Sequence(
            seq.into_iter()
                .map(|v| expand_yaml_strings(v, env))
                .collect(),
        ),
        Value::Mapping(map) => Value::Mapping(
            map.into_iter()
                .map(|(k, v)| (k, expand_yaml_strings(v, env)))
                .collect(),
        ),
        Value::Tagged(tagged) => Value::Tagged(Box::new(serde_yaml::value::TaggedValue {
            tag: tagged.tag,
            value: expand_yaml_strings(tagged.value, env),
        })),
        other => other,
    }
}

/// Parse config from a YAML string with env expansion and validation.
pub fn parse_config_str(yaml: &str) -> Result<AppConfig, ConfigError> {
    parse_config_str_with_env(yaml, &HashMap::new())
}

/// Parse config with an explicit environment overlay (takes precedence over process env).
pub fn parse_config_str_with_env(
    yaml: &str,
    env: &HashMap<String, String>,
) -> Result<AppConfig, ConfigError> {
    let raw: serde_yaml::Value = serde_yaml::from_str(yaml)?;
    let expanded = expand_yaml_strings(raw, env);
    let config: AppConfig = serde_yaml::from_value(expanded)?;
    config.validate()?;
    Ok(config)
}

/// Load config from disk, expanding environment variables.
pub fn load_config(path: &Path) -> Result<AppConfig, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.display().to_string(),
        source,
    })?;
    parse_config_str(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let cfg = AppConfig::default();
        cfg.validate().unwrap();
        assert_eq!(cfg.server.port, 8001);
        assert_eq!(cfg.agent.max_turns, 50);
        assert!(!cfg.tools.shell_enabled);
    }

    #[test]
    fn env_expansion_in_yaml() {
        let mut env = HashMap::new();
        env.insert("MY_KEY".to_string(), "secret-123".to_string());
        let yaml = r#"
models:
  - name: test
    provider: openai
    model: gpt-x
    api_key: "$MY_KEY"
default_model: test
"#;
        let cfg = parse_config_str_with_env(yaml, &env).unwrap();
        assert_eq!(cfg.models[0].api_key.as_deref(), Some("secret-123"));
        assert_eq!(cfg.default_model_name(), Some("test"));
        assert_eq!(cfg.server.host, "127.0.0.1");
    }

    #[test]
    fn duplicate_models_rejected() {
        let yaml = r#"
models:
  - {name: a, provider: mock, model: x}
  - {name: a, provider: mock, model: y}
"#;
        assert!(parse_config_str(yaml).is_err());
    }

    #[test]
    fn unknown_default_model_rejected() {
        let yaml = r#"
models:
  - {name: a, provider: mock, model: x}
default_model: b
"#;
        assert!(parse_config_str(yaml).is_err());
    }

    #[test]
    fn model_lookup() {
        let yaml = r#"
models:
  - {name: a, display_name: "Model A", provider: mock, model: x}
  - {name: b, provider: mock, model: y}
"#;
        let cfg = parse_config_str(yaml).unwrap();
        assert_eq!(cfg.model(Some("b")).unwrap().name, "b");
        assert_eq!(cfg.model(Some("Model A")).unwrap().name, "a");
        assert_eq!(cfg.model(None).unwrap().name, "a");
    }
}
