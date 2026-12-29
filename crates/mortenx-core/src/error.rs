use thiserror::Error;

/// Standard result alias for mortenx crates.
pub type Result<T> = std::result::Result<T, MortenxError>;

/// Unified error type shared across SDK and gateway.
#[derive(Debug, Error)]
pub enum MortenxError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("configuration error: {0}")]
    Config(String),
    #[error("model error: {0}")]
    Model(String),
    #[error("tool error: {0}")]
    Tool(String),
    #[error("sandbox error: {0}")]
    Sandbox(String),
    #[error("approval required: {0}")]
    ApprovalRequired(String),
    #[error("cancelled: {0}")]
    Cancelled(String),
    #[error("service unavailable: {0}")]
    Unavailable(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("yaml error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("internal error: {0}")]
    Internal(String),
}

impl MortenxError {
    /// HTTP status code mapping used by the gateway.
    pub fn status_code(&self) -> u16 {
        match self {
            MortenxError::NotFound(_) => 404,
            MortenxError::InvalidInput(_) => 422,
            MortenxError::Conflict(_) => 409,
            MortenxError::Unauthorized(_) => 401,
            MortenxError::Forbidden(_) => 403,
            MortenxError::ApprovalRequired(_) => 409,
            MortenxError::Cancelled(_) => 409,
            MortenxError::Unavailable(_) => 503,
            MortenxError::Config(_) => 500,
            MortenxError::Model(_) => 502,
            MortenxError::Tool(_) | MortenxError::Sandbox(_) => 400,
            MortenxError::Storage(_) | MortenxError::Internal(_) => 500,
            MortenxError::Io(_) | MortenxError::Serde(_) | MortenxError::Yaml(_) => 400,
        }
    }

    pub fn bad_request(detail: impl Into<String>) -> Self {
        MortenxError::InvalidInput(detail.into())
    }
}
