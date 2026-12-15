//! Mute CRUD — deliberate, expiring suppressions of a known problem. All three
//! endpoints take a `Muter`: a Nextcloud-login session, or a mute token for the
//! Mac when no browser session exists. A mute is an accountable decision, so
//! `created_by` is the session's user or `token:<name>`, and a token's mute is
//! length-capped. A read token (the unattended poller) can never create one.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use crate::error::AppError;
use crate::report::repo;
use crate::report::types::{Mute, NewMute};
use crate::session::{Muter, mute_hours};
use crate::state::AppState;

/// GET /api/mutes — every live mute, newest first.
pub async fn list(_muter: Muter, State(app): State<AppState>) -> Result<Json<Vec<Mute>>, AppError> {
    Ok(Json(repo::list_mutes(&app.pool).await?))
}

/// POST /api/mutes — create a mute attributed to the caller. 201 on success;
/// 400 if identity/reason is empty (see `repo::create_mute`).
pub async fn create(
    muter: Muter,
    State(app): State<AppState>,
    Json(mut new): Json<NewMute>,
) -> Result<(StatusCode, Json<Mute>), AppError> {
    new.ttl_hours = mute_hours(&muter, new.ttl_hours);
    let mute = repo::create_mute(&app.pool, &new, &muter.by).await?;
    tracing::info!(
        by = %muter.by, source = ?mute.source, collector = ?mute.collector,
        label = ?mute.label, "muted until {}", mute.expires_at
    );
    Ok((StatusCode::CREATED, Json(mute)))
}

/// DELETE /api/mutes/:id — unmute early. 204 if removed, 404 if it was already
/// gone (expired-and-swept, or never existed).
pub async fn delete(
    _muter: Muter,
    State(app): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    if repo::delete_mute(&app.pool, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound)
    }
}
