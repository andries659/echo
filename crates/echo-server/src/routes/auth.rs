//! `/auth/*`: registration, sign-in, token refresh, sessions, passwords.

use crate::auth::tokens::{self, now_ms, RESET_TTL_MS, SESSION_IDLE_MS};
use crate::auth::{password, start_session, AuthUser, ClientIp};
use crate::error::{AppError, AppResult};
use crate::rate_limit::Limit;
use crate::state::AppState;
use crate::store::{self, users::NewUser};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use echo_shared::api::*;
use echo_shared::{validate, Snowflake};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh))
        .route("/auth/logout", post(logout))
        .route("/auth/logout-all", post(logout_all))
        .route("/auth/sessions", get(list_sessions))
        .route("/auth/sessions/{id}", delete(revoke_session))
        .route("/auth/password/change", post(change_password))
        .route("/auth/password/reset-request", post(request_reset))
        .route("/auth/password/reset", post(reset_password))
}

fn invalid_credentials() -> AppError {
    AppError::unauthorized(
        "invalid_credentials",
        "That email and password don't match an account.",
    )
}

async fn register(
    State(state): State<AppState>,
    ip: ClientIp,
    Json(req): Json<RegisterRequest>,
) -> AppResult<(StatusCode, Json<AuthResponse>)> {
    state
        .limiter
        .check(&format!("register:ip:{}", ip.key()), Limit::REGISTER_PER_IP)?;

    let email = validate::email(&req.email, "email")?;
    let username = validate::username(&req.username)?;
    validate::password(&req.password, "password")?;

    if store::users::email_taken(&state.db, &email, None).await? {
        return Err(AppError::conflict(
            "email_taken",
            "An account with that email already exists.",
        ));
    }
    if store::users::username_taken(&state.db, &username, None).await? {
        return Err(AppError::Validation {
            field: "username",
            message: "That username is taken.".into(),
        });
    }

    let hash = password::hash(&req.password).await?;
    let now = now_ms();
    let id = state.ids.next_id().map_err(anyhow::Error::from)?.0;
    let inserted = store::users::insert(
        &state.db,
        NewUser {
            id,
            email: &email,
            username: &username,
            password_hash: &hash,
            now,
        },
    )
    .await;
    match inserted {
        Ok(()) => {}
        // Lost a race with a simultaneous registration.
        Err(e) if store::is_unique_violation(&e) => {
            return Err(AppError::conflict(
                "conflict",
                "That email or username was just taken.",
            ))
        }
        Err(e) => return Err(e.into()),
    }
    tracing::info!(user_id = id, "account registered");

    let user = store::users::find_by_id(&state.db, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let res = start_session(&state, &user, &req.device, &ip).await?;
    Ok((StatusCode::CREATED, Json(res)))
}

async fn login(
    State(state): State<AppState>,
    ip: ClientIp,
    Json(req): Json<LoginRequest>,
) -> AppResult<Json<AuthResponse>> {
    state
        .limiter
        .check(&format!("login:ip:{}", ip.key()), Limit::LOGIN_PER_IP)?;
    // Malformed email can't match an account; answer like any wrong login.
    let Ok(email) = validate::email(&req.email, "email") else {
        password::verify_dummy(&req.password).await;
        return Err(invalid_credentials());
    };
    state
        .limiter
        .check(&format!("login:acct:{email}"), Limit::LOGIN_PER_ACCOUNT)?;

    let Some(user) = store::users::find_by_email(&state.db, &email).await? else {
        password::verify_dummy(&req.password).await;
        return Err(invalid_credentials());
    };
    if !password::verify(&req.password, &user.password_hash).await? {
        tracing::info!(user_id = user.id, "failed sign-in");
        return Err(invalid_credentials());
    }
    Ok(Json(start_session(&state, &user, &req.device, &ip).await?))
}

/// Exchange a refresh token for a new access token and a *new* refresh
/// token. Presenting an already-rotated token means it was copied: the
/// whole session is revoked (ARCHITECTURE §4, reuse detection).
async fn refresh(
    State(state): State<AppState>,
    ip: ClientIp,
    Json(req): Json<RefreshRequest>,
) -> AppResult<Json<AuthResponse>> {
    state
        .limiter
        .check(&format!("refresh:ip:{}", ip.key()), Limit::REFRESH_PER_IP)?;
    let now = now_ms();
    let old_hash = tokens::hash_secret(req.refresh_token.trim());

    let Some(session) = store::sessions::find_by_refresh_hash(&state.db, &old_hash).await? else {
        if let Some(stolen) =
            store::sessions::find_by_prev_refresh_hash(&state.db, &old_hash).await?
        {
            if stolen.revoked_at.is_none() {
                store::sessions::revoke(&state.db, stolen.id, stolen.user_id, now).await?;
                state.sessions_ended(stolen.user_id, vec![stolen.id]);
                tracing::warn!(
                    session_id = stolen.id,
                    user_id = stolen.user_id,
                    "refresh token reuse detected; session revoked"
                );
            }
        }
        return Err(AppError::unauthorized(
            "session_revoked",
            "This session has ended. Sign in again.",
        ));
    };

    if session.revoked_at.is_some() {
        return Err(AppError::unauthorized(
            "session_revoked",
            "This session has ended. Sign in again.",
        ));
    }
    if !session.is_live(now) {
        return Err(AppError::unauthorized(
            "session_expired",
            "This session has expired. Sign in again.",
        ));
    }
    let Some(user) = store::users::find_by_id(&state.db, session.user_id).await? else {
        return Err(AppError::unauthorized(
            "session_revoked",
            "This account no longer exists.",
        ));
    };

    let new_refresh = tokens::new_secret();
    let expires_at = (now + SESSION_IDLE_MS).min(session.absolute_expires_at);
    let won = store::sessions::rotate(
        &state.db,
        session.id,
        &old_hash,
        &tokens::hash_secret(&new_refresh),
        now,
        expires_at,
        ip.0.as_deref(),
    )
    .await?;
    if !won {
        // A concurrent refresh with the same token got there first.
        return Err(AppError::unauthorized(
            "session_revoked",
            "This session has ended. Sign in again.",
        ));
    }

    let (access_token, access_expires_at) = state.jwt.issue(user.id, session.id, now)?;
    Ok(Json(AuthResponse {
        access_token,
        access_expires_at,
        refresh_token: new_refresh,
        session_id: Snowflake(session.id),
        user: user.to_self_user(),
    }))
}

async fn logout(State(state): State<AppState>, auth: AuthUser) -> AppResult<StatusCode> {
    store::sessions::revoke(&state.db, auth.session_id, auth.user_id, now_ms()).await?;
    state.sessions_ended(auth.user_id, vec![auth.session_id]);
    Ok(StatusCode::NO_CONTENT)
}

async fn logout_all(State(state): State<AppState>, auth: AuthUser) -> AppResult<StatusCode> {
    let ids = store::sessions::revoke_all(&state.db, auth.user_id, None, now_ms()).await?;
    tracing::info!(
        user_id = auth.user_id,
        count = ids.len(),
        "signed out everywhere"
    );
    state.sessions_ended(auth.user_id, ids);
    Ok(StatusCode::NO_CONTENT)
}

async fn list_sessions(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Vec<SessionInfo>>> {
    let rows = store::sessions::list_active(&state.db, auth.user_id, now_ms()).await?;
    Ok(Json(
        rows.into_iter()
            .map(|s| SessionInfo {
                id: Snowflake(s.id),
                current: s.id == auth.session_id,
                device_name: s.device_name,
                platform: s.platform,
                ip: s.ip,
                created_at: s.created_at,
                last_used_at: s.last_used_at,
            })
            .collect(),
    ))
}

async fn revoke_session(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Snowflake>,
) -> AppResult<StatusCode> {
    // Scoped to the caller: someone else's session ID is simply "not found".
    if !store::sessions::revoke(&state.db, id.0, auth.user_id, now_ms()).await? {
        return Err(AppError::NotFound);
    }
    state.sessions_ended(auth.user_id, vec![id.0]);
    Ok(StatusCode::NO_CONTENT)
}

/// Re-check the password for sensitive actions, rate-limited per user.
pub(crate) async fn confirm_password(
    state: &AppState,
    user: &store::users::UserRow,
    password_input: &str,
    field: &'static str,
) -> AppResult<()> {
    state.limiter.check(
        &format!("pwcheck:{}", user.id),
        Limit::PASSWORD_CHECK_PER_USER,
    )?;
    if password::verify(password_input, &user.password_hash).await? {
        Ok(())
    } else {
        Err(AppError::Validation {
            field,
            message: "That password isn't right.".into(),
        })
    }
}

async fn change_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<PasswordChangeRequest>,
) -> AppResult<StatusCode> {
    let user = store::users::find_by_id(&state.db, auth.user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    confirm_password(&state, &user, &req.current_password, "current_password").await?;
    validate::password(&req.new_password, "new_password")?;

    let now = now_ms();
    store::users::update_password(
        &state.db,
        user.id,
        &password::hash(&req.new_password).await?,
        now,
    )
    .await?;
    // Anyone holding the old password is signed out everywhere else.
    let ids = store::sessions::revoke_all(&state.db, user.id, Some(auth.session_id), now).await?;
    state.sessions_ended(user.id, ids);
    tracing::info!(user_id = user.id, "password changed");
    Ok(StatusCode::NO_CONTENT)
}

/// Always 202, whether or not the email has an account, so the endpoint
/// can't be used to discover who is registered.
async fn request_reset(
    State(state): State<AppState>,
    ip: ClientIp,
    Json(req): Json<PasswordResetRequest>,
) -> AppResult<StatusCode> {
    state
        .limiter
        .check(&format!("reset:ip:{}", ip.key()), Limit::RESET_PER_IP)?;
    let email = validate::email(&req.email, "email")?;
    state
        .limiter
        .check(&format!("reset:acct:{email}"), Limit::RESET_PER_ACCOUNT)?;

    if let Some(user) = store::users::find_by_email(&state.db, &email).await? {
        let code = tokens::new_secret();
        let now = now_ms();
        store::resets::create(
            &state.db,
            user.id,
            &tokens::hash_secret(&code),
            now,
            now + RESET_TTL_MS,
        )
        .await?;
        state
            .mailer
            .send_password_reset(user.email, user.username, code);
    }
    Ok(StatusCode::ACCEPTED)
}

async fn reset_password(
    State(state): State<AppState>,
    ip: ClientIp,
    Json(req): Json<PasswordResetConfirm>,
) -> AppResult<StatusCode> {
    state
        .limiter
        .check(&format!("reset:ip:{}", ip.key()), Limit::RESET_PER_IP)?;
    validate::password(&req.new_password, "new_password")?;
    let now = now_ms();
    let Some(user_id) =
        store::resets::consume(&state.db, &tokens::hash_secret(req.token.trim()), now).await?
    else {
        return Err(AppError::Validation {
            field: "token",
            message: "That code is wrong, already used, or expired. Request a new one.".into(),
        });
    };
    store::users::update_password(
        &state.db,
        user_id,
        &password::hash(&req.new_password).await?,
        now,
    )
    .await?;
    let ids = store::sessions::revoke_all(&state.db, user_id, None, now).await?;
    state.sessions_ended(user_id, ids);
    tracing::info!(user_id, "password reset");
    Ok(StatusCode::NO_CONTENT)
}
