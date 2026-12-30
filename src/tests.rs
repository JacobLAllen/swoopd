//! Handler-level tests for rate limiting: 429 responses, `Retry-After`, and
//! clear-on-success for login, setup, registration, password change, and unlock.

use crate::auth::{fetch_user, AdminUser, AuthUser};
use crate::config::{Config, MailConfig};
use crate::db;
use crate::error::AppResult;
use crate::http_util::ApiJson;
use crate::models::UserDto;
use crate::ratelimit::TrustedProxies;
use crate::routes::admin::{self, UpdateServerBody};
use crate::routes::auth::{
    self, ForgotBody, LoginBody, RegisterBody, ResetBody, SetupBody, TwoFactorLoginBody, UpdateMeBody,
};
use crate::routes::bio::{self, DomainBody, DomainCheckQuery};
use crate::routes::invites;
use crate::routes::security::{self, CodeBody, ConfirmIdentityBody, PasswordBody};
use crate::routes::serve::{self, UnlockForm};
use crate::routes::{account, legal};
use crate::state::AppState;
use crate::util::{new_api_token, new_entity_id, now_iso, random_hex};
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHasher, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::body::to_bytes;
use axum::extract::{ConnectInfo, Form, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const TEST_PASSWORD: &str = "test-password-123";

struct TestApp {
    state: AppState,
    dir: PathBuf,
}

impl TestApp {
    async fn new() -> Self {
        Self::with_trusted_proxies(TrustedProxies::loopback()).await
    }

    async fn with_trusted_proxies(trusted_proxies: TrustedProxies) -> Self {
        Self::build(trusted_proxies, None).await
    }

    /// Test app with SMTP configured but no public URL, so email links are
    /// created in the database while background sends return early.
    async fn with_offline_mail() -> Self {
        Self::build(
            TrustedProxies::loopback(),
            Some(MailConfig {
                smtp_url: "smtps://smtp.example.com:465".to_string(),
                username: None,
                password: None,
                from: "Swoopd <no-reply@example.com>".to_string(),
                from_address: "no-reply@example.com".to_string(),
            }),
        )
        .await
    }

    async fn build(trusted_proxies: TrustedProxies, mail: Option<MailConfig>) -> Self {
        let dir = std::env::temp_dir().join(format!("swoopd-test-{}", random_hex(8)));
        let config = Config {
            host: "127.0.0.1".to_string(),
            port: 0,
            data_dir: dir.clone(),
            db_path: dir.join("test.db"),
            uploads_dir: dir.join("uploads"),
            thumbs_dir: dir.join("thumbs"),
            tmp_dir: dir.join("tmp"),
            frontend_dir: dir.join("dist"),
            public_url: None,
            mail,
            dns_resolvers: Vec::new(),
            trusted_proxies,
            max_upload_bytes: 100 * 1024 * 1024,
            max_upload_mb: 100,
            files_length: 8,
            cleanup_interval_secs: 60,
            session_days: 30,
            secret: b"test-secret-key".to_vec(),
        };
        for path in [
            &config.data_dir,
            &config.uploads_dir,
            &config.thumbs_dir,
            &config.tmp_dir,
        ] {
            std::fs::create_dir_all(path).expect("create test folder");
        }
        let db = db::connect(&config).await.expect("connect test database");
        Self {
            state: AppState::new(db, config),
            dir,
        }
    }

    async fn cleanup(self) {
        let _ = self.state.db.close().await;
        drop(self.state);
        // Windows can hold the database file for a moment after the pool closes.
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.dir).is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }
}

#[test]
fn legacy_database_renames_with_its_wal_files() {
    let dir = std::env::temp_dir().join(format!("swoopd-test-{}", random_hex(8)));
    std::fs::create_dir_all(&dir).expect("create test folder");
    std::fs::write(dir.join("swoop.db"), b"db").expect("write db");
    std::fs::write(dir.join("swoop.db-wal"), b"wal").expect("write wal");
    let new_path = dir.join("swoopd.db");
    crate::config::rename_legacy_database(&dir, &new_path).expect("rename legacy database");
    assert!(new_path.is_file());
    assert_eq!(
        std::fs::read(dir.join("swoopd.db-wal")).expect("read wal"),
        b"wal"
    );
    assert!(!dir.join("swoop.db").exists());
    assert!(!dir.join("swoop.db-wal").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn old_default_instance_name_is_migrated_once() {
    let app = TestApp::new().await;
    let config = app.state.config.clone();
    // Simulate a database from before the rename: old default name, no marker.
    sqlx::query("DELETE FROM settings WHERE key = 'legacy_name_migrated'")
        .execute(&app.state.db)
        .await
        .expect("delete marker");
    db::set_setting(&app.state.db, "instance_name", "Swoop")
        .await
        .expect("set old name");
    let first = db::connect(&config).await.expect("reconnect");
    assert_eq!(db::instance_name(&first).await.expect("name"), "Swoopd");
    first.close().await;
    // A name chosen later in the admin settings stays as it is.
    db::set_setting(&app.state.db, "instance_name", "Swoop")
        .await
        .expect("set chosen name");
    let second = db::connect(&config).await.expect("reconnect");
    assert_eq!(db::instance_name(&second).await.expect("name"), "Swoop");
    second.close().await;
    app.cleanup().await;
}

/// Low-cost Argon2 hash so tests stay fast; `verify_password` reads the
/// parameters from the stored hash, so verification uses the same low cost.
async fn cheap_hash(password: &str) -> String {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        let params = Params::new(4096, 1, 1, None).expect("valid argon2 params");
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password(password.as_bytes(), &salt)
            .expect("hash password")
            .to_string()
    })
    .await
    .expect("hash task")
}

async fn insert_user(app: &TestApp, username: &str, password: &str) -> AuthUser {
    let id = new_entity_id("u");
    let hash = cheap_hash(password).await;
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, role, quota_bytes, api_token, created_at) \
         VALUES (?, ?, ?, 'admin', NULL, ?, ?)",
    )
    .bind(&id)
    .bind(username)
    .bind(&hash)
    .bind(new_api_token())
    .bind(now_iso())
    .execute(&app.state.db)
    .await
    .expect("insert user");
    let user = fetch_user(&app.state, &id)
        .await
        .expect("fetch user")
        .expect("new user exists");
    AuthUser(user)
}

async fn insert_locked_file(app: &TestApp, owner: &AuthUser, name: &str, password: &str) {
    let id = new_entity_id("f");
    let hash = cheap_hash(password).await;
    sqlx::query(
        "INSERT INTO files (id, user_id, folder_id, name, original_name, extension, mime, size, \
         password_hash, created_at) VALUES (?, ?, NULL, ?, ?, 'png', 'image/png', 10, ?, ?)",
    )
    .bind(&id)
    .bind(&owner.0.id)
    .bind(name)
    .bind(name)
    .bind(&hash)
    .bind(now_iso())
    .execute(&app.state.db)
    .await
    .expect("insert locked file");
}

async fn insert_locked_url(app: &TestApp, owner: &AuthUser, code: &str, password: &str) {
    let id = new_entity_id("l");
    let hash = cheap_hash(password).await;
    sqlx::query(
        "INSERT INTO urls (id, user_id, code, destination, password_hash, created_at) \
         VALUES (?, ?, ?, 'https://example.com/', ?, ?)",
    )
    .bind(&id)
    .bind(&owner.0.id)
    .bind(code)
    .bind(&hash)
    .bind(now_iso())
    .execute(&app.state.db)
    .await
    .expect("insert locked link");
}

fn peer() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 40000)
}

fn headers_for(xff: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-forwarded-for",
        HeaderValue::from_str(xff).expect("valid X-Forwarded-For"),
    );
    headers
}

async fn confirm_headers(app: &TestApp, user_id: &str) -> HeaderMap {
    let token = security::create_confirm_token(&app.state, user_id)
        .await
        .expect("valid confirm token");
    headers_with_confirm(&token)
}

fn headers_with_confirm(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-swoopd-confirm",
        HeaderValue::from_str(token).expect("valid confirm token"),
    );
    headers
}

async fn confirmed_headers(app: &TestApp, user_id: &str, xff: &str) -> HeaderMap {
    let mut headers = confirm_headers(app, user_id).await;
    headers.insert(
        "x-forwarded-for",
        HeaderValue::from_str(xff).expect("valid X-Forwarded-For"),
    );
    headers
}

