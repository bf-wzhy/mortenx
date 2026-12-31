//! User account and session service with a database-agnostic repository boundary.
//!
//! Gateway and desktop layers depend on [`UserRepository`] rather than on
//! SQLite directly, so another database backend can be plugged in later.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{Duration as ChronoDuration, Utc};
use mortenx_core::{new_id, now_rfc3339, MortenxError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Persisted user record (includes the password hash; never returned to clients).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub password_hash: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Public user projection returned by auth APIs and UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub created_at: String,
}

impl From<&UserRecord> for UserInfo {
    fn from(u: &UserRecord) -> Self {
        Self {
            id: u.id.clone(),
            username: u.username.clone(),
            email: u.email.clone(),
            display_name: u.display_name.clone(),
            created_at: u.created_at.clone(),
        }
    }
}

/// Result of register / login.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthResponse {
    pub user: UserInfo,
    pub token: String,
    pub expires_at: String,
}

/// Storage boundary for users and login sessions.
#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn insert_user(&self, user: UserRecord) -> Result<UserRecord>;
    async fn find_user_by_username(&self, username: &str) -> Result<Option<UserRecord>>;
    async fn find_user_by_email(&self, email: &str) -> Result<Option<UserRecord>>;
    async fn find_user_by_id(&self, id: &str) -> Result<Option<UserRecord>>;
    async fn insert_session(&self, token_hash: &str, user_id: &str, expires_at: &str)
        -> Result<()>;
    async fn find_session_user(&self, token_hash: &str, now: &str) -> Result<Option<UserRecord>>;
    async fn delete_session(&self, token_hash: &str) -> Result<()>;
    async fn delete_user_sessions(&self, user_id: &str) -> Result<()>;
}

/// Application-level auth service; depends only on [`UserRepository`].
pub struct UserService {
    repo: Arc<dyn UserRepository>,
    session_ttl_days: i64,
}

impl UserService {
    pub fn new(repo: Arc<dyn UserRepository>) -> Self {
        Self {
            repo,
            session_ttl_days: 30,
        }
    }

    pub fn with_session_ttl_days(mut self, days: i64) -> Self {
        self.session_ttl_days = days.max(1);
        self
    }

    pub async fn register(
        &self,
        username: &str,
        email: &str,
        password: &str,
        display_name: Option<&str>,
    ) -> Result<AuthResponse> {
        let username = normalize_username(username)?;
        let email = normalize_email(email)?;
        validate_password(password)?;
        if self.repo.find_user_by_username(&username).await?.is_some() {
            return Err(MortenxError::Conflict(format!(
                "username `{username}` already exists"
            )));
        }
        if self.repo.find_user_by_email(&email).await?.is_some() {
            return Err(MortenxError::Conflict(format!(
                "email `{email}` already exists"
            )));
        }
        let now = now_rfc3339();
        let display_name = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&username)
            .to_string();
        let user = UserRecord {
            id: new_id("user"),
            username,
            email,
            display_name,
            password_hash: hash_password(password),
            created_at: now.clone(),
            updated_at: now,
        };
        let user = self.repo.insert_user(user).await?;
        self.issue_session(&user).await
    }

    pub async fn login(&self, identifier: &str, password: &str) -> Result<AuthResponse> {
        let identifier = identifier.trim();
        if identifier.is_empty() || password.is_empty() {
            return Err(MortenxError::InvalidInput(
                "username/email and password are required".into(),
            ));
        }
        let user = if identifier.contains('@') {
            self.repo
                .find_user_by_email(&identifier.to_ascii_lowercase())
                .await?
        } else {
            self.repo
                .find_user_by_username(&identifier.to_ascii_lowercase())
                .await?
        };
        let Some(user) = user else {
            return Err(MortenxError::Unauthorized("invalid credentials".into()));
        };
        if !verify_password(password, &user.password_hash) {
            return Err(MortenxError::Unauthorized("invalid credentials".into()));
        }
        self.issue_session(&user).await
    }

    pub async fn authenticate(&self, token: &str) -> Result<Option<UserInfo>> {
        let token = token.trim();
        if token.is_empty() {
            return Ok(None);
        }
        let now = now_rfc3339();
        let user = self
            .repo
            .find_session_user(&hash_token(token), &now)
            .await?;
        Ok(user.map(|u| UserInfo::from(&u)))
    }

    pub async fn require_auth(&self, token: &str) -> Result<UserInfo> {
        self.authenticate(token)
            .await?
            .ok_or_else(|| MortenxError::Unauthorized("authentication required".into()))
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        let token = token.trim();
        if !token.is_empty() {
            self.repo.delete_session(&hash_token(token)).await?;
        }
        Ok(())
    }

    async fn issue_session(&self, user: &UserRecord) -> Result<AuthResponse> {
        let token = format!("{}.{}", new_id("ses"), new_id("tok"));
        let created = Utc::now();
        let expires = created
            + ChronoDuration::from_std(Duration::from_secs(self.session_ttl_days as u64 * 86_400))
                .unwrap_or_else(|_| ChronoDuration::days(30));
        let expires_at = expires.to_rfc3339();
        self.repo
            .insert_session(&hash_token(&token), &user.id, &expires_at)
            .await?;
        Ok(AuthResponse {
            user: UserInfo::from(user),
            token,
            expires_at,
        })
    }
}

