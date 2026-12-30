use crate::config::{ACCESS_COOKIE_TTL_SECS, IDENTITY_COOKIE_TTL_SECS, OWNER_COOKIE_TTL_SECS};
use crate::error::{ApiError, ApiResult};
use crate::models::{Article, Identity};
use crate::repo;
use crate::state::AppState;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::connect_info::ConnectInfo;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use hmac::{Hmac, Mac};
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

pub const IDENTITY_COOKIE: &str = "wr_id";
pub const OWNER_HEADER: &str = "x-owner-token";

const PIN_MAX_FAILS: u32 = 5;
const PIN_WINDOW: Duration = Duration::from_secs(10 * 60);
const PIN_BLOCK: Duration = Duration::from_secs(10 * 60);

type HmacSha256 = Hmac<Sha256>;

pub fn cookie_values(headers: &HeaderMap, name: &str) -> Vec<String> {
    let mut values = Vec::new();
    for header in headers.get_all(axum::http::header::COOKIE).iter() {
        let Ok(raw) = header.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            if let Some((key, value)) = part.trim().split_once('=') {
                if key.trim() == name {
                    let value = value.trim();
                    if !value.is_empty() {
                        values.push(value.to_string());
                    }
                }
            }
        }
    }
    values
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    cookie_values(headers, name).into_iter().next()
}

