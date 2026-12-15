//! fleetwatch's own DB-backed human sessions. Nextcloud is touched only at
//! login; every request after that authenticates against this opaque session.
//! (Producers/ingest are separate — they use bearer tokens, see `auth`.)
//!
//! Cookie layout: `<id>.<hex hmac_sha256(id)>`, verified constant-time.

use anyhow::Result;
use axum::extract::{FromRef, FromRequestParts};
use axum::http::request::Parts;
use axum_extra::extract::cookie::CookieJar;
use chrono::{Duration, NaiveDateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use rand::Rng;
use sha2::Sha256;
use sqlx::MySqlPool;

use crate::error::AppError;
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;

const SESSION_TTL_DAYS: i64 = 7;
pub const COOKIE_NAME: &str = "session";

#[derive(Clone, Debug)]
pub struct UserSession {
    pub user_id: String,
    pub display_name: String,
}

pub fn sign_value(secret: &str, value: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac accepts any key length");
    mac.update(value.as_bytes());
    format!("{value}.{}", hex::encode(mac.finalize().into_bytes()))
}

/// Verify a signed cookie and return the inner id, or None if the signature
/// is absent/malformed/wrong. `verify_slice` is constant-time.
pub fn verify_value(secret: &str, signed: &str) -> Option<String> {
    let idx = signed.rfind('.')?;
    let (value, dotted_sig) = signed.split_at(idx);
    let sig = hex::decode(&dotted_sig[1..]).ok()?;
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(value.as_bytes());
    mac.verify_slice(&sig).ok()?;
    Some(value.to_string())
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    user_id: String,
    display_name: String,
    expires_at: NaiveDateTime,
}

/// Create a session row and return the signed cookie value.
pub async fn create_session(pool: &MySqlPool, secret: &str, user: &UserSession) -> Result<String> {
    let mut id_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut id_bytes);
    let id = hex::encode(id_bytes);
    let expires = (Utc::now() + Duration::days(SESSION_TTL_DAYS)).naive_utc();
    sqlx::query("INSERT INTO sessions (id, user_id, display_name, expires_at) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&user.user_id)
        .bind(&user.display_name)
        .bind(expires)
        .execute(pool)
        .await?;
    Ok(sign_value(secret, &id))
}

/// Resolve a signed cookie to a session. Lazily deletes the row if expired.
pub async fn get_session(
    pool: &MySqlPool,
    secret: &str,
    signed: &str,
) -> Result<Option<UserSession>> {
    let Some(id) = verify_value(secret, signed) else {
        return Ok(None);
    };
    let row: Option<SessionRow> =
        sqlx::query_as("SELECT user_id, display_name, expires_at FROM sessions WHERE id = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await?;
    let Some(row) = row else { return Ok(None) };
    if row.expires_at < Utc::now().naive_utc() {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(&id)
            .execute(pool)
            .await?;
        return Ok(None);
    }
    Ok(Some(UserSession {
        user_id: row.user_id,
        display_name: row.display_name,
    }))
}

/// Delete the session backing a signed cookie (logout).
pub async fn destroy_session(pool: &MySqlPool, secret: &str, signed: &str) -> Result<()> {
    if let Some(id) = verify_value(secret, signed) {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(&id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Extractor: rejects with 401 unless a valid session cookie is present.
pub struct AuthUser(pub UserSession);

impl<S> FromRequestParts<S> for AuthUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = AppState::from_ref(state);
        let jar = CookieJar::from_headers(&parts.headers);
        let cookie = jar.get(COOKIE_NAME).ok_or(AppError::Unauthorized)?;
        let user = get_session(&app.pool, &app.cfg.session_secret, cookie.value())
            .await?
            .ok_or(AppError::Unauthorized)?;
        Ok(AuthUser(user))
    }
}

/// Extractor: a *reader* — either a logged-in human (session cookie) or an
/// unattended poller holding a read token. Rejects with 401 otherwise.
///
/// `/api/problems` and `/api/history` use this. The human dashboard stays behind
/// the Nextcloud login; the read token exists so an unattended client can ask "is
/// anything wrong?" — and, since 2026-09-13, "how often has it been wrong?" — from
/// the background, where an interactive SSO is impossible.
///
/// ⚠ **The line these two sit on the safe side of is ENUMERATION.** Each answers a
/// question the caller already framed: problems returns a fixed summary, history
/// needs all four key parts spelled out and so cannot be swept for what exists.
/// `/api/overview` and `/api/reports` LIST what exists, and a token that cannot
/// complete an SSO must not be able to do that.
pub struct Reader;

impl<S> FromRequestParts<S> for Reader
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = AppState::from_ref(state);
        if crate::auth::authenticate_read(&parts.headers, &app.cfg.read_tokens) {
            return Ok(Reader);
        }
        // Fall back to the human session, so the browser UI keeps working unchanged.
        AuthUser::from_request_parts(parts, state).await?;
        Ok(Reader)
    }
}

/// Extractor: who may manage mutes. A logged-in human, or a holder of a mute
/// token (`Config::mute_tokens`), which works where a Nextcloud login cannot: on
/// the Mac, away from home. `by` is what a mute is attributed to, the session's
/// user or `token:<name>`; `token` says the caller's mutes are length-capped.
pub struct Muter {
    pub by: String,
    pub token: bool,
}

impl<S> FromRequestParts<S> for Muter
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = AppState::from_ref(state);
        if let Some(name) = crate::auth::authenticate(&parts.headers, &app.cfg.mute_tokens) {
            return Ok(Muter {
                by: format!("token:{name}"),
                token: true,
            });
        }
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        Ok(Muter {
            by: user.user_id,
            token: false,
        })
    }
}

/// How long a mute may last for this caller: a token's is capped at
/// [`crate::config::MUTE_TOKEN_MAX_HOURS`], a session's is what it asked for.
pub fn mute_hours(muter: &Muter, asked: u32) -> u32 {
    if muter.token {
        asked.min(crate::config::MUTE_TOKEN_MAX_HOURS)
    } else {
        asked
    }
}

/// Delete expired session rows. Expiry is otherwise only enforced lazily when
/// the same cookie is presented again, so abandoned sessions would accumulate
/// forever. Called at boot + hourly (see main.rs). Sessions are dead auth
/// artifacts, not user data — the no-purge rule doesn't apply.
pub async fn sweep_expired(pool: &MySqlPool) -> Result<u64> {
    let res = sqlx::query("DELETE FROM sessions WHERE expires_at < NOW()")
        .execute(pool)
        .await?;
    Ok(res.rows_affected())
}