fn normalize_username(raw: &str) -> Result<String> {
    let username = raw.trim().to_ascii_lowercase();
    if username.len() < 3 || username.len() > 32 {
        return Err(MortenxError::InvalidInput(
            "username must be 3-32 characters".into(),
        ));
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return Err(MortenxError::InvalidInput(
            "username may only contain letters, digits, _, - and .".into(),
        ));
    }
    Ok(username)
}

fn normalize_email(raw: &str) -> Result<String> {
    let email = raw.trim().to_ascii_lowercase();
    if email.len() < 5
        || email.len() > 254
        || !email.contains('@')
        || email.starts_with('@')
        || email.ends_with('@')
        || email.contains(char::is_whitespace)
    {
        return Err(MortenxError::InvalidInput("invalid email address".into()));
    }
    Ok(email)
}

fn validate_password(password: &str) -> Result<()> {
    if password.len() < 6 {
        return Err(MortenxError::InvalidInput(
            "password must be at least 6 characters".into(),
        ));
    }
    Ok(())
}

const HASH_ITERATIONS: u32 = 20_000;

fn hash_token(token: &str) -> String {
    sha256_hex(token.as_bytes())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn stretch(password: &str, salt: &str, iterations: u32) -> String {
    let mut material = format!("{salt}:{password}").into_bytes();
    let mut digest = Sha256::digest(&material);
    for _ in 1..iterations {
        material.clear();
        material.extend_from_slice(salt.as_bytes());
        material.extend_from_slice(&digest);
        digest = Sha256::digest(&material);
    }
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hash_password(password: &str) -> String {
    let salt = new_id("salt");
    let hash = stretch(password, &salt, HASH_ITERATIONS);
    format!("sha256${HASH_ITERATIONS}${salt}${hash}")
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let mut parts = stored.split('$');
    let Some(algo) = parts.next() else {
        return false;
    };
    if algo != "sha256" {
        return false;
    }
    let Some(iterations) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let Some(salt) = parts.next() else {
        return false;
    };
    let Some(expected) = parts.next() else {
        return false;
    };
    let actual = stretch(password, salt, iterations);
    constant_time_eq(actual.as_bytes(), expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_roundtrip_and_rejects_bad_values() {
        let hash = hash_password("secret123");
        assert!(verify_password("secret123", &hash));
        assert!(!verify_password("wrong", &hash));
        assert!(!verify_password("secret123", "bad-format"));
    }

    #[test]
    fn validates_username_email_password() {
        assert_eq!(normalize_username(" Alice_1 ").unwrap(), "alice_1");
        assert!(normalize_username("ab").is_err());
        assert_eq!(normalize_email(" A@B.COM ").unwrap(), "a@b.com");
        assert!(normalize_email("invalid").is_err());
        assert!(validate_password("123").is_err());
    }
}

#[cfg(test)]
mod service_tests {
    use super::*;
    use crate::store::SqliteStore;

    #[tokio::test]
    async fn register_login_authenticate_logout_flow() {
        let store = std::sync::Arc::new(SqliteStore::open_in_memory().unwrap());
        let repo: Arc<dyn UserRepository> = store;
        let service = UserService::new(repo);
        let auth = service
            .register("Alice", "Alice@Example.com", "secret123", Some("Alice"))
            .await
            .unwrap();
        assert_eq!(auth.user.username, "alice");
        assert_eq!(auth.user.email, "alice@example.com");
        assert!(!auth.token.is_empty());
        assert!(service
            .register("alice", "other@example.com", "secret123", None)
            .await
            .is_err());
        let me = service.authenticate(&auth.token).await.unwrap().unwrap();
        assert_eq!(me.id, auth.user.id);
        let login = service.login("alice", "secret123").await.unwrap();
        assert_eq!(login.user.id, auth.user.id);
        assert!(service.login("alice", "wrong").await.is_err());
        let by_email = service
            .login("alice@example.com", "secret123")
            .await
            .unwrap();
        assert_eq!(by_email.user.id, auth.user.id);
        service.logout(&login.token).await.unwrap();
        assert!(service.authenticate(&login.token).await.unwrap().is_none());
        assert!(service.authenticate(&auth.token).await.unwrap().is_some());
    }
}