pub fn make_cookie(name: &str, value: &str, max_age_secs: i64, secure: bool) -> String {
    let mut cookie =
        format!("{name}={value}; Path=/; Max-Age={max_age_secs}; HttpOnly; SameSite=Lax");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

pub fn clear_cookie(name: &str, secure: bool) -> String {
    let mut cookie = format!("{name}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

pub fn identity_token(secret: &[u8; 32], identity_id: &str) -> String {
    let signature = hex::encode(hmac_sign(secret, &format!("identity:v1:{identity_id}")));
    format!("v1.{identity_id}.{signature}")
}

/// Returns the signed identity id carried by a `wr_id` cookie, if valid.
pub fn identity_id_from_cookie(secret: &[u8; 32], raw: &str) -> Option<String> {
    let mut parts = raw.split('.');
    if parts.next()? != "v1" {
        return None;
    }
    let identity_id = parts.next()?;
    let signature = parts.next()?;
    if parts.next().is_some()
        || identity_id.is_empty()
        || identity_id.len() > 64
        || !identity_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return None;
    }
    let Ok(expected) = hex::decode(signature) else {
        return None;
    };
    let actual = hmac_sign(secret, &format!("identity:v1:{identity_id}"));
    if constant_time_eq(&actual, &expected) {
        Some(identity_id.to_string())
    } else {
        None
    }
}

pub fn identity_id_from_headers(secret: &[u8; 32], headers: &HeaderMap) -> Option<String> {
    cookie_values(headers, IDENTITY_COOKIE)
        .into_iter()
        .find_map(|raw| identity_id_from_cookie(secret, &raw))
}

pub fn identity_cookie(secret: &[u8; 32], identity_id: &str, secure: bool) -> String {
    make_cookie(
        IDENTITY_COOKIE,
        &identity_token(secret, identity_id),
        IDENTITY_COOKIE_TTL_SECS,
        secure,
    )
}

pub fn owner_cookie_name(article_id: &str) -> String {
    format!("wr_o_{article_id}")
}

pub fn access_cookie_name(article_id: &str) -> String {
    format!("wr_p_{article_id}")
}

pub fn share_cookie_name(article_id: &str) -> String {
    format!("wr_s_{article_id}")
}

pub fn share_cookie(article_id: &str, token: &str, secure: bool) -> String {
    make_cookie(
        &share_cookie_name(article_id),
        token,
        ACCESS_COOKIE_TTL_SECS,
        secure,
    )
}

pub fn owner_cookie(article_id: &str, owner_token: &str, secure: bool) -> String {
    make_cookie(
        &owner_cookie_name(article_id),
        owner_token,
        OWNER_COOKIE_TTL_SECS,
        secure,
    )
}

pub fn access_cookie(
    state: &AppState,
    article: &Article,
    identity: &Identity,
    secure: bool,
) -> String {
    let token = make_access_token(&state.secret, article, &identity.id, repo::now_secs());
    make_cookie(
        &access_cookie_name(&article.id),
        &token,
        ACCESS_COOKIE_TTL_SECS,
        secure,
    )
}

pub fn hash_owner_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

fn owner_token_matches(token: &str, stored_hash: &str) -> bool {
    let Ok(expected) = hex::decode(stored_hash) else {
        return false;
    };
    let actual = Sha256::digest(token.as_bytes());
    constant_time_eq(&actual, &expected)
}

fn owner_token_matches_article(article: &Article, token: &str) -> bool {
    if article
        .owner_hash
        .as_deref()
        .is_some_and(|hash| owner_token_matches(token, hash))
    {
        return true;
    }
    article
        .owner_tokens
        .iter()
        .any(|hash| owner_token_matches(token, hash))
}

/// Returns the SHA-256 hashes of every owner credential presented by the
/// request (header and any duplicate cookies), used to identify the current
/// device in the owner-device list.
pub fn owner_request_hash_matches(article: &Article, headers: &HeaderMap) -> Vec<String> {
    let mut tokens = Vec::new();
    if let Some(token) = headers
        .get(OWNER_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        tokens.push(token.to_string());
    }
    tokens.extend(cookie_values(headers, &owner_cookie_name(&article.id)));
    tokens
        .into_iter()
        .filter(|token| owner_token_matches_article(article, token))
        .map(|token| hash_owner_token(&token))
        .collect()
}

pub fn is_owner_request(article: &Article, headers: &HeaderMap) -> bool {
    if article.owner_hash.is_none() && article.owner_tokens.is_empty() {
        return false;
    }
    if let Some(token) = headers
        .get(OWNER_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if owner_token_matches_article(article, token) {
            return true;
        }
    }
    for token in cookie_values(headers, &owner_cookie_name(&article.id)) {
        if owner_token_matches_article(article, &token) {
            return true;
        }
    }
    false
}

/// Returns the share-link role (`read` or `comment`) and matching token hash
/// carried by a valid share cookie for this article, if any.
pub fn share_access_for_request(
    article: &Article,
    headers: &HeaderMap,
) -> Option<(String, String)> {
    if article.share_tokens.is_empty() {
        return None;
    }
    for token in cookie_values(headers, &share_cookie_name(&article.id)) {
        let actual = Sha256::digest(token.as_bytes());
        for share in &article.share_tokens {
            if let Ok(expected) = hex::decode(&share.hash) {
                if constant_time_eq(&actual, &expected) {
                    return Some((share.role.clone(), share.hash.clone()));
                }
            }
        }
    }
    None
}

/// Returns the share-link role (`read` or `comment`) carried by a valid share
/// cookie for this article, if any.
pub fn share_role_for_request(article: &Article, headers: &HeaderMap) -> Option<String> {
    share_access_for_request(article, headers).map(|(role, _)| role)
}

/// Stable per-day hashed visitor identifier for public visit stats.
pub fn visit_hash(secret: &[u8; 32], article_id: &str, day: i64, visitor: &str) -> String {
    let payload = format!("visit:v1|{article_id}|{day}|{visitor}");
    hex::encode(hmac_sign(secret, &payload))
}

fn hmac_sign(secret: &[u8; 32], payload: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts keys of any length");
    mac.update(payload.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn make_access_token(secret: &[u8; 32], article: &Article, identity_id: &str, now: i64) -> String {
    let exp = now + ACCESS_COOKIE_TTL_SECS;
    let payload = format!(
        "v1.{}.{}.{}.{}",
        article.id, identity_id, article.pin_version, exp
    );
    let signature = hex::encode(hmac_sign(secret, &payload));
    format!("{payload}.{signature}")
}

fn access_token_valid(
    secret: &[u8; 32],
    article: &Article,
    identity_id: &str,
    token: &str,
) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 6 || parts[0] != "v1" {
        return false;
    }
    if parts[1] != article.id || parts[2] != identity_id {
        return false;
    }
    let Ok(version) = parts[3].parse::<i64>() else {
        return false;
    };
    let Ok(exp) = parts[4].parse::<i64>() else {
        return false;
    };
    if version != article.pin_version || exp <= repo::now_secs() {
        return false;
    }
    let Ok(signature) = hex::decode(parts[5]) else {
        return false;
    };
    let payload = parts[..5].join(".");
    let expected = hmac_sign(secret, &payload);
    constant_time_eq(&signature, &expected)
}

pub fn access_cookie_valid(
    state: &AppState,
    article: &Article,
    identity: &Identity,
    headers: &HeaderMap,
) -> bool {
    let Some(token) = cookie_value(headers, &access_cookie_name(&article.id)) else {
        return false;
    };
    access_token_valid(&state.secret, article, &identity.id, &token)
}

/// Accepts the classic 4-digit PIN or an upgraded 6-10 character alphanumeric
/// password containing at least one letter and one digit.
pub fn validate_pin(pin: &str) -> bool {
    if pin.len() == 4 && pin.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }
    let length = pin.chars().count();
    if !(6..=10).contains(&length) {
        return false;
    }
    let mut has_letter = false;
    let mut has_digit = false;
    for byte in pin.bytes() {
        if byte.is_ascii_alphabetic() {
            has_letter = true;
        } else if byte.is_ascii_digit() {
            has_digit = true;
        } else {
            return false;
        }
    }
    has_letter && has_digit
}

pub async fn hash_pin(pin: String) -> ApiResult<String> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(pin.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|err| {
                tracing::error!(error = %err, "failed to hash PIN");
                ApiError::internal("failed to hash PIN")
            })
    })
    .await?
}