async fn http_confirm_token(server: &HttpServer, cookie: &str) -> String {
    let body = format!(r#"{{"password":"{TEST_PASSWORD}"}}"#);
    let response = server
        .post(
            "/api/user/confirm",
            &[("Cookie", cookie)],
            "application/json",
            &body,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    let parsed: serde_json::Value = serde_json::from_str(&response.body).expect("confirm JSON");
    parsed["confirmToken"]
        .as_str()
        .expect("confirmToken")
        .to_string()
}

async fn call_setup(
    app: &TestApp,
    xff: &str,
    username: &str,
    password: &str,
) -> AppResult<Response> {
    auth::setup(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(SetupBody {
            username: username.to_string(),
            password: password.to_string(),
            instance_name: None,
            registration_enabled: None,
            contact_email: None,
        }),
    )
    .await
}

async fn call_login(
    app: &TestApp,
    xff: &str,
    username: &str,
    password: &str,
) -> AppResult<Response> {
    auth::login(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(LoginBody {
            username: username.to_string(),
            password: password.to_string(),
        }),
    )
    .await
}

async fn call_register_with_invite(
    app: &TestApp,
    xff: &str,
    username: &str,
    password: &str,
    invite: Option<&str>,
) -> AppResult<Response> {
    auth::register(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(RegisterBody {
            username: username.to_string(),
            password: password.to_string(),
            invite: invite.map(str::to_string),
            email: None,
            accept_terms: true,
        }),
    )
    .await
}

async fn call_register(
    app: &TestApp,
    xff: &str,
    username: &str,
    password: &str,
) -> AppResult<Response> {
    call_register_with_invite(app, xff, username, password, None).await
}

async fn call_update_me(
    app: &TestApp,
    user: &AuthUser,
    xff: &str,
    current_password: Option<&str>,
    new_password: Option<&str>,
    username: Option<&str>,
) -> AppResult<Json<UserDto>> {
    auth::update_me(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(UpdateMeBody {
            username: username.map(str::to_string),
            current_password: current_password.map(str::to_string),
            new_password: new_password.map(str::to_string),
        }),
    )
    .await
}

async fn call_unlock_file(app: &TestApp, xff: &str, name: &str, password: &str) -> Response {
    serve::unlock_public_file(
        State(app.state.clone()),
        Path(name.to_string()),
        ConnectInfo(peer()),
        headers_for(xff),
        Form(UnlockForm {
            password: password.to_string(),
        }),
    )
    .await
}

async fn call_unlock_url(app: &TestApp, xff: &str, code: &str, password: &str) -> Response {
    serve::unlock_url(
        State(app.state.clone()),
        Path(code.to_string()),
        ConnectInfo(peer()),
        headers_for(xff),
        Form(UnlockForm {
            password: password.to_string(),
        }),
    )
    .await
}

fn status_of<T>(result: AppResult<T>) -> StatusCode {
    match result {
        Ok(_) => panic!("expected an error, got a success response"),
        Err(error) => error.into_response().status(),
    }
}

fn header_text(response: &Response, name: header::HeaderName) -> String {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

fn retry_after(response: &Response) -> u64 {
    response
        .headers()
        .get(header::RETRY_AFTER)
        .expect("Retry-After header")
        .to_str()
        .expect("ASCII Retry-After")
        .parse::<u64>()
        .expect("Retry-After in whole seconds")
}

async fn body_string(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("read response body");
    String::from_utf8(bytes.to_vec()).expect("UTF-8 body")
}

async fn assert_api_rate_limited<T>(result: AppResult<T>) {
    let response = match result {
        Ok(_) => panic!("expected HTTP 429, got a success response"),
        Err(error) => error.into_response(),
    };
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let content_type = header_text(&response, header::CONTENT_TYPE);
    assert!(
        content_type.starts_with("application/json"),
        "unexpected content type: {content_type}"
    );
    let retry = retry_after(&response);
    assert!(
        (1..=60).contains(&retry),
        "Retry-After out of range: {retry}"
    );
    let body = body_string(response).await;
    let json: serde_json::Value = serde_json::from_str(&body).expect("JSON error body");
    assert_eq!(json["code"], 4290);
    assert_eq!(json["statusCode"], 429);
    assert!(
        json["error"]
            .as_str()
            .is_some_and(|message| message.starts_with("E4290:")),
        "unexpected error body: {body}"
    );
}

async fn assert_unlock_rate_limited(response: Response) {
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let content_type = header_text(&response, header::CONTENT_TYPE);
    assert!(
        content_type.starts_with("text/html"),
        "unexpected content type: {content_type}"
    );
    let retry = retry_after(&response);
    assert!(
        (1..=60).contains(&retry),
        "Retry-After out of range: {retry}"
    );
    let body = body_string(response).await;
    assert!(
        body.contains("Too many attempts. Try again in"),
        "retry message missing from unlock page"
    );
}

// ---- setup ----

#[tokio::test]
async fn setup_returns_429_with_retry_after_after_ten_attempts() {
    let app = TestApp::new().await;
    let blocked = "203.0.113.10";
    for _ in 0..10 {
        let result = call_setup(&app, blocked, "admin", "short").await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    assert_api_rate_limited(call_setup(&app, blocked, "admin", TEST_PASSWORD).await).await;
    // The blocked setup request did not create the admin account.
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&app.state.db)
        .await
        .expect("count users");
    assert_eq!(users, 0);
    // A different address is not blocked.
    let other = call_setup(&app, "203.0.113.11", "admin", "short").await;
    assert_eq!(status_of(other), StatusCode::BAD_REQUEST);
    app.cleanup().await;
}

// ---- login ----

#[tokio::test]
async fn login_returns_429_with_retry_after_after_five_failures() {
    let app = TestApp::new().await;
    let _user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let blocked = "203.0.113.20";
    for _ in 0..5 {
        let result = call_login(&app, blocked, "ghost", "wrong-password").await;
        assert_eq!(status_of(result), StatusCode::UNAUTHORIZED);
    }
    // Correct credentials from the blocked address are still refused with 429.
    assert_api_rate_limited(call_login(&app, blocked, "admin", TEST_PASSWORD).await).await;
    // Another address is unaffected.
    let response = call_login(&app, "203.0.113.21", "admin", TEST_PASSWORD)
        .await
        .expect("login from another address");
    assert_eq!(response.status(), StatusCode::OK);
    app.cleanup().await;
}

#[tokio::test]
async fn login_success_clears_failed_attempts() {
    let app = TestApp::new().await;
    let _user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let xff = "203.0.113.22";
    for _ in 0..4 {
        let result = call_login(&app, xff, "ghost", "wrong-password").await;
        assert_eq!(status_of(result), StatusCode::UNAUTHORIZED);
    }
    let response = call_login(&app, xff, "admin", TEST_PASSWORD)
        .await
        .expect("correct login");
    assert_eq!(response.status(), StatusCode::OK);
    for _ in 0..5 {
        let result = call_login(&app, xff, "ghost", "wrong-password").await;
        assert_eq!(status_of(result), StatusCode::UNAUTHORIZED);
    }
    assert_api_rate_limited(call_login(&app, xff, "ghost", "wrong-password").await).await;
    app.cleanup().await;
}

// ---- registration ----

#[tokio::test]
async fn register_returns_429_with_retry_after_when_enabled() {
    let app = TestApp::new().await;
    let blocked = "203.0.113.30";
    // While registration is disabled, requests are refused and do not count.
    for _ in 0..7 {
        let result = call_register(&app, blocked, "member", TEST_PASSWORD).await;
        assert_eq!(status_of(result), StatusCode::FORBIDDEN);
    }
    db::set_setting(&app.state.db, "registration_enabled", "true")
        .await
        .expect("enable registration");
    for _ in 0..5 {
        let result = call_register(&app, blocked, "member", "short").await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    assert_api_rate_limited(call_register(&app, blocked, "member", TEST_PASSWORD).await).await;
    // Another address still reaches validation (400), so it has its own count.
    let other = call_register(&app, "203.0.113.31", "member", "short").await;
    assert_eq!(status_of(other), StatusCode::BAD_REQUEST);
    app.cleanup().await;
}

#[tokio::test]
async fn register_success_counts_toward_limit() {
    let app = TestApp::new().await;
    db::set_setting(&app.state.db, "registration_enabled", "true")
        .await
        .expect("enable registration");
    let xff = "203.0.113.32";
    let response = call_register(&app, xff, "member1", TEST_PASSWORD)
        .await
        .expect("first registration");
    assert_eq!(response.status(), StatusCode::OK);
    for _ in 0..4 {
        let result = call_register(&app, xff, "member2", "short").await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    // One success plus four failures fill the five-attempt window.
    assert_api_rate_limited(call_register(&app, xff, "member3", TEST_PASSWORD).await).await;
    // Another address registers fine.
    let response = call_register(&app, "203.0.113.33", "member4", TEST_PASSWORD)
        .await
        .expect("registration from another address");
    assert_eq!(response.status(), StatusCode::OK);
    app.cleanup().await;
}

// ---- in-dashboard password change ----

#[tokio::test]
async fn password_change_returns_429_with_retry_after_after_five_failures() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let blocked = "203.0.113.40";
    for _ in 0..5 {
        let result = call_update_me(
            &app,
            &user,
            blocked,
            Some("wrong-password"),
            Some("new-password-456"),
            None,
        )
        .await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    // The correct current password does not get through from the blocked address.
    assert_api_rate_limited(
        call_update_me(
            &app,
            &user,
            blocked,
            Some(TEST_PASSWORD),
            Some("new-password-456"),
            None,
        )
        .await,
    )
    .await;
    // Another address can change the password.
    let result = call_update_me(
        &app,
        &user,
        "203.0.113.41",
        Some(TEST_PASSWORD),
        Some("new-password-456"),
        None,
    )
    .await;
    let response = result.expect("password change from another address").into_response();
    assert_eq!(response.status(), StatusCode::OK);
    app.cleanup().await;
}

#[tokio::test]
async fn password_change_success_clears_failed_attempts() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let xff = "203.0.113.42";
    for _ in 0..4 {
        let result = call_update_me(
            &app,
            &user,
            xff,
            Some("wrong-password"),
            Some("new-password-456"),
            None,
        )
        .await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    let result = call_update_me(
        &app,
        &user,
        xff,
        Some(TEST_PASSWORD),
        Some("new-password-456"),
        None,
    )
    .await;
    let response = result.expect("correct password change").into_response();
    assert_eq!(response.status(), StatusCode::OK);
    for _ in 0..5 {
        let result = call_update_me(
            &app,
            &user,
            xff,
            Some("wrong-password"),
            Some("another-password-789"),
            None,
        )
        .await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    assert_api_rate_limited(
        call_update_me(
            &app,
            &user,
            xff,
            Some("wrong-password"),
            Some("another-password-789"),
            None,
        )
        .await,
    )
    .await;
    app.cleanup().await;
}

#[tokio::test]
async fn username_only_update_does_not_use_password_limit() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let xff = "203.0.113.43";
    for _ in 0..6 {
        let result = call_update_me(&app, &user, xff, None, None, Some("admin")).await;
        let response = result.expect("username update").into_response();
        assert_eq!(response.status(), StatusCode::OK);
    }
    for _ in 0..5 {
        let result = call_update_me(
            &app,
            &user,
            xff,
            Some("wrong-password"),
            Some("new-password-456"),
            None,
        )
        .await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    assert_api_rate_limited(
        call_update_me(
            &app,
            &user,
            xff,
            Some("wrong-password"),
            Some("new-password-456"),
            None,
        )
        .await,
    )
    .await;
    app.cleanup().await;
}

// ---- unlock (files and short links) ----

#[tokio::test]
async fn unlock_file_returns_429_with_retry_after_after_ten_failures() {
    let app = TestApp::new().await;
    let owner = insert_user(&app, "admin", TEST_PASSWORD).await;
    insert_locked_file(&app, &owner, "locked.png", "open-sesame").await;
    let blocked = "203.0.113.60";
    for _ in 0..10 {
        let response = call_unlock_file(&app, blocked, "locked.png", "wrong-password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert_unlock_rate_limited(
        call_unlock_file(&app, blocked, "locked.png", "wrong-password").await,
    )
    .await;
    // The correct password from the blocked address is still refused.
    assert_unlock_rate_limited(
        call_unlock_file(&app, blocked, "locked.png", "open-sesame").await,
    )
    .await;
    // Another address unlocks and gets the unlock cookie.
    let response = call_unlock_file(&app, "203.0.113.61", "locked.png", "open-sesame").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let cookie = header_text(&response, header::SET_COOKIE);
    assert!(cookie.starts_with("swoopd_f_"), "cookie: {cookie}");
    app.cleanup().await;
}

#[tokio::test]
async fn unlock_url_returns_429_and_shares_the_counter_with_files() {
    let app = TestApp::new().await;
    let owner = insert_user(&app, "admin", TEST_PASSWORD).await;
    insert_locked_file(&app, &owner, "locked.png", "open-sesame").await;
    insert_locked_url(&app, &owner, "vault", "url-secret").await;
    let blocked = "203.0.113.70";
    for _ in 0..10 {
        let response = call_unlock_file(&app, blocked, "locked.png", "wrong-password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    // The link unlock shares the same per-address counter as file unlock.
    assert_unlock_rate_limited(call_unlock_url(&app, blocked, "vault", "url-secret").await).await;
    // Another address gets the normal unlock page, then a cookie with the right password.
    let wrong = call_unlock_url(&app, "203.0.113.71", "vault", "wrong-password").await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    let response = call_unlock_url(&app, "203.0.113.71", "vault", "url-secret").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let cookie = header_text(&response, header::SET_COOKIE);
    assert!(cookie.starts_with("swoopd_u_"), "cookie: {cookie}");
    // The success cleared that address, so a full window of failures is allowed.
    for _ in 0..10 {
        let response = call_unlock_url(&app, "203.0.113.71", "vault", "wrong-password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert_unlock_rate_limited(call_unlock_url(&app, "203.0.113.71", "vault", "wrong-password").await).await;
    app.cleanup().await;
}

#[tokio::test]
async fn unlock_success_clears_failed_attempts() {
    let app = TestApp::new().await;
    let owner = insert_user(&app, "admin", TEST_PASSWORD).await;
    insert_locked_file(&app, &owner, "locked.png", "open-sesame").await;
    let xff = "203.0.113.80";
    for _ in 0..9 {
        let response = call_unlock_file(&app, xff, "locked.png", "wrong-password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = call_unlock_file(&app, xff, "locked.png", "open-sesame").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    // After the success, a full window of ten failures is allowed again.
    for _ in 0..10 {
        let response = call_unlock_file(&app, xff, "locked.png", "wrong-password").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert_unlock_rate_limited(
        call_unlock_file(&app, xff, "locked.png", "wrong-password").await,
    )
    .await;
    app.cleanup().await;
}

// ---- trusted proxy setting in handlers ----

#[tokio::test]
async fn forwarded_headers_do_not_bypass_limits_when_peer_is_not_trusted() {
    let app =
        TestApp::with_trusted_proxies(TrustedProxies::parse("10.9.9.9").expect("proxy rules"))
            .await;
    let _user = insert_user(&app, "admin", TEST_PASSWORD).await;
    for index in 0..5 {
        let xff = format!("203.0.113.{}", 100 + index);
        let result = call_login(&app, &xff, "ghost", "wrong-password").await;
        assert_eq!(status_of(result), StatusCode::UNAUTHORIZED);
    }
    // Every request was keyed to the real peer (127.0.0.1), so a fresh header value is still blocked.
    assert_api_rate_limited(call_login(&app, "203.0.113.200", "admin", TEST_PASSWORD).await).await;
    app.cleanup().await;
}

// ---- real HTTP through the router ----
// These tests cover the route table and `ConnectInfo` extraction, so a
// regression in router or serve wiring cannot leave the endpoint unthrottled.

struct HttpServer {
    addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl HttpServer {
    async fn start(app: &TestApp) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test listener");
        let addr = listener.local_addr().expect("listener address");
        let router = crate::routes::build_router(app.state.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        Self { addr, task }
    }

    async fn post(
        &self,
        path: &str,
        headers: &[(&str, &str)],
        content_type: &str,
        body: &str,
    ) -> HttpResponse {
        self.request("POST", path, headers, Some((content_type, body)))
            .await
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<(&str, &str)>,
    ) -> HttpResponse {
        let mut request =
            format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some((content_type, body)) = body {
            request.push_str(&format!("Content-Type: {content_type}\r\n"));
            request.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        request.push_str("\r\n");
        if let Some((_, body)) = body {
            request.push_str(body);
        }

        let mut stream = TcpStream::connect(self.addr)
            .await
            .expect("connect to test server");
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read response");
        let text = String::from_utf8_lossy(&raw).into_owned();
        let (head, body) = match text.split_once("\r\n\r\n") {
            Some((head, body)) => (head.to_string(), body.to_string()),
            None => (text, String::new()),
        };
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .expect("HTTP status line");
        let headers = head
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
            .collect();
        HttpResponse {
            status,
            headers,
            body,
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct HttpResponse {
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

fn assert_http_retry_after(response: &HttpResponse, expected_type: &str) {
    let content_type = response.header("content-type").unwrap_or_default();
    assert!(
        content_type.starts_with(expected_type),
        "unexpected content type: {content_type}"
    );
    let retry = response
        .header("retry-after")
        .expect("Retry-After header")
        .parse::<u64>()
        .expect("Retry-After in whole seconds");
    assert!(
        (1..=60).contains(&retry),
        "Retry-After out of range: {retry}"
    );
}

fn assert_http_json_429(response: &HttpResponse) {
    assert_eq!(response.status, 429);
    assert_http_retry_after(response, "application/json");
    let json: serde_json::Value = serde_json::from_str(&response.body).expect("JSON error body");
    assert_eq!(json["code"], 4290);
    assert_eq!(json["statusCode"], 429);
    assert!(
        json["error"]
            .as_str()
            .is_some_and(|message| message.starts_with("E4290:")),
        "unexpected error body: {}",
        response.body
    );
}

fn assert_http_unlock_429(response: &HttpResponse) {
    assert_eq!(response.status, 429);
    assert_http_retry_after(response, "text/html");
    assert!(
        response.body.contains("Too many attempts. Try again in"),
        "retry message missing from unlock page"
    );
}

#[tokio::test]
async fn http_login_returns_429_with_retry_after() {
    let app = TestApp::new().await;
    let _user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let server = HttpServer::start(&app).await;
    let blocked = [("X-Forwarded-For", "203.0.113.90")];
    for _ in 0..5 {
        let response = server
            .post(
                "/api/auth/login",
                &blocked,
                "application/json",
                r#"{"username":"ghost","password":"wrong-password"}"#,
            )
            .await;
        assert_eq!(response.status, 401);
    }
    // Correct credentials from the blocked address still get 429 with Retry-After.
    let body = format!(r#"{{"username":"admin","password":"{TEST_PASSWORD}"}}"#);
    let response = server
        .post("/api/auth/login", &blocked, "application/json", &body)
        .await;
    assert_http_json_429(&response);
    // Another forwarded address signs in normally.
    let response = server
        .post(
            "/api/auth/login",
            &[("X-Forwarded-For", "203.0.113.91")],
            "application/json",
            &body,
        )
        .await;
    assert_eq!(response.status, 200);
    drop(server);
    app.cleanup().await;
}

#[tokio::test]
async fn http_setup_and_register_return_429_with_retry_after() {
    // Setup
    let app = TestApp::new().await;
    let server = HttpServer::start(&app).await;
    let blocked = [("X-Forwarded-For", "203.0.113.92")];
    for _ in 0..10 {
        let response = server
            .post(
                "/api/setup",
                &blocked,
                "application/json",
                r#"{"username":"admin","password":"short"}"#,
            )
            .await;
        assert_eq!(response.status, 400);
    }
    let body = format!(r#"{{"username":"admin","password":"{TEST_PASSWORD}"}}"#);
    let response = server
        .post("/api/setup", &blocked, "application/json", &body)
        .await;
    assert_http_json_429(&response);
    drop(server);
    app.cleanup().await;

    // Registration while enabled
    let app = TestApp::new().await;
    let _user = insert_user(&app, "admin", TEST_PASSWORD).await;
    db::set_setting(&app.state.db, "registration_enabled", "true")
        .await
        .expect("enable registration");
    let server = HttpServer::start(&app).await;
    let blocked = [("X-Forwarded-For", "203.0.113.93")];
    for _ in 0..5 {
        let response = server
            .post(
                "/api/auth/register",
                &blocked,
                "application/json",
                r#"{"username":"member","password":"short"}"#,
            )
            .await;
        assert_eq!(response.status, 400);
    }
    let body = format!(r#"{{"username":"member","password":"{TEST_PASSWORD}"}}"#);
    let response = server
        .post("/api/auth/register", &blocked, "application/json", &body)
        .await;
    assert_http_json_429(&response);
    drop(server);
    app.cleanup().await;
}

#[tokio::test]
async fn http_password_change_and_unlock_return_429_with_retry_after() {
    let app = TestApp::new().await;
    let owner = insert_user(&app, "admin", TEST_PASSWORD).await;
    insert_locked_file(&app, &owner, "locked.png", "open-sesame").await;
    let token: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&owner.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("api token");
    let server = HttpServer::start(&app).await;

    // Password change through PATCH /api/user with a bearer token.
    let auth_header = format!("Bearer {token}");
    let headers = [
        ("X-Forwarded-For", "203.0.113.94"),
        ("Authorization", auth_header.as_str()),
    ];
    for _ in 0..5 {
        let response = server
            .request(
                "PATCH",
                "/api/user",
                &headers,
                Some((
                    "application/json",
                    r#"{"currentPassword":"wrong-password","newPassword":"new-password-456"}"#,
                )),
            )
            .await;
        assert_eq!(response.status, 400);
    }
    let body =
        format!(r#"{{"currentPassword":"{TEST_PASSWORD}","newPassword":"new-password-456"}}"#);
    let response = server
        .request(
            "PATCH",
            "/api/user",
            &headers,
            Some(("application/json", &body)),
        )
        .await;
    assert_http_json_429(&response);

    // File unlock through the public HTML form at /u/{name}/unlock.
    let headers = [("X-Forwarded-For", "203.0.113.95")];
    for _ in 0..10 {
        let response = server
            .post(
                "/u/locked.png/unlock",
                &headers,
                "application/x-www-form-urlencoded",
                "password=wrong-password",
            )
            .await;
        assert_eq!(response.status, 401);
    }
    let response = server
        .post(
            "/u/locked.png/unlock",
            &headers,
            "application/x-www-form-urlencoded",
            "password=open-sesame",
        )
        .await;
    assert_http_unlock_429(&response);
    drop(server);
    app.cleanup().await;
}

// ---- password policy ----

#[test]
fn password_policy_rejects_short_common_and_username_passwords() {
    use crate::util::validate_password_for;
    assert!(validate_password_for("short", "admin").is_err());
    assert!(validate_password_for("123456789", "admin").is_err());
    assert!(validate_password_for("password123", "admin").is_err());
    assert!(validate_password_for("admin-secret-42", "admin").is_err());
    assert!(validate_password_for("aaaaaaaaaaaa", "admin").is_err());
    assert!(validate_password_for("test-password-123", "admin").is_ok());
}

// ---- two-factor authentication ----

async fn call_setup_2fa(
    app: &TestApp,
    user: &AuthUser,
    xff: &str,
    password: &str,
) -> AppResult<Json<crate::models::TwoFactorSetup>> {
    security::setup_two_factor(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(PasswordBody {
            password: password.to_string(),
        }),
    )
    .await
}

async fn call_login_2fa(
    app: &TestApp,
    xff: &str,
    challenge: &str,
    code: &str,
) -> AppResult<Response> {
    auth::login_2fa(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(TwoFactorLoginBody {
            challenge: challenge.to_string(),
            code: code.to_string(),
        }),
    )
    .await
}

async fn json_body(response: Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("read response body");
    serde_json::from_slice(&bytes).expect("JSON response body")
}

fn next_totp_code(secret: &str) -> String {
    // One step ahead of the enable code, so it is inside the accepted drift
    // window and strictly newer than the recorded last-used step.
    let bytes = crate::totp::base32_decode(secret).expect("secret bytes");
    let step = chrono::Utc::now().timestamp() / crate::totp::STEP_SECONDS;
    crate::totp::code_at(&bytes, (step + 1) as u64)
}

#[tokio::test]
async fn two_factor_login_accepts_totp_and_recovery_codes_once() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;

    // Setup checks the current password; a wrong one does nothing.
    let wrong = call_setup_2fa(&app, &user, "203.0.113.120", "wrong-password").await;
    assert_eq!(status_of(wrong), StatusCode::BAD_REQUEST);
    let setup = call_setup_2fa(&app, &user, "203.0.113.120", TEST_PASSWORD)
        .await
        .expect("two-factor setup");
    let secret = setup.0.secret.clone();
    let enable_code = crate::totp::code_now(&secret, chrono::Utc::now()).expect("enable code");
    let enabled = security::enable_two_factor(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        headers_for("203.0.113.120"),
        ApiJson(CodeBody {
            code: enable_code.clone(),
        }),
    )
    .await
    .expect("enable two-factor")
    .0;
    assert_eq!(enabled.recovery_codes.len(), 10);

    // The password step returns a challenge instead of a session.
    let response = call_login(&app, "203.0.113.121", "admin", TEST_PASSWORD)
        .await
        .expect("password step");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers().get(header::SET_COOKIE).is_none(),
        "no session cookie before the second factor"
    );
    let body = json_body(response).await;
    assert_eq!(body["twoFactorRequired"], true);
    let challenge = body["challenge"].as_str().expect("challenge").to_string();

    // A wrong code is refused.
    let bad = call_login_2fa(&app, "203.0.113.121", &challenge, "000000").await;
    assert_eq!(status_of(bad), StatusCode::UNAUTHORIZED);

    // The enable code is already spent, so it cannot be replayed at sign-in.
    let replay_enable = call_login_2fa(&app, "203.0.113.121", &challenge, &enable_code).await;
    assert_eq!(status_of(replay_enable), StatusCode::UNAUTHORIZED);

    // A fresh TOTP code completes the sign-in and sets a session cookie.
    let login_code = next_totp_code(&secret);
    let response = call_login_2fa(&app, "203.0.113.121", &challenge, &login_code)
        .await
        .expect("two-factor login");
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = header_text(&response, header::SET_COOKIE);
    assert!(cookie.starts_with("swoopd_session="), "cookie: {cookie}");
    let body = json_body(response).await;
    assert_eq!(body["user"]["username"], "admin");
    assert!(body["user"]["twoFactorEnabled"].as_bool().unwrap_or(false));

    // The same TOTP code cannot be used a second time.
    let response = call_login(&app, "203.0.113.122", "admin", TEST_PASSWORD)
        .await
        .expect("second password step");
    let challenge2 = json_body(response).await["challenge"]
        .as_str()
        .expect("challenge")
        .to_string();
    let replay = call_login_2fa(&app, "203.0.113.122", &challenge2, &login_code).await;
    assert_eq!(status_of(replay), StatusCode::UNAUTHORIZED);

    // A recovery code works once, then is gone.
    let recovery = enabled.recovery_codes[0].clone();
    let response = call_login_2fa(&app, "203.0.113.122", &challenge2, &recovery)
        .await
        .expect("recovery code login");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!header_text(&response, header::SET_COOKIE).is_empty());
    let response = call_login(&app, "203.0.113.123", "admin", TEST_PASSWORD)
        .await
        .expect("third password step");
    let challenge3 = json_body(response).await["challenge"]
        .as_str()
        .expect("challenge")
        .to_string();
    let reused = call_login_2fa(&app, "203.0.113.123", &challenge3, &recovery).await;
    assert_eq!(status_of(reused), StatusCode::UNAUTHORIZED);

    // A tampered challenge is refused before any code check.
    let tampered = format!("{challenge3}x");
    let forged = call_login_2fa(&app, "203.0.113.123", &tampered, &next_totp_code(&secret)).await;
    assert_eq!(status_of(forged), StatusCode::UNAUTHORIZED);
    app.cleanup().await;
}

#[tokio::test]
async fn two_factor_disable_needs_the_password() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let xff = "203.0.113.170";
    let token_before: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token before");
    let setup = call_setup_2fa(&app, &user, xff, TEST_PASSWORD)
        .await
        .expect("two-factor setup");
    let code = crate::totp::code_now(&setup.0.secret, chrono::Utc::now()).expect("code");
    let _ = security::enable_two_factor(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        headers_for(xff),
        ApiJson(CodeBody { code }),
    )
    .await
    .expect("enable two-factor");
    // Turning 2FA on replaces the API token.
    let token_after_enable: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token after enable");
    assert_ne!(token_after_enable, token_before);
    // Authenticated requests read the user fresh from the database.
    let user = AuthUser(
        fetch_user(&app.state, &user.0.id)
            .await
            .expect("fetch user")
            .expect("user exists"),
    );

    let wrong = security::disable_two_factor(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(PasswordBody {
            password: "wrong-password".into(),
        }),
    )
    .await;
    assert_eq!(status_of(wrong), StatusCode::BAD_REQUEST);

    let response = security::disable_two_factor(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(PasswordBody {
            password: TEST_PASSWORD.into(),
        }),
    )
    .await
    .expect("disable two-factor")
    .into_response();
    assert_eq!(response.status(), StatusCode::OK);
    let enabled: bool = sqlx::query_scalar("SELECT totp_enabled FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("flag");
    assert!(!enabled);
    // Turning 2FA off replaces the API token again.
    let token_after_disable: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token after disable");
    assert_ne!(token_after_disable, token_after_enable);
    app.cleanup().await;
}

#[tokio::test]
async fn admin_cannot_reset_own_two_factor() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let xff = "203.0.113.171";
    let setup = call_setup_2fa(&app, &admin, xff, TEST_PASSWORD)
        .await
        .expect("two-factor setup");
    let code = crate::totp::code_now(&setup.0.secret, chrono::Utc::now()).expect("code");
    let _ = security::enable_two_factor(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_for(xff),
        ApiJson(CodeBody { code }),
    )
    .await
    .expect("enable two-factor");
    let admin_now = fetch_user(&app.state, &admin.0.id)
        .await
        .expect("fetch admin")
        .expect("admin exists");

    // An admin cannot use the user editor to reset their own 2FA.
    let refused = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(admin_now.id.clone()),
        HeaderMap::new(),
        ApiJson(admin::UpdateUserBody {
            disable_2fa: true,
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(refused), StatusCode::BAD_REQUEST);
    let after = fetch_user(&app.state, &admin_now.id)
        .await
        .expect("fetch admin")
        .expect("admin exists");
    assert!(after.two_factor_enabled);
    app.cleanup().await;
}

#[tokio::test]
async fn password_changes_replace_the_api_token() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "member", TEST_PASSWORD).await;
    let original: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("original token");

    // Self-service password change replaces the token.
    let mut headers = headers_for("203.0.113.180");
    headers.insert(header::COOKIE, HeaderValue::from_static("swoopd_session=test"));
    let _ = auth::update_me(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers,
        ApiJson(UpdateMeBody {
            username: None,
            current_password: Some(TEST_PASSWORD.to_string()),
            new_password: Some("new-password-456".to_string()),
        }),
    )
    .await
    .expect("change password");
    let after_self: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token after self change");
    assert_ne!(after_self, original);

    // Admin password reset replaces the token again.
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let _ = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        Path(user.0.id.clone()),
        confirm_headers(&app, &admin.0.id).await,
        ApiJson(admin::UpdateUserBody {
            password: Some("another-password-789".to_string()),
            ..Default::default()
        }),
    )
    .await
    .expect("admin password reset");
    let after_reset: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token after admin reset");
    assert_ne!(after_reset, after_self);

    // Admin 2FA reset also replaces the token.
    sqlx::query("UPDATE users SET totp_enabled = 1, totp_secret = 'JBSWY3DPEHPK3PXP' WHERE id = ?")
        .bind(&user.0.id)
        .execute(&app.state.db)
        .await
        .expect("set 2fa flag");
    let _ = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        Path(user.0.id.clone()),
        confirm_headers(&app, &admin.0.id).await,
        ApiJson(admin::UpdateUserBody {
            disable_2fa: true,
            ..Default::default()
        }),
    )
    .await
    .expect("admin two-factor reset");
    let after_2fa_reset: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token after 2fa reset");
    assert_ne!(after_2fa_reset, after_reset);

    // The stale token is refused; the newest token works.
    let server = HttpServer::start(&app).await;
    let stale = format!("Bearer {original}");
    let response = server
        .request("GET", "/api/auth/me", &[("Authorization", stale.as_str())], None)
        .await;
    assert_eq!(response.status, 401);
    let fresh = format!("Bearer {after_2fa_reset}");
    let response = server
        .request("GET", "/api/auth/me", &[("Authorization", fresh.as_str())], None)
        .await;
    assert_eq!(response.status, 200);
    drop(server);
    app.cleanup().await;
}

// ---- active sessions ----

#[tokio::test]
async fn sessions_can_be_listed_and_revoked() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let token_one = crate::auth::create_session(
        &app.state,
        &user.0.id,
        Some("Browser One"),
        Some("203.0.113.140"),
    )
    .await
    .expect("session one");
    let _token_two = crate::auth::create_session(
        &app.state,
        &user.0.id,
        Some("Browser Two"),
        Some("203.0.113.141"),
    )
    .await
    .expect("session two");
    let mut cookie_headers = HeaderMap::new();
    cookie_headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("swoopd_session={token_one}")).expect("cookie"),
    );

    let list = security::list_sessions(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        cookie_headers.clone(),
    )
    .await
    .expect("list sessions")
    .0;
    assert_eq!(list.len(), 2);
    assert_eq!(list.iter().filter(|session| session.current).count(), 1);
    let other = list.iter().find(|session| !session.current).expect("other session");
    assert_eq!(other.user_agent.as_deref(), Some("Browser Two"));
    assert_eq!(other.ip.as_deref(), Some("203.0.113.141"));

    // Revoke the other session; the current one stays.
    let response = security::revoke_session(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        Path(other.id.clone()),
        cookie_headers.clone(),
    )
    .await
    .expect("revoke session");
    assert_eq!(response.status(), StatusCode::OK);
    let remaining: Vec<String> =
        sqlx::query_scalar("SELECT user_agent FROM sessions WHERE user_id = ?")
            .bind(&user.0.id)
            .fetch_all(&app.state.db)
            .await
            .expect("sessions");
    assert_eq!(remaining, vec!["Browser One".to_string()]);

    // "Sign out other sessions" removes every session except this browser.
    crate::auth::create_session(&app.state, &user.0.id, Some("Browser Three"), None)
        .await
        .expect("third session");
    let result = security::revoke_other_sessions(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        cookie_headers,
    )
    .await
    .expect("revoke other sessions")
    .0;
    assert_eq!(result["revoked"], 1);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("count");
    assert_eq!(count, 1);
    app.cleanup().await;
}

// ---- invite codes ----

#[tokio::test]
async fn invite_codes_allow_registration_while_open_signup_is_off() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    db::set_setting(&app.state.db, "registration_enabled", "false")
        .await
        .expect("disable registration");

    let created = invites::create_invite(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        ApiJson(invites::CreateInviteBody {
            max_uses: Some(1),
            expires_in: None,
        }),
    )
    .await
    .expect("create invite")
    .0;
    assert_eq!(created.uses, 0);
    assert!(created.active);

    // Without an invite, registration stays closed (and is not counted).
    let closed = call_register(&app, "203.0.113.150", "member1", TEST_PASSWORD).await;
    assert_eq!(status_of(closed), StatusCode::FORBIDDEN);
    // An unknown code is refused.
    let bad =
        call_register_with_invite(&app, "203.0.113.150", "member1", TEST_PASSWORD, Some("nope"))
            .await;
    assert_eq!(status_of(bad), StatusCode::FORBIDDEN);
    // A valid code creates the account.
    let response = call_register_with_invite(
        &app,
        "203.0.113.150",
        "member1",
        TEST_PASSWORD,
        Some(&created.code),
    )
    .await
    .expect("register with invite");
    assert_eq!(response.status(), StatusCode::OK);
    // The single use is spent.
    let again = call_register_with_invite(
        &app,
        "203.0.113.151",
        "member2",
        TEST_PASSWORD,
        Some(&created.code),
    )
    .await;
    assert_eq!(status_of(again), StatusCode::FORBIDDEN);
    let uses: i64 = sqlx::query_scalar("SELECT uses FROM invites WHERE id = ?")
        .bind(&created.id)
        .fetch_one(&app.state.db)
        .await
        .expect("uses");
    assert_eq!(uses, 1);
    // With no usable code left, the sign-in page hides invite sign-up.
    let status = auth::setup_status(State(app.state.clone()))
        .await
        .expect("setup status")
        .0;
    assert!(!status.registration_enabled);
    assert!(!status.invite_registration_enabled);
    app.cleanup().await;
}

// ---- optional admin two-factor policy ----

#[tokio::test]
async fn require_admin_2fa_blocks_admins_without_it() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;

    // An admin without 2FA cannot turn the policy on.
    let refused = admin::update_server_settings(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        ApiJson(admin::UpdateServerBody {
            instance_name: Some("Should Not Save".to_string()),
            require_admin_2fa: Some(true),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(refused), StatusCode::BAD_REQUEST);
    // The whole request is refused; the other field was not saved.
    let unchanged = admin::get_server_settings(State(app.state.clone()), AdminUser(admin.0.clone()))
        .await
        .expect("settings")
        .0;
    assert_ne!(unchanged.instance_name, "Should Not Save");
    assert!(!unchanged.require_admin_2fa);

    // Turn on 2FA for the first admin, then enable the policy.
    let setup = call_setup_2fa(&app, &admin, "203.0.113.160", TEST_PASSWORD)
        .await
        .expect("setup");
    let code = crate::totp::code_now(&setup.0.secret, chrono::Utc::now()).expect("code");
    let _ = security::enable_two_factor(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_for("203.0.113.160"),
        ApiJson(CodeBody { code }),
    )
    .await
    .expect("enable two-factor");
    let admin_now = fetch_user(&app.state, &admin.0.id)
        .await
        .expect("fetch admin")
        .expect("admin exists");
    assert!(admin_now.two_factor_enabled);
    let saved = admin::update_server_settings(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        ApiJson(admin::UpdateServerBody {
            require_admin_2fa: Some(true),
            ..Default::default()
        }),
    )
    .await
    .expect("enable policy")
    .0;
    assert!(saved.require_admin_2fa);

    // Another admin without 2FA is blocked from admin routes by the extractor.
    let second = insert_user(&app, "admin2", TEST_PASSWORD).await;
    let token_two: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&second.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("second token");
    let token_one: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&admin_now.id)
        .fetch_one(&app.state.db)
        .await
        .expect("first token");
    let server = HttpServer::start(&app).await;
    let header_two = format!("Bearer {token_two}");
    let response = server
        .request(
            "GET",
            "/api/users",
            &[("Authorization", header_two.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 403);
    let header_one = format!("Bearer {token_one}");
    let response = server
        .request(
            "GET",
            "/api/users",
            &[("Authorization", header_one.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 200);
    drop(server);
    app.cleanup().await;
}

// ---- fresh identity confirmation before high-impact actions ----

#[tokio::test]
async fn high_impact_routes_need_fresh_password_confirmation() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let other = insert_user(&app, "other", TEST_PASSWORD).await;
    let session = crate::auth::create_session(
        &app.state,
        &admin.0.id,
        Some("Test Browser"),
        Some("203.0.113.190"),
    )
    .await
    .expect("session");
    let cookie = format!("swoopd_session={session}");
    let current: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&admin.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("admin token");
    let bearer = format!("Bearer {current}");
    let server = HttpServer::start(&app).await;

    // Cookie sessions and bearer tokens both need the fresh confirmation header.
    for path in ["/api/user/token", "/api/server/backup/export"] {
        let response = server
            .request("GET", path, &[("Cookie", cookie.as_str())], None)
            .await;
        assert_eq!(response.status, 403, "{path}: {}", response.body);
        assert!(response.body.contains("\"code\":2002"), "{}", response.body);
    }
    let response = server
        .post(
            "/api/user/token/rotate",
            &[("Cookie", cookie.as_str())],
            "application/json",
            "{}",
        )
        .await;
    assert_eq!(response.status, 403);
    let response = server
        .request("GET", "/api/user/token", &[("Authorization", bearer.as_str())], None)
        .await;
    assert_eq!(response.status, 403);

    // Expired (too old or too far ahead) and tampered tokens are refused.
    let past = chrono::Utc::now().timestamp() - 5;
    let expired = security::create_confirm_token_until(&app.state, &admin.0.id, past)
        .await
        .expect("expired confirm token");
    let response = server
        .request(
            "GET",
            "/api/user/token",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", expired.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 403, "{}", response.body);
    let far_ahead = chrono::Utc::now().timestamp() + security::CONFIRM_SECONDS + 120;
    let future = security::create_confirm_token_until(&app.state, &admin.0.id, far_ahead)
        .await
        .expect("future confirm token");
    let response = server
        .request(
            "GET",
            "/api/user/token",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", future.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 403, "{}", response.body);
    let tampered = format!(
        "{}x",
        security::create_confirm_token(&app.state, &admin.0.id)
            .await
            .expect("confirm token")
    );
    let response = server
        .request(
            "GET",
            "/api/user/token",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", tampered.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 403);

    // A wrong password fails; the right one returns a short-lived token.
    let response = server
        .post(
            "/api/user/confirm",
            &[("Cookie", cookie.as_str())],
            "application/json",
            r#"{"password":"wrong-password"}"#,
        )
        .await;
    assert_eq!(response.status, 400);
    let confirm_body = format!(r#"{{"password":"{TEST_PASSWORD}"}}"#);
    let response = server
        .post(
            "/api/user/confirm",
            &[("Cookie", cookie.as_str())],
            "application/json",
            &confirm_body,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    let body: serde_json::Value = serde_json::from_str(&response.body).expect("confirm JSON");
    let confirm_token = body["confirmToken"].as_str().expect("confirmToken").to_string();
    assert_eq!(body["expiresIn"], 300);

    // A confirmation token from another account does not unlock this account.
    let other_session = crate::auth::create_session(&app.state, &other.0.id, None, None)
        .await
        .expect("other session");
    let other_cookie = format!("swoopd_session={other_session}");
    let response = server
        .post(
            "/api/user/confirm",
            &[("Cookie", other_cookie.as_str())],
            "application/json",
            &confirm_body,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    let other_body: serde_json::Value =
        serde_json::from_str(&response.body).expect("other confirm JSON");
    let other_token = other_body["confirmToken"].as_str().expect("other token");
    let response = server
        .request(
            "GET",
            "/api/user/token",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", other_token)],
            None,
        )
        .await;
    assert_eq!(response.status, 403);

    // Reveal returns the current token with a valid confirmation.
    let response = server
        .request(
            "GET",
            "/api/user/token",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", confirm_token.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    let body: serde_json::Value = serde_json::from_str(&response.body).expect("token JSON");
    assert_eq!(body["token"].as_str(), Some(current.as_str()));

    // Confirmations are single-use: replaying the same token is refused.
    let response = server
        .request(
            "GET",
            "/api/user/token",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", confirm_token.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 403, "{}", response.body);
    assert!(response.body.contains("\"code\":2002"), "{}", response.body);

    // Rotation needs a new header, then replaces the token.
    let rotate_token = http_confirm_token(&server, &cookie).await;
    let response = server
        .post(
            "/api/user/token/rotate",
            &[("Cookie", cookie.as_str())],
            "application/json",
            "{}",
        )
        .await;
    assert_eq!(response.status, 403);
    let response = server
        .post(
            "/api/user/token/rotate",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", rotate_token.as_str())],
            "application/json",
            "{}",
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    let body: serde_json::Value = serde_json::from_str(&response.body).expect("rotate JSON");
    let rotated = body["token"].as_str().expect("rotated token");
    assert_ne!(rotated, current);
    let stored: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&admin.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("stored token");
    assert_eq!(stored, rotated);

    // Backup export needs a fresh header and returns a tar archive.
    let export_token = http_confirm_token(&server, &cookie).await;
    let response = server
        .request(
            "GET",
            "/api/server/backup/export",
            &[("Cookie", cookie.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 403);
    let response = server
        .request(
            "GET",
            "/api/server/backup/export",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", export_token.as_str())],
            None,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    assert_eq!(response.header("content-type"), Some("application/x-tar"));
    assert!(response.body.contains("manifest.json"));

    // Backup import checks confirmation before it reads the upload: without the
    // header it refuses, and with it a bad archive reaches normal validation.
    let boundary = "----swoopd-test-boundary";
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let form = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"bad.tar\"\r\nContent-Type: application/x-tar\r\n\r\nnot a tar\r\n--{boundary}--\r\n"
    );
    let import_token = http_confirm_token(&server, &cookie).await;
    let response = server
        .post(
            "/api/server/backup/import",
            &[("Cookie", cookie.as_str())],
            &content_type,
            &form,
        )
        .await;
    assert_eq!(response.status, 403, "{}", response.body);
    let response = server
        .post(
            "/api/server/backup/import",
            &[("Cookie", cookie.as_str()), ("X-Swoopd-Confirm", import_token.as_str())],
            &content_type,
            &form,
        )
        .await;
    assert_eq!(response.status, 400, "{}", response.body);
    drop(server);
    app.cleanup().await;
}

#[tokio::test]
async fn user_resets_need_fresh_confirmation_and_two_factor_when_on() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let target = insert_user(&app, "member", TEST_PASSWORD).await;
    let xff = "203.0.113.191";
    let setup = call_setup_2fa(&app, &admin, xff, TEST_PASSWORD)
        .await
        .expect("two-factor setup");
    let secret = setup.0.secret.clone();
    let enable_code = crate::totp::code_now(&secret, chrono::Utc::now()).expect("enable code");
    let _ = security::enable_two_factor(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_for(xff),
        ApiJson(CodeBody { code: enable_code }),
    )
    .await
    .expect("enable two-factor");
    let admin_now = fetch_user(&app.state, &admin.0.id)
        .await
        .expect("fetch admin")
        .expect("admin exists");
    sqlx::query("UPDATE users SET totp_enabled = 1, totp_secret = 'JBSWY3DPEHPK3PXP' WHERE id = ?")
        .bind(&target.0.id)
        .execute(&app.state.db)
        .await
        .expect("set target 2fa");

    // With 2FA on, a fresh authenticator code is required and works once.
    let missing_code = security::confirm_identity(
        State(app.state.clone()),
        AuthUser(admin_now.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(ConfirmIdentityBody {
            password: TEST_PASSWORD.to_string(),
            code: None,
        }),
    )
    .await;
    assert_eq!(status_of(missing_code), StatusCode::BAD_REQUEST);
    let wrong_code = security::confirm_identity(
        State(app.state.clone()),
        AuthUser(admin_now.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(ConfirmIdentityBody {
            password: TEST_PASSWORD.to_string(),
            code: Some("000000".to_string()),
        }),
    )
    .await;
    assert_eq!(status_of(wrong_code), StatusCode::BAD_REQUEST);
    let step_code = next_totp_code(&secret);
    let confirmed = security::confirm_identity(
        State(app.state.clone()),
        AuthUser(admin_now.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(ConfirmIdentityBody {
            password: TEST_PASSWORD.to_string(),
            code: Some(step_code.clone()),
        }),
    )
    .await
    .expect("confirm identity")
    .0;
    assert!(!confirmed.confirm_token.is_empty());
    let replay = security::confirm_identity(
        State(app.state.clone()),
        AuthUser(admin_now.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(ConfirmIdentityBody {
            password: TEST_PASSWORD.to_string(),
            code: Some(step_code),
        }),
    )
    .await;
    assert_eq!(status_of(replay), StatusCode::BAD_REQUEST);

    // A role/quota-only edit does not reset credentials and needs no confirmation.
    let edited = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        HeaderMap::new(),
        ApiJson(admin::UpdateUserBody {
            quota_bytes: Some(50 * 1024 * 1024),
            ..Default::default()
        }),
    )
    .await
    .expect("quota edit")
    .0;
    assert_eq!(edited.quota_bytes, Some(50 * 1024 * 1024));

    // Password and 2FA resets are refused without a fresh confirmation, and
    // neither the target's password nor their 2FA state changes.
    let hash_before: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(&target.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("password hash before");
    let refused_password = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        HeaderMap::new(),
        ApiJson(admin::UpdateUserBody {
            password: Some("new-password-456".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(refused_password), StatusCode::FORBIDDEN);
    let refused_2fa = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        HeaderMap::new(),
        ApiJson(admin::UpdateUserBody {
            disable_2fa: true,
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(refused_2fa), StatusCode::FORBIDDEN);
    let hash_after_refused: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
            .bind(&target.0.id)
            .fetch_one(&app.state.db)
            .await
            .expect("password hash after refusal");
    assert_eq!(hash_after_refused, hash_before);
    let still_on: bool = sqlx::query_scalar("SELECT totp_enabled FROM users WHERE id = ?")
        .bind(&target.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("2fa flag after refusal");
    assert!(still_on);

    // A confirmation token from another account does not unlock the reset.
    let other_token = security::create_confirm_token(&app.state, &target.0.id)
        .await
        .expect("token");
    let refused_other = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        headers_with_confirm(&other_token),
        ApiJson(admin::UpdateUserBody {
            password: Some("new-password-456".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(refused_other), StatusCode::FORBIDDEN);

    // With the admin's own fresh confirmation, password and 2FA reset together.
    let reset = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        confirm_headers(&app, &admin_now.id).await,
        ApiJson(admin::UpdateUserBody {
            password: Some("new-password-456".to_string()),
            disable_2fa: true,
            ..Default::default()
        }),
    )
    .await
    .expect("reset member")
    .0;
    assert!(!reset.two_factor_enabled);
    let hash_after: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(&target.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("password hash after reset");
    assert_ne!(hash_after, hash_before);
    assert!(crate::auth::verify_password("new-password-456".to_string(), hash_after).await);
    let off: bool = sqlx::query_scalar("SELECT totp_enabled FROM users WHERE id = ?")
        .bind(&target.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("2fa flag after reset");
    assert!(!off);

    // A rejected new password never leaves quota changes behind, and does not
    // spend the single-use confirmation: a valid retry works with the same token.
    let retry_headers = confirm_headers(&app, &admin_now.id).await;
    let rejected = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        retry_headers.clone(),
        ApiJson(admin::UpdateUserBody {
            quota_bytes: Some(999 * 1024 * 1024),
            password: Some("member-secret-123".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(rejected), StatusCode::BAD_REQUEST);
    let after_rejected = fetch_user(&app.state, &target.0.id)
        .await
        .expect("fetch target")
        .expect("target exists");
    assert_eq!(after_rejected.quota_bytes, Some(50 * 1024 * 1024));
    let rejected_quota = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        retry_headers.clone(),
        ApiJson(admin::UpdateUserBody {
            quota_bytes: Some(0),
            password: Some("fresh-password-456".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(rejected_quota), StatusCode::BAD_REQUEST);
    let retried = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(target.0.id.clone()),
        retry_headers,
        ApiJson(admin::UpdateUserBody {
            quota_bytes: Some(75 * 1024 * 1024),
            password: Some("fresh-password-456".to_string()),
            ..Default::default()
        }),
    )
    .await
    .expect("retry with the same confirmation")
    .0;
    assert_eq!(retried.quota_bytes, Some(75 * 1024 * 1024));

    // A password reset for a user without 2FA still needs confirmation.
    let plain = insert_user(&app, "plain", TEST_PASSWORD).await;
    let refused_plain = admin::update_user(
        State(app.state.clone()),
        AdminUser(admin_now.clone()),
        Path(plain.0.id.clone()),
        HeaderMap::new(),
        ApiJson(admin::UpdateUserBody {
            password: Some("another-password-789".to_string()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(status_of(refused_plain), StatusCode::FORBIDDEN);
    app.cleanup().await;
}

#[tokio::test]
async fn confirmation_tokens_work_once_and_follow_credential_changes() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let token = security::create_confirm_token(&app.state, &admin.0.id)
        .await
        .expect("confirm token");
    let first = auth::get_token(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_with_confirm(&token),
    )
    .await;
    assert!(first.is_ok());
    let replay = auth::get_token(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_with_confirm(&token),
    )
    .await;
    assert_eq!(status_of(replay), StatusCode::FORBIDDEN);

    // A token stops working after the account's password changes.
    let before_password = security::create_confirm_token(&app.state, &admin.0.id)
        .await
        .expect("confirm token");
    let changed = cheap_hash("changed-password-123").await;
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(changed)
        .bind(&admin.0.id)
        .execute(&app.state.db)
        .await
        .expect("change password hash");
    let refused = auth::get_token(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_with_confirm(&before_password),
    )
    .await;
    assert_eq!(status_of(refused), StatusCode::FORBIDDEN);

    // A token stops working after two-factor login is turned on.
    let before_two_factor = security::create_confirm_token(&app.state, &admin.0.id)
        .await
        .expect("confirm token");
    sqlx::query(
        "UPDATE users SET totp_enabled = 1, totp_secret = 'JBSWY3DPEHPK3PXP' WHERE id = ?",
    )
    .bind(&admin.0.id)
    .execute(&app.state.db)
    .await
    .expect("turn on two-factor");
    let refused = auth::get_token(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_with_confirm(&before_two_factor),
    )
    .await;
    assert_eq!(status_of(refused), StatusCode::FORBIDDEN);

    // A token issued after the change works.
    let after_change = security::create_confirm_token(&app.state, &admin.0.id)
        .await
        .expect("confirm token");
    let allowed = auth::get_token(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        headers_with_confirm(&after_change),
    )
    .await;
    assert!(allowed.is_ok());
    app.cleanup().await;
}

#[tokio::test]
async fn identity_confirmation_is_rate_limited() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let other = insert_user(&app, "other", TEST_PASSWORD).await;

    // Five wrong passwords from one address block that address for a minute.
    for _ in 0..5 {
        let result = security::confirm_identity(
            State(app.state.clone()),
            AuthUser(admin.0.clone()),
            ConnectInfo(peer()),
            headers_for("203.0.113.192"),
            ApiJson(ConfirmIdentityBody {
                password: "wrong-password".to_string(),
                code: None,
            }),
        )
        .await;
        assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
    }
    let blocked = security::confirm_identity(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.192"),
        ApiJson(ConfirmIdentityBody {
            password: TEST_PASSWORD.to_string(),
            code: None,
        }),
    )
    .await;
    assert_eq!(status_of(blocked), StatusCode::TOO_MANY_REQUESTS);

    // The per-account limit also stops guessing from many addresses.
    for ip in 193..=196 {
        let xff = format!("203.0.113.{ip}");
        for _ in 0..5 {
            let result = security::confirm_identity(
                State(app.state.clone()),
                AuthUser(other.0.clone()),
                ConnectInfo(peer()),
                headers_for(&xff),
                ApiJson(ConfirmIdentityBody {
                    password: "wrong-password".to_string(),
                    code: None,
                }),
            )
            .await;
            assert_eq!(status_of(result), StatusCode::BAD_REQUEST);
        }
    }
    let blocked_account = security::confirm_identity(
        State(app.state.clone()),
        AuthUser(other.0.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.197"),
        ApiJson(ConfirmIdentityBody {
            password: TEST_PASSWORD.to_string(),
            code: None,
        }),
    )
    .await;
    assert_eq!(status_of(blocked_account), StatusCode::TOO_MANY_REQUESTS);
    app.cleanup().await;
}

// ---- CSRF origin guard and security headers through the router ----

#[tokio::test]
async fn http_rejects_cross_origin_writes_and_sets_security_headers() {
    let app = TestApp::new().await;
    let server = HttpServer::start(&app).await;
    let login = r#"{"username":"ghost","password":"wrong-password"}"#;

    // A foreign Origin is refused before the handler runs.
    let response = server
        .post(
            "/api/auth/login",
            &[("Origin", "https://evil.example"), ("X-Forwarded-For", "203.0.113.130")],
            "application/json",
            login,
        )
        .await;
    assert_eq!(response.status, 403);
    // Fetch metadata alone also blocks a cross-site write.
    let response = server
        .post(
            "/api/auth/login",
            &[("Sec-Fetch-Site", "cross-site"), ("X-Forwarded-For", "203.0.113.130")],
            "application/json",
            login,
        )
        .await;
    assert_eq!(response.status, 403);
    // The same origin reaches the handler (401 for a wrong sign-in).
    let response = server
        .post(
            "/api/auth/login",
            &[("Origin", "http://localhost"), ("X-Forwarded-For", "203.0.113.130")],
            "application/json",
            login,
        )
        .await;
    assert_eq!(response.status, 401);

    // API responses over HTTPS carry HSTS and never allow caching.
    let response = server
        .request(
            "GET",
            "/api/healthcheck",
            &[("X-Forwarded-Proto", "https")],
            None,
        )
        .await;
    assert_eq!(response.status, 200);
    assert!(response
        .header("strict-transport-security")
        .is_some_and(|value| value.starts_with("max-age=63072000")));
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(response.header("x-frame-options"), Some("DENY"));
    assert_eq!(
        response.header("referrer-policy"),
        Some("strict-origin-when-cross-origin")
    );
    assert!(response.header("permissions-policy").is_some());
    assert_eq!(response.header("cross-origin-opener-policy"), Some("same-origin"));
    assert_eq!(response.header("cache-control"), Some("no-store"));

    // Plain HTTP does not send HSTS.
    let response = server.request("GET", "/api/healthcheck", &[], None).await;
    assert!(response.header("strict-transport-security").is_none());

    // HTML pages get a CSP that blocks framing and upgrades requests over HTTPS.
    let response = server
        .request("GET", "/", &[("X-Forwarded-Proto", "https")], None)
        .await;
    let csp = response
        .header("content-security-policy")
        .unwrap_or_default();
    assert!(csp.contains("frame-ancestors 'none'"), "csp: {csp}");
    assert!(csp.contains("upgrade-insecure-requests"), "csp: {csp}");
    drop(server);
    app.cleanup().await;
}

async fn call_register_full(
    app: &TestApp,
    xff: &str,
    username: &str,
    password: &str,
    email: Option<&str>,
    accept_terms: bool,
) -> AppResult<Response> {
    auth::register(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for(xff),
        ApiJson(RegisterBody {
            username: username.to_string(),
            password: password.to_string(),
            invite: None,
            email: email.map(str::to_string),
            accept_terms,
        }),
    )
    .await
}

async fn make_member(app: &TestApp, username: &str, password: &str) -> AuthUser {
    let user = insert_user(app, username, password).await;
    sqlx::query("UPDATE users SET role = 'user' WHERE id = ?")
        .bind(&user.0.id)
        .execute(&app.state.db)
        .await
        .expect("set member role");
    let user = fetch_user(&app.state, &user.0.id)
        .await
        .expect("fetch member")
        .expect("member exists");
    AuthUser(user)
}

#[tokio::test]
async fn registration_requires_terms_and_stores_optional_email() {
    let app = TestApp::new().await;
    let response = auth::setup(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.10"),
        ApiJson(SetupBody {
            username: "admin".to_string(),
            password: TEST_PASSWORD.to_string(),
            instance_name: Some("Acme Files".to_string()),
            registration_enabled: Some(true),
            contact_email: Some("Help@Acme.Example".to_string()),
        }),
    )
    .await
    .expect("setup");
    assert_eq!(response.status(), StatusCode::OK);
    let info = legal::get_legal(State(app.state.clone()))
        .await
        .expect("legal info")
        .0;
    assert_eq!(info.instance_name, "Acme Files");
    assert_eq!(info.operator_name, "Acme Files");
    assert_eq!(info.contact_email.as_deref(), Some("help@acme.example"));
    assert!(!info.email_enabled);
    assert!(info.terms_text.contains("Acme Files"), "{}", info.terms_text);
    assert!(info.terms_text.contains("help@acme.example"), "{}", info.terms_text);
    assert!(info.privacy_text.contains("help@acme.example"), "{}", info.privacy_text);
    assert!(info.updated_at.is_none());

    // Terms must be accepted.
    let error = call_register_full(
        &app,
        "203.0.113.11",
        "alice",
        TEST_PASSWORD,
        Some("Alice@Example.com"),
        false,
    )
    .await
    .expect_err("terms required");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);

    // Invalid email is refused.
    let error = call_register_full(
        &app,
        "203.0.113.12",
        "alice",
        TEST_PASSWORD,
        Some("not-an-email"),
        true,
    )
    .await
    .expect_err("invalid email");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);

    let response = call_register_full(
        &app,
        "203.0.113.13",
        "alice",
        TEST_PASSWORD,
        Some("Alice@Example.com"),
        true,
    )
    .await
    .expect("register alice");
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["user"]["email"], "alice@example.com");
    assert_eq!(body["user"]["emailVerified"], false);
    let accepted: Option<String> =
        sqlx::query_scalar("SELECT terms_accepted_at FROM users WHERE username = 'alice'")
            .fetch_one(&app.state.db)
            .await
            .expect("terms acceptance");
    assert!(accepted.is_some());

    // Duplicate email, different case, is refused.
    let error = call_register_full(
        &app,
        "203.0.113.14",
        "bob",
        TEST_PASSWORD,
        Some("alice@example.com"),
        true,
    )
    .await
    .expect_err("duplicate email");
    assert_eq!(error.into_response().status(), StatusCode::CONFLICT);

    // Email stays optional.
    let response = call_register_full(&app, "203.0.113.15", "bob", TEST_PASSWORD, None, true)
        .await
        .expect("register bob");
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert!(body["user"]["email"].is_null());
    app.cleanup().await;
}

#[tokio::test]
async fn email_change_and_verification_token_flow() {
    let app = TestApp::with_offline_mail().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    // Changing the email needs a fresh identity confirmation.
    let error = account::update_email(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.19"),
        ApiJson(account::EmailBody {
            email: "Owner@Example.com".to_string(),
        }),
    )
    .await
    .expect_err("email change needs confirmation");
    assert_eq!(error.into_response().status(), StatusCode::FORBIDDEN);

    let updated = account::update_email(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        confirmed_headers(&app, &user.0.id, "203.0.113.20").await,
        ApiJson(account::EmailBody {
            email: "Owner@Example.com".to_string(),
        }),
    )
    .await
    .expect("update email")
    .0;
    assert_eq!(updated.email.as_deref(), Some("owner@example.com"));
    assert!(!updated.email_verified);

    // Changing the address starts a hashed verification token.
    let rows: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT token_hash, kind, email, expires_at FROM auth_tokens WHERE user_id = ?",
    )
    .bind(&user.0.id)
    .fetch_all(&app.state.db)
    .await
    .expect("tokens");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "verify_email");
    assert_eq!(rows[0].2.as_deref(), Some("owner@example.com"));
    assert_eq!(rows[0].0.len(), 64);
    assert!(rows[0].0.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(rows[0].3 > now_iso());

    let token = account::issue_token(
        &app.state,
        &user.0.id,
        "verify_email",
        "owner@example.com",
        24,
    )
    .await
    .expect("verification token");
    let stored: String = sqlx::query_scalar(
        "SELECT token_hash FROM auth_tokens WHERE user_id = ? AND kind = 'verify_email'",
    )
    .bind(&user.0.id)
    .fetch_one(&app.state.db)
    .await
    .expect("stored token hash");
    assert_ne!(stored, token);
    assert!(!stored.contains(&token));

    let response = account::verify_email(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.21"),
        ApiJson(account::TokenBody {
            token: token.clone(),
        }),
    )
    .await
    .expect("verify email")
    .0;
    assert_eq!(response["success"], true);
    let verified = fetch_user(&app.state, &user.0.id)
        .await
        .expect("fetch user")
        .expect("user exists");
    assert!(verified.email_verified);

    // The link works only once.
    let error = account::verify_email(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.22"),
        ApiJson(account::TokenBody { token }),
    )
    .await
    .expect_err("used link");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);

    // Clearing the email removes the address and every pending link.
    let _unused_verify = account::issue_token(
        &app.state,
        &user.0.id,
        "verify_email",
        "owner@example.com",
        24,
    )
    .await
    .expect("verification token");
    let _unused_reset = account::issue_token(
        &app.state,
        &user.0.id,
        "reset_password",
        "owner@example.com",
        1,
    )
    .await
    .expect("reset token");
    let cleared = account::update_email(
        State(app.state.clone()),
        AuthUser(verified),
        ConnectInfo(peer()),
        confirmed_headers(&app, &user.0.id, "203.0.113.20").await,
        ApiJson(account::EmailBody {
            email: String::new(),
        }),
    )
    .await
    .expect("clear email")
    .0;
    assert!(cleared.email.is_none());
    assert!(!cleared.email_verified);
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auth_tokens WHERE user_id = ?")
        .bind(&user.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("remaining tokens");
    assert_eq!(remaining, 0);
    app.cleanup().await;
}

#[tokio::test]
async fn password_reset_disabled_without_mail_and_reset_flow_replaces_sessions() {
    let app = TestApp::new().await;
    let error = auth::forgot_password(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.30"),
        ApiJson(ForgotBody {
            email: "admin@example.com".to_string(),
        }),
    )
    .await
    .expect_err("email off");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);

    // With mail configured, reset requests answer the same way for known and
    // unknown addresses, and only known addresses get a token.
    let mail_app = TestApp::with_offline_mail().await;
    let mail_user = insert_user(&mail_app, "admin", TEST_PASSWORD).await;
    sqlx::query("UPDATE users SET email = 'admin@example.com', email_verified = 1 WHERE id = ?")
        .bind(&mail_user.0.id)
        .execute(&mail_app.state.db)
        .await
        .expect("set email");
    for (xff, address) in [
        ("203.0.113.31", "Admin@Example.com"),
        ("203.0.113.32", "nobody@example.com"),
    ] {
        let result = auth::forgot_password(
            State(mail_app.state.clone()),
            ConnectInfo(peer()),
            headers_for(xff),
            ApiJson(ForgotBody {
                email: address.to_string(),
            }),
        )
        .await
        .expect("forgot response")
        .0;
        assert_eq!(result["success"], true);
    }
    let reset_tokens: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auth_tokens WHERE user_id = ? AND kind = 'reset_password'",
    )
    .bind(&mail_user.0.id)
    .fetch_one(&mail_app.state.db)
    .await
    .expect("reset token count");
    assert_eq!(reset_tokens, 1);

    // Unverified addresses never receive reset tokens, but the answer is the same.
    let unverified = insert_user(&mail_app, "unverified", TEST_PASSWORD).await;
    sqlx::query("UPDATE users SET email = 'unverified@example.com', email_verified = 0 WHERE id = ?")
        .bind(&unverified.0.id)
        .execute(&mail_app.state.db)
        .await
        .expect("set unverified email");
    let result = auth::forgot_password(
        State(mail_app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.33"),
        ApiJson(ForgotBody {
            email: "unverified@example.com".to_string(),
        }),
    )
    .await
    .expect("forgot response for unverified")
    .0;
    assert_eq!(result["success"], true);
    let unverified_tokens: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auth_tokens WHERE user_id = ? AND kind = 'reset_password'",
    )
    .bind(&unverified.0.id)
    .fetch_one(&mail_app.state.db)
    .await
    .expect("unverified token count");
    assert_eq!(unverified_tokens, 0);
    mail_app.cleanup().await;

    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    sqlx::query("UPDATE users SET email = 'admin@example.com', email_verified = 1 WHERE id = ?")
        .bind(&admin.0.id)
        .execute(&app.state.db)
        .await
        .expect("set email");
    let old_api_token: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&admin.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("old api token");
    let _old_session = crate::auth::create_session(
        &app.state,
        &admin.0.id,
        Some("Old Browser"),
        Some("203.0.113.33"),
    )
    .await
    .expect("old session");
    let token = account::issue_token(
        &app.state,
        &admin.0.id,
        "reset_password",
        "admin@example.com",
        1,
    )
    .await
    .expect("reset token");
    let new_password = "new-password-456";
    let response = auth::reset_password(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.34"),
        ApiJson(ResetBody {
            token: token.clone(),
            password: new_password.to_string(),
        }),
    )
    .await
    .expect("reset password");
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["success"], true);
    let new_api_token: String = sqlx::query_scalar("SELECT api_token FROM users WHERE id = ?")
        .bind(&admin.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("new api token");
    assert_ne!(new_api_token, old_api_token);

    // A reset signs nobody in and ends the old session.
    let sessions_after_reset: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = ?")
            .bind(&admin.0.id)
            .fetch_one(&app.state.db)
            .await
            .expect("session count after reset");
    assert_eq!(sessions_after_reset, 0);

    // The old password fails, and the new one signs in with one fresh session.
    assert_eq!(
        call_login(&app, "203.0.113.35", "admin", TEST_PASSWORD)
            .await
            .expect_err("old password")
            .into_response()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let login = call_login(&app, "203.0.113.36", "admin", new_password)
        .await
        .expect("new password login");
    assert_eq!(login.status(), StatusCode::OK);
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = ?")
        .bind(&admin.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("session count");
    assert_eq!(sessions, 1);
    let remaining_tokens: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auth_tokens WHERE user_id = ?")
            .bind(&admin.0.id)
            .fetch_one(&app.state.db)
            .await
            .expect("remaining tokens");
    assert_eq!(remaining_tokens, 0);

    // The same link cannot be used again.
    let error = auth::reset_password(
        State(app.state.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.37"),
        ApiJson(ResetBody {
            token,
            password: "another-password-789".to_string(),
        }),
    )
    .await
    .expect_err("used reset link");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);
    app.cleanup().await;
}

#[tokio::test]
async fn admin_edits_legal_pages_and_blank_restores_defaults() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let settings = admin::update_server_settings(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        ApiJson(UpdateServerBody {
            instance_name: None,
            registration_enabled: None,
            default_quota_bytes: None,
            clear_default_quota: false,
            require_admin_2fa: None,
            operator_name: Some("Acme Hosting".to_string()),
            contact_email: Some("Help@Acme.Example".to_string()),
            terms_text: Some("Short custom terms.".to_string()),
            privacy_text: Some(String::new()),
        }),
    )
    .await
    .expect("update legal")
    .0;
    assert_eq!(settings.operator_name, "Acme Hosting");
    assert_eq!(settings.contact_email.as_deref(), Some("help@acme.example"));
    assert_eq!(settings.terms_text, "Short custom terms.");
    assert_eq!(settings.privacy_text, "");
    assert!(settings.legal_updated_at.is_some());
    assert!(!settings.email_enabled);

    let info = legal::get_legal(State(app.state.clone()))
        .await
        .expect("legal info")
        .0;
    assert_eq!(info.operator_name, "Acme Hosting");
    assert_eq!(info.terms_text, "Short custom terms.");
    assert!(info.privacy_text.contains("Acme Hosting"), "{}", info.privacy_text);
    assert!(info.privacy_text.contains("help@acme.example"), "{}", info.privacy_text);
    assert_eq!(info.updated_at, settings.legal_updated_at);

    // A bad contact email is refused and the saved value stays.
    let error = admin::update_server_settings(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        ApiJson(UpdateServerBody {
            instance_name: None,
            registration_enabled: None,
            default_quota_bytes: None,
            clear_default_quota: false,
            require_admin_2fa: None,
            operator_name: None,
            contact_email: Some("bad".to_string()),
            terms_text: Some("Never saved".to_string()),
            privacy_text: None,
        }),
    )
    .await
    .expect_err("invalid contact email");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);
    let after = legal::get_legal(State(app.state.clone()))
        .await
        .expect("legal info")
        .0;
    assert_eq!(after.contact_email.as_deref(), Some("help@acme.example"));
    assert_eq!(after.terms_text, "Short custom terms.");

    // Blank values clear the settings and bring back the built-in templates.
    let reset = admin::update_server_settings(
        State(app.state.clone()),
        AdminUser(admin.0.clone()),
        ApiJson(UpdateServerBody {
            instance_name: None,
            registration_enabled: None,
            default_quota_bytes: None,
            clear_default_quota: false,
            require_admin_2fa: None,
            operator_name: Some(String::new()),
            contact_email: Some(String::new()),
            terms_text: Some(String::new()),
            privacy_text: Some(String::new()),
        }),
    )
    .await
    .expect("reset legal")
    .0;
    assert_eq!(reset.operator_name, "");
    assert!(reset.contact_email.is_none());
    assert_eq!(reset.terms_text, "");
    assert_eq!(reset.privacy_text, "");
    let defaults = legal::get_legal(State(app.state.clone()))
        .await
        .expect("legal info")
        .0;
    assert_eq!(defaults.operator_name, "Swoopd");
    assert!(defaults.contact_email.is_none());
    assert!(defaults.terms_text.contains("Swoopd"), "{}", defaults.terms_text);
    assert!(defaults.privacy_text.contains("privacy"), "{}", defaults.privacy_text);
    app.cleanup().await;
}

#[tokio::test]
async fn account_export_and_delete_need_confirmation_and_keep_last_admin() {
    let app = TestApp::new().await;
    let admin = insert_user(&app, "admin", TEST_PASSWORD).await;
    let member = make_member(&app, "member", TEST_PASSWORD).await;

    // Attach a stored file and a personal event to the member.
    let file_name = "memberfile1.png";
    sqlx::query(
        "INSERT INTO files (id, user_id, folder_id, name, original_name, extension, mime, size, created_at) \
         VALUES ('f_export', ?, NULL, ?, 'hello.txt', 'txt', 'text/plain', 12, ?)",
    )
    .bind(&member.0.id)
    .bind(file_name)
    .bind(now_iso())
    .execute(&app.state.db)
    .await
    .expect("insert file");
    let file_path = app.state.config.uploads_dir.join(file_name);
    std::fs::write(&file_path, b"hello world!").expect("write upload");
    crate::events::record(
        &app.state.db,
        Some((&member.0.id, &member.0.username)),
        "test",
        "Personal event",
    )
    .await;

    // Account export needs a fresh confirmation.
    let error = account::export_account(
        State(app.state.clone()),
        AuthUser(member.0.clone()),
        HeaderMap::new(),
    )
    .await
    .expect_err("export needs confirmation");
    let response = error.into_response();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(body_string(response).await.contains("\"code\":2002"));

    let response = account::export_account(
        State(app.state.clone()),
        AuthUser(member.0.clone()),
        confirm_headers(&app, &member.0.id).await,
    )
    .await
    .expect("export account");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_text(&response, header::CONTENT_DISPOSITION).ends_with(".tar\""));
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .expect("read archive");
    let archive = String::from_utf8_lossy(&bytes);
    assert!(archive.contains("account.json"), "archive lacks account.json");
    assert!(archive.contains("member"), "archive lacks the username");
    assert!(archive.contains("hello.txt"), "archive lacks the file record");
    assert!(archive.contains("memberfile1.png"), "archive lacks the stored file");
    assert!(archive.contains("hello world!"), "archive lacks file content");

    // Deletion needs the right word and a fresh confirmation.
    let error = account::delete_account(
        State(app.state.clone()),
        AuthUser(member.0.clone()),
        confirm_headers(&app, &member.0.id).await,
        ApiJson(account::DeleteAccountBody {
            confirm: "delete".to_string(),
        }),
    )
    .await
    .expect_err("wrong confirmation word");
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);
    let error = account::delete_account(
        State(app.state.clone()),
        AuthUser(member.0.clone()),
        HeaderMap::new(),
        ApiJson(account::DeleteAccountBody {
            confirm: "DELETE".to_string(),
        }),
    )
    .await
    .expect_err("delete needs confirmation");
    assert_eq!(error.into_response().status(), StatusCode::FORBIDDEN);

    let _ = account::issue_token(
        &app.state,
        &member.0.id,
        "reset_password",
        "member@example.com",
        1,
    )
    .await
    .expect("token before delete");
    let response = account::delete_account(
        State(app.state.clone()),
        AuthUser(member.0.clone()),
        confirm_headers(&app, &member.0.id).await,
        ApiJson(account::DeleteAccountBody {
            confirm: "DELETE".to_string(),
        }),
    )
    .await
    .expect("delete account");
    assert_eq!(response.status(), StatusCode::OK);
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE id = ?")
        .bind(&member.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("user count");
    assert_eq!(users, 0);
    assert!(!file_path.exists(), "deleted account left its upload on disk");
    let tokens: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auth_tokens WHERE user_id = ?")
        .bind(&member.0.id)
        .fetch_one(&app.state.db)
        .await
        .expect("token count");
    assert_eq!(tokens, 0);
    let linked_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM events WHERE summary = 'Personal event' AND user_id IS NOT NULL",
    )
    .fetch_one(&app.state.db)
    .await
    .expect("event count");
    assert_eq!(linked_events, 0);
    let kept_events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE summary = 'Personal event'")
            .fetch_one(&app.state.db)
            .await
            .expect("event count");
    assert_eq!(kept_events, 1);

    // The last admin cannot delete itself, even with a valid confirmation.
    let error = account::delete_account(
        State(app.state.clone()),
        AuthUser(admin.0.clone()),
        confirm_headers(&app, &admin.0.id).await,
        ApiJson(account::DeleteAccountBody {
            confirm: "DELETE".to_string(),
        }),
    )
    .await
    .expect_err("last admin");
    let response = error.into_response();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(body_string(response).await.to_lowercase().contains("last admin"));
    let admins: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
        .fetch_one(&app.state.db)
        .await
        .expect("admin count");
    assert_eq!(admins, 1);
    app.cleanup().await;
}

#[tokio::test]
async fn custom_domain_starts_unverified_and_needs_dns_check() {
    let app = TestApp::new().await;
    let user = insert_user(&app, "admin", TEST_PASSWORD).await;
    let added = bio::add_domain(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        headers_for("203.0.113.60"),
        ApiJson(DomainBody {
            hostname: "Links.Example.com".to_string(),
        }),
    )
    .await
    .expect("add domain")
    .0;
    assert_eq!(added.domains.len(), 1);
    let domain = &added.domains[0];
    assert_eq!(domain.hostname, "links.example.com");
    assert!(!domain.verified);
    assert!(domain.verified_at.is_none());
    assert_eq!(domain.verification_token.len(), 32);
    let domain_id = domain.id.clone();

    // Unverified domains get no certificate and serve no page.
    assert_eq!(
        status_of(
            bio::domain_check(
                State(app.state.clone()),
                Query(DomainCheckQuery {
                    domain: Some("links.example.com".to_string()),
                }),
            )
            .await
        ),
        StatusCode::NOT_FOUND
    );
    let mut host_headers = HeaderMap::new();
    host_headers.insert(header::HOST, HeaderValue::from_static("links.example.com"));
    assert_eq!(
        status_of(bio::resolve_domain(State(app.state.clone()), host_headers.clone()).await),
        StatusCode::NOT_FOUND
    );

    // An unverified claim can be taken over by another account.
    let other = insert_user(&app, "other", TEST_PASSWORD).await;
    let _first_claim = bio::add_domain(
        State(app.state.clone()),
        AuthUser(other.0.clone()),
        headers_for("203.0.113.62"),
        ApiJson(DomainBody {
            hostname: "squat.example.com".to_string(),
        }),
    )
    .await
    .expect("first claim");
    let takeover = bio::add_domain(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        headers_for("203.0.113.63"),
        ApiJson(DomainBody {
            hostname: "squat.example.com".to_string(),
        }),
    )
    .await
    .expect("take over unverified claim")
    .0;
    let taken = takeover
        .domains
        .iter()
        .find(|item| item.hostname == "squat.example.com")
        .expect("takeover domain");
    assert!(!taken.verified);

    // Verification fails cleanly when no DNS resolver is available.
    let error = match bio::verify_domain(
        State(app.state.clone()),
        AuthUser(user.0.clone()),
        ConnectInfo(peer()),
        headers_for("203.0.113.61"),
        Path(domain_id.clone()),
    )
    .await
    {
        Ok(_) => panic!("dns lookup should fail without resolvers"),
        Err(error) => error,
    };
    assert_eq!(error.into_response().status(), StatusCode::BAD_REQUEST);
    let verified_at: Option<String> =
        sqlx::query_scalar("SELECT verified_at FROM bio_domains WHERE id = ?")
            .bind(&domain_id)
            .fetch_one(&app.state.db)
            .await
            .expect("domain row");
    assert!(verified_at.is_none());

    // After DNS verification, the domain is allowed and resolves to the bio page.
    sqlx::query("UPDATE bio_domains SET verified_at = ? WHERE id = ?")
        .bind(now_iso())
        .bind(&domain_id)
        .execute(&app.state.db)
        .await
        .expect("mark verified");
    let allowed = bio::domain_check(
        State(app.state.clone()),
        Query(DomainCheckQuery {
            domain: Some("links.example.com".to_string()),
        }),
    )
    .await
    .expect("verified domain allowed")
    .0;
    assert_eq!(allowed["allowed"], true);
    assert_eq!(
        status_of(
            bio::domain_check(
                State(app.state.clone()),
                Query(DomainCheckQuery {
                    domain: Some("other.example.com".to_string()),
                }),
            )
            .await
        ),
        StatusCode::NOT_FOUND
    );
    let resolved = bio::resolve_domain(State(app.state.clone()), host_headers)
        .await
        .expect("verified domain resolves");
    assert_eq!(resolved.0.slug, "admin");

    // A verified domain stays with its owner.
    assert_eq!(
        status_of(
            bio::add_domain(
                State(app.state.clone()),
                AuthUser(other.0.clone()),
                headers_for("203.0.113.64"),
                ApiJson(DomainBody {
                    hostname: "links.example.com".to_string(),
                }),
            )
            .await
        ),
        StatusCode::CONFLICT
    );
    app.cleanup().await;
}
