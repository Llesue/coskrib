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
use sha2::{Digest, Sha256};
use std::collections::HashMap;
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

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for header in headers.get_all(axum::http::header::COOKIE).iter() {
        let Ok(raw) = header.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            if let Some((key, value)) = part.trim().split_once('=') {
                if key.trim() == name {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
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

pub fn identity_cookie(identity_id: &str, secure: bool) -> String {
    make_cookie(
        IDENTITY_COOKIE,
        identity_id,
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

pub fn is_owner_request(article: &Article, headers: &HeaderMap) -> bool {
    let Some(stored_hash) = article.owner_hash.as_deref() else {
        return false;
    };
    if let Some(token) = headers
        .get(OWNER_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if owner_token_matches(token, stored_hash) {
            return true;
        }
    }
    if let Some(token) = cookie_value(headers, &owner_cookie_name(&article.id)) {
        if owner_token_matches(&token, stored_hash) {
            return true;
        }
    }
    false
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

pub fn validate_pin(pin: &str) -> bool {
    pin.len() == 4 && pin.bytes().all(|byte| byte.is_ascii_digit())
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

/// In-memory PIN brute-force protection keyed by (article, client IP).
#[derive(Default)]
pub struct PinRateLimiter {
    attempts: Mutex<HashMap<(String, String), Attempt>>,
}

impl PinRateLimiter {
    pub fn new() -> Self {
        Self::default()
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

/// The authenticated browser identity, extracted from the `wr_id` cookie.
pub struct CurrentUser(pub Identity);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(identity_id) = cookie_value(&parts.headers, IDENTITY_COOKIE) else {
            return Err(ApiError::unauthorized(
                "identity_required",
                "browser identity is not initialized",
            ));
        };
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
        Ok(CurrentUser(identity))
    }
}

#[derive(Clone, Debug)]
pub struct ArticleAccess {
    pub article: Article,
    pub is_owner: bool,
    pub is_member: bool,
}

impl ArticleAccess {
    pub fn can_edit(&self) -> bool {
        self.is_owner || self.is_member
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
    /// valid access cookie bound to this identity and the current PIN version.
    pub fn check_view_access(
        &self,
        article: &Article,
        identity: &Identity,
        headers: &HeaderMap,
    ) -> ApiResult<bool> {
        let is_owner = is_owner_request(article, headers);
        if is_owner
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

    /// Read access without changing membership. Auto-joins public (and
    /// unlocked private) visitors as members, matching `GET /api/articles/:slug`.
    pub async fn view_context(
        &self,
        slug: &str,
        identity: &Identity,
        headers: &HeaderMap,
    ) -> ApiResult<ArticleAccess> {
        let article = self.fetch_article(slug).await?;
        let is_owner = self.check_view_access(&article, identity, headers)?;
        let article_id = article.id.clone();
        let user_id = identity.id.clone();
        let locked = article.locked;
        let is_member = self
            .db
            .call(move |conn| {
                if !locked {
                    repo::add_member(conn, &article_id, &user_id, repo::now_secs())?;
                    Ok(true)
                } else {
                    repo::is_member(conn, &article_id, &user_id).map_err(ApiError::from)
                }
            })
            .await?;
        Ok(ArticleAccess {
            article,
            is_owner,
            is_member,
        })
    }

    /// Authorizes an edit (publishing an entry, uploading or drafting). While
    /// unlocked every viewer joins as a member; while locked only existing
    /// members and the owner may edit.
    pub async fn authorize_edit(
        &self,
        slug: &str,
        identity: &Identity,
        headers: &HeaderMap,
    ) -> ApiResult<ArticleAccess> {
        let article = self.fetch_article(slug).await?;
        let is_owner = self.check_view_access(&article, identity, headers)?;
        if is_owner {
            return Ok(ArticleAccess {
                article,
                is_owner: true,
                is_member: false,
            });
        }
        let article_id = article.id.clone();
        let user_id = identity.id.clone();
        let locked = article.locked;
        let is_member = self
            .db
            .call(move |conn| {
                if !locked {
                    repo::add_member(conn, &article_id, &user_id, repo::now_secs())?;
                    return Ok(true);
                }
                repo::is_member(conn, &article_id, &user_id).map_err(ApiError::from)
            })
            .await?;
        if !is_member {
            return Err(ApiError::forbidden(
                "read_only",
                "this article is locked and only members can edit",
            ));
        }
        Ok(ArticleAccess {
            article,
            is_owner,
            is_member,
        })
    }
}
