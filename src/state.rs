use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::ratelimit::{
    client_ip, retry_after_secs, KeyedLimiter, RateLimiter, ACCOUNT_LOGIN_ATTEMPTS,
    ACCOUNT_LOGIN_WINDOW, ATTEMPT_WINDOW, EMAIL_ATTEMPTS, EMAIL_WINDOW, GLOBAL_ATTEMPTS,
    LOGIN_ATTEMPTS, PASSWORD_ATTEMPTS, REGISTER_ATTEMPTS, SETUP_ATTEMPTS, TOKEN_ATTEMPTS,
    UNLOCK_ATTEMPTS, UPLOAD_ATTEMPTS, USER_UPLOAD_ATTEMPTS, USER_UPLOAD_WINDOW,
};
use axum::http::HeaderMap;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct ConfirmGrant {
    user_id: String,
    expires_at: i64,
}

/// One-time grants behind short-lived confirmation tokens. Keeping the nonce
/// in memory makes each token work once, even if someone copies it.
pub struct ConfirmationStore {
    grants: Mutex<HashMap<String, ConfirmGrant>>,
}

impl ConfirmationStore {
    fn new() -> Self {
        Self {
            grants: Mutex::new(HashMap::new()),
        }
    }

    pub fn issue(&self, nonce: &str, user_id: &str, expires_at: i64) {
        let mut grants = self
            .grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if grants.len() >= 1024 {
            let now = chrono::Utc::now().timestamp();
            grants.retain(|_, grant| grant.expires_at >= now);
        }
        grants.insert(
            nonce.to_string(),
            ConfirmGrant {
                user_id: user_id.to_string(),
                expires_at,
            },
        );
    }

    pub fn take(&self, nonce: &str, user_id: &str, now: i64) -> bool {
        let mut grants = self
            .grants
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match grants.remove(nonce) {
            Some(grant) => grant.user_id == user_id && grant.expires_at >= now,
            None => false,
        }
    }
}

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

pub struct Inner {
    pub db: SqlitePool,
    pub config: Config,
    pub started_at: Instant,
    /// Per-IP attempt limits for endpoints that check passwords or create access.
    pub login_limiter: RateLimiter,
    pub register_limiter: RateLimiter,
    pub setup_limiter: RateLimiter,
    pub password_limiter: RateLimiter,
    pub unlock_limiter: RateLimiter,
    /// Email requests (password reset, verification resend, email change).
    pub email_limiter: RateLimiter,
    /// Reset and verification token attempts, and custom-domain DNS checks.
    pub token_limiter: RateLimiter,
    pub domain_verify_limiter: RateLimiter,
    /// Broad per-IP ceiling across every route.
    pub global_limiter: RateLimiter,
    /// Upload requests per IP address.
    pub upload_limiter: RateLimiter,
    /// Sign-in attempts per account name, across all addresses.
    pub account_login_limiter: KeyedLimiter,
    /// Upload requests per account.
    pub user_upload_limiter: KeyedLimiter,
    /// One-time confirmations issued by `/api/user/confirm`.
    pub confirmations: ConfirmationStore,
}

impl AppState {
    pub fn new(db: SqlitePool, config: Config) -> Self {
        Self(Arc::new(Inner {
            db,
            config,
            started_at: Instant::now(),
            login_limiter: RateLimiter::new(LOGIN_ATTEMPTS, ATTEMPT_WINDOW),
            register_limiter: RateLimiter::new(REGISTER_ATTEMPTS, ATTEMPT_WINDOW),
            setup_limiter: RateLimiter::new(SETUP_ATTEMPTS, ATTEMPT_WINDOW),
            password_limiter: RateLimiter::new(PASSWORD_ATTEMPTS, ATTEMPT_WINDOW),
            unlock_limiter: RateLimiter::new(UNLOCK_ATTEMPTS, ATTEMPT_WINDOW),
            email_limiter: RateLimiter::new(EMAIL_ATTEMPTS, EMAIL_WINDOW),
            token_limiter: RateLimiter::new(TOKEN_ATTEMPTS, EMAIL_WINDOW),
            domain_verify_limiter: RateLimiter::new(TOKEN_ATTEMPTS, EMAIL_WINDOW),
            global_limiter: RateLimiter::new(GLOBAL_ATTEMPTS, ATTEMPT_WINDOW),
            upload_limiter: RateLimiter::new(UPLOAD_ATTEMPTS, ATTEMPT_WINDOW),
            account_login_limiter: KeyedLimiter::new(ACCOUNT_LOGIN_ATTEMPTS, ACCOUNT_LOGIN_WINDOW),
            user_upload_limiter: KeyedLimiter::new(USER_UPLOAD_ATTEMPTS, USER_UPLOAD_WINDOW),
            confirmations: ConfirmationStore::new(),
        }))
    }

    /// Records an attempt for a named key (account name or user id).
    pub fn check_keyed_limit(&self, limiter: &KeyedLimiter, key: &str) -> AppResult<()> {
        limiter
            .check(key)
            .map_err(|wait| AppError::too_many_requests(retry_after_secs(wait)))
    }

    /// Resolves the client IP, records an attempt with `limiter`, and returns
    /// the IP so callers can clear the count after a correct password.
    pub fn check_limit(
        &self,
        limiter: &RateLimiter,
        headers: &HeaderMap,
        peer: SocketAddr,
    ) -> AppResult<IpAddr> {
        let ip = client_ip(headers, peer.ip(), &self.config.trusted_proxies);
        limiter
            .check(ip)
            .map_err(|wait| AppError::too_many_requests(retry_after_secs(wait)))?;
        Ok(ip)
    }

}

impl Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