pub async fn verify_pin(pin: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || {
        let Ok(parsed) = PasswordHash::new(&hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(pin.as_bytes(), &parsed)
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

/// Resolves the client IP used for PIN rate limiting. Forwarded headers are
/// only honoured when `TRUST_PROXY=true`, because they are trivially spoofed
/// when the app is exposed directly.
pub fn client_ip(
    headers: &HeaderMap,
    connect_info: Option<ConnectInfo<SocketAddr>>,
    trust_proxy: bool,
) -> String {
    if trust_proxy {
        if let Some(forwarded) = headers
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
        {
            if let Some(first) = forwarded
                .split(',')
                .map(str::trim)
                .find(|ip| !ip.is_empty())
            {
                return first.to_string();
            }
        }
        if let Some(real_ip) = headers
            .get("x-real-ip")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|ip| !ip.is_empty())
        {
            return real_ip.to_string();
        }
    }
    connect_info
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn pin_blocked_error(retry_after_secs: u64) -> ApiError {
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
        "too many PIN attempts, try again later",
    )
    .with_extra("retryAfterSecs", serde_json::json!(retry_after_secs))
}

#[derive(Default)]
struct Attempt {
    fails: u32,
    window_start: Option<Instant>,
    blocked_until: Option<Instant>,
}

/// In-memory PIN brute-force protection keyed by (article, client IP), plus a
/// per-article cross-IP counter that triggers a global backoff after abuse.
#[derive(Default)]
pub struct PinRateLimiter {
    attempts: Mutex<HashMap<(String, String), Attempt>>,
    global_attempts: Mutex<HashMap<String, Attempt>>,
}

impl PinRateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_global(&self, article_id: &str) -> Result<(), u64> {
        let mut guard = match self.global_attempts.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = Instant::now();
        let Some(attempt) = guard.get_mut(article_id) else {
            return Ok(());
        };
        if let Some(until) = attempt.blocked_until {
            if until > now {
                return Err(until.duration_since(now).as_secs().max(1));
            }
            guard.remove(article_id);
            return Ok(());
        }
        if let Some(start) = attempt.window_start {
            if now.duration_since(start) > PIN_WINDOW {
                guard.remove(article_id);
            }
        }
        Ok(())
    }

    pub fn record_global_failure(&self, article_id: &str) {
        let mut guard = match self.global_attempts.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = Instant::now();
        let attempt = guard.entry(article_id.to_string()).or_default();
        match attempt.window_start {
            Some(start) if now.duration_since(start) <= PIN_WINDOW => {}
            _ => {
                attempt.fails = 0;
                attempt.window_start = Some(now);
                attempt.blocked_until = None;
            }
        }
        attempt.fails = attempt.fails.saturating_add(1);
        // 12 failures across any IPs in 10 minutes: block non-owner unlocks.
        if attempt.fails >= 12 {
            attempt.blocked_until = Some(now + PIN_BLOCK);
        }
        if guard.len() > 2_000 {
            guard.retain(|_, attempt| match attempt.blocked_until {
                Some(until) => until > now,
                None => attempt
                    .window_start
                    .map(|start| now.duration_since(start) <= PIN_WINDOW)
                    .unwrap_or(false),
            });
        }
    }

    pub fn check(&self, article_id: &str, ip: &str) -> Result<(), u64> {
        let mut guard = self.lock();
        let key = (article_id.to_string(), ip.to_string());
        let Some(attempt) = guard.get_mut(&key) else {
            return Ok(());
        };
        let now = Instant::now();
        if let Some(until) = attempt.blocked_until {
            if until > now {
                return Err(until.duration_since(now).as_secs().max(1));
            }
            guard.remove(&key);
            return Ok(());
        }
        if let Some(start) = attempt.window_start {
            if now.duration_since(start) > PIN_WINDOW {
                guard.remove(&key);
            }
        }
        Ok(())
    }

    pub fn record_failure(&self, article_id: &str, ip: &str) {
        let mut guard = self.lock();
        let key = (article_id.to_string(), ip.to_string());
        let now = Instant::now();
        let attempt = guard.entry(key).or_default();
        match attempt.window_start {
            Some(start) if now.duration_since(start) <= PIN_WINDOW => {}
            _ => {
                attempt.fails = 0;
                attempt.window_start = Some(now);
                attempt.blocked_until = None;
            }
        }
        attempt.fails = attempt.fails.saturating_add(1);
        if attempt.fails >= PIN_MAX_FAILS {
            attempt.blocked_until = Some(now + PIN_BLOCK);
        }
        if guard.len() > 10_000 {
            guard.retain(|_, attempt| match attempt.blocked_until {
                Some(until) => until > now,
                None => attempt
                    .window_start
                    .map(|start| now.duration_since(start) <= PIN_WINDOW)
                    .unwrap_or(false),
            });
        }
    }

    pub fn record_success(&self, article_id: &str, ip: &str) {
        let mut guard = self.lock();
        guard.remove(&(article_id.to_string(), ip.to_string()));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Attempt>> {
        match self.attempts.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// Sliding-window action limiter keyed by caller-supplied scope (IP, identity,
/// article, ...). Distinct from the PIN-specific brute-force limiter.
#[derive(Default)]
pub struct ActionLimiter {
    hits: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl ActionLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one action; returns Err(retry_after_secs) when the limit is hit.
    pub fn check(&self, key: &str, max: usize, window: Duration) -> Result<(), u64> {
        let mut guard = match self.hits.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = Instant::now();
        let cutoff = now.checked_sub(window).unwrap_or(now);
        let entry = guard.entry(key.to_string()).or_default();
        while entry.front().is_some_and(|instant| *instant <= cutoff) {
            entry.pop_front();
        }
        if entry.len() >= max {
            let retry = entry
                .front()
                .map(|instant| {
                    window
                        .saturating_sub(now.duration_since(*instant))
                        .as_secs()
                        .max(1)
                })
                .unwrap_or(window.as_secs().max(1));
            return Err(retry);
        }
        entry.push_back(now);
        if guard.len() > 10_000 {
            guard.retain(|_, hits| {
                hits.back()
                    .is_some_and(|instant| now.duration_since(*instant) < window)
            });
        }
        Ok(())
    }
}

/// The authenticated browser identity, extracted from a signed `wr_id` cookie
/// or an `Authorization: Bearer` device token.
pub struct CurrentUser(pub Identity);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(identity_id) = identity_id_from_headers(&state.secret, &parts.headers) {
            let identity = state
                .db
                .call(move |conn| {
                    repo::load_identity(conn, &identity_id)
                        .map_err(ApiError::from)?
                        .ok_or_else(|| {
                            ApiError::unauthorized(
                                "identity_required",
                                "browser identity is not initialized",
                            )
                        })
                })
                .await?;
            return Ok(CurrentUser(identity));
        }
        let bearer = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                value
                    .strip_prefix("Bearer ")
                    .or_else(|| value.strip_prefix("bearer "))
            })
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let Some(bearer) = bearer else {
            return Err(ApiError::unauthorized(
                "identity_required",
                "browser identity is not initialized",
            ));
        };
        let token_hash = hash_owner_token(&bearer);
        let identity = state
            .db
            .call(move |conn| {
                let identity_id: Option<String> = conn
                    .query_row(
                        "SELECT identity_id FROM device_tokens
                         WHERE token_hash = ?1 AND revoked_at IS NULL",
                        [&token_hash],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(ApiError::from)?;
                let Some(identity_id) = identity_id else {
                    return Err(ApiError::unauthorized(
                        "identity_required",
                        "invalid device token",
                    ));
                };
                conn.execute(
                    "UPDATE device_tokens SET last_seen_at = ?1 WHERE token_hash = ?2",
                    rusqlite::params![repo::now_secs(), token_hash],
                )?;
                repo::load_identity(conn, &identity_id)
                    .map_err(ApiError::from)?
                    .ok_or_else(|| {
                        ApiError::unauthorized(
                            "identity_required",
                            "browser identity is not initialized",
                        )
                    })
            })
            .await?;
        Ok(CurrentUser(identity))
    }
}

#[derive(Clone, Debug)]
pub struct ArticleAccess {
    pub article: Article,
    pub is_owner: bool,
    pub is_member: bool,
    /// `owner`, `editor`, `comment` or `viewer`.
    pub role: String,
}

impl ArticleAccess {
    pub fn can_edit(&self) -> bool {
        self.role == "owner" || self.role == "editor"
    }

    pub fn can_comment(&self) -> bool {
        self.can_edit() || self.role == "comment"
    }

    pub fn public_dto(&self) -> crate::models::PublicArticleDto {
        self.article
            .public_dto_with_role(self.is_owner, self.is_member, &self.role)
    }
}

impl AppState {
    pub async fn fetch_article(&self, slug: &str) -> ApiResult<Article> {
        let slug = slug.to_string();
        self.db
            .call(move |conn| {
                repo::find_article_by_slug(conn, &slug)
                    .map_err(ApiError::from)?
                    .ok_or_else(|| ApiError::not_found("not_found", "article not found"))
            })
            .await
    }

    /// Verifies view access. Owner bypasses the PIN; private articles need a
    /// valid access cookie bound to this identity/current PIN version, or a
    /// valid read/comment share cookie. Share links also work for private and
    /// locked articles.
    pub fn check_view_access(
        &self,
        article: &Article,
        identity: &Identity,
        headers: &HeaderMap,
    ) -> ApiResult<bool> {
        let is_owner = is_owner_request(article, headers);
        if is_owner
            || share_role_for_request(article, headers).is_some()
            || !article.is_private()
            || access_cookie_valid(self, article, identity, headers)
        {
            return Ok(is_owner);
        }
        Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "password_required",
            "a PIN is required to enter this article",
        )
        .with_extra("requiresPassword", serde_json::json!(true)))
    }

    pub async fn ensure_not_banned(&self, article: &Article, identity: &Identity) -> ApiResult<()> {
        let article_id = article.id.clone();
        let identity_id = identity.id.clone();
        let banned = self
            .db
            .call(move |conn| {
                repo::is_banned(conn, &article_id, &identity_id).map_err(ApiError::from)
            })
            .await?;
        if banned {
            return Err(ApiError::forbidden(
                "banned",
                "you have been removed from this article",
            ));
        }
        Ok(())
    }

    /// Read access without changing membership. Auto-joins public (and
    /// unlocked private) visitors as members unless they are using a share
    /// link, and records `last_opened_at`.
    pub async fn view_context(
        &self,
        slug: &str,
        identity: &Identity,
        headers: &HeaderMap,
    ) -> ApiResult<ArticleAccess> {
        let article = self.fetch_article(slug).await?;
        let is_owner = self.check_view_access(&article, identity, headers)?;
        self.ensure_not_banned(&article, identity).await?;
        let share_role = if is_owner {
            None
        } else {
            share_role_for_request(&article, headers)
        };
        let article_id = article.id.clone();
        let user_id = identity.id.clone();
        let locked = article.locked;
        let now = repo::now_secs();
        let (is_member, role) = self
            .db
            .call(move |conn| {
                let member = if is_owner {
                    repo::add_member(conn, &article_id, &user_id, now)?;
                    repo::touch_member_opened(conn, &article_id, &user_id, now)?;
                    (true, "editor")
                } else if let Some(share_role) = share_role {
                    let member = repo::is_member(conn, &article_id, &user_id)?;
                    if member {
                        repo::touch_member_opened(conn, &article_id, &user_id, now)?;
                    }
                    if member {
                        (true, "editor")
                    } else if share_role == "comment" {
                        (false, "comment")
                    } else {
                        (false, "viewer")
                    }
                } else if !locked {
                    repo::add_member(conn, &article_id, &user_id, now)?;
                    repo::touch_member_opened(conn, &article_id, &user_id, now)?;
                    (true, "editor")
                } else {
                    let member = repo::is_member(conn, &article_id, &user_id)?;
                    if member {
                        repo::touch_member_opened(conn, &article_id, &user_id, now)?;
                        (true, "editor")
                    } else {
                        (false, "viewer")
                    }
                };
                Ok(member)
            })
            .await?;
        let role = if is_owner {
            "owner".to_string()
        } else {
            role.to_string()
        };
        Ok(ArticleAccess {
            article,
            is_owner,
            is_member,
            role,
        })
    }

    /// Authorizes an edit (publishing an entry, uploading or drafting). While
    /// unlocked every viewer joins as a member, except share-link holders who
    /// keep their read/comment role. While locked only existing members and the
    /// owner may edit.
    pub async fn authorize_edit(
        &self,
        slug: &str,
        identity: &Identity,
        headers: &HeaderMap,
    ) -> ApiResult<ArticleAccess> {
        let article = self.fetch_article(slug).await?;
        let is_owner = self.check_view_access(&article, identity, headers)?;
        self.ensure_not_banned(&article, identity).await?;
        if is_owner {
            let article_id = article.id.clone();
            let user_id = identity.id.clone();
            let now = repo::now_secs();
            self.db
                .call(move |conn| {
                    repo::add_member(conn, &article_id, &user_id, now)?;
                    repo::touch_member_opened(conn, &article_id, &user_id, now)?;
                    Ok(())
                })
                .await?;
            return Ok(ArticleAccess {
                article,
                is_owner: true,
                is_member: true,
                role: "owner".to_string(),
            });
        }
        let article_id = article.id.clone();
        let user_id = identity.id.clone();
        let locked = article.locked;
        let has_share = share_role_for_request(&article, headers).is_some();
        let now = repo::now_secs();
        let is_member = self
            .db
            .call(move |conn| {
                let member = repo::is_member(conn, &article_id, &user_id)?;
                if member {
                    repo::touch_member_opened(conn, &article_id, &user_id, now)?;
                    return Ok(true);
                }
                if locked || has_share {
                    return Ok(false);
                }
                repo::add_member(conn, &article_id, &user_id, now)?;
                Ok(true)
            })
            .await?;
        if !is_member {
            return Err(ApiError::forbidden(
                "read_only",
                "this article is locked or shared read-only; you cannot edit",
            ));
        }
        Ok(ArticleAccess {
            article,
            is_owner,
            is_member,
            role: "editor".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_cookie_is_signed_and_rejects_raw_ids() {
        let secret = [9u8; 32];
        let token = identity_token(&secret, "abc123");
        assert_eq!(
            identity_id_from_cookie(&secret, &token).as_deref(),
            Some("abc123")
        );
        assert!(identity_id_from_cookie(&secret, "abc123").is_none());
        assert!(identity_id_from_cookie(&[8u8; 32], &token).is_none());
        assert!(identity_id_from_cookie(&secret, "v1.abc123.deadbeef").is_none());
    }

    #[test]
    fn action_limiter_blocks_only_after_limit() {
        let limiter = ActionLimiter::new();
        assert!(limiter.check("k", 2, Duration::from_secs(60)).is_ok());
        assert!(limiter.check("k", 2, Duration::from_secs(60)).is_ok());
        let retry = limiter.check("k", 2, Duration::from_secs(60));
        assert!(retry.is_err());
        assert!(retry.unwrap_err() >= 1);
        assert!(limiter.check("other", 2, Duration::from_secs(60)).is_ok());
    }
}
