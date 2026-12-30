use std::{
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{StatusCode, request::Parts},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    AppState,
    error::{AppError, Result, is_unique_violation},
};

const COOKIE: &str = "session";
const SESSION_SECONDS: i64 = 30 * 24 * 60 * 60;
const MIN_PASSWORD_CHARS: usize = 8;
pub const USER_COLUMNS: &str = "id, username, display_name, is_admin,
    deleted_at IS NOT NULL AS deleted,
    EXISTS (SELECT 1 FROM settings WHERE name = 'inventory_key') AS inventory_enabled";

#[derive(Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    /// Whether an inventory key is set, which is the same for every user.
    pub inventory_enabled: bool,
    pub is_admin: bool,
    pub deleted: bool,
}

impl User {
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get("id")?,
            username: r.get("username")?,
            display_name: r.get("display_name")?,
            inventory_enabled: r.get("inventory_enabled")?,
            is_admin: r.get("is_admin")?,
            deleted: r.get("deleted")?,
        })
    }
}

/// Taking a `User` argument is what makes a handler require a login.
impl FromRequestParts<AppState> for User {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let jar = CookieJar::from_headers(&parts.headers);
        current_user(state, &jar)
            .await?
            .ok_or_else(|| AppError::Unauthorized("Please log in.".into()))
    }
}

async fn current_user(state: &AppState, jar: &CookieJar) -> Result<Option<User>> {
    let Some(cookie) = jar.get(COOKIE) else {
        return Ok(None);
    };
    let hash = hash_token(cookie.value());
    state
        .db
        .call(move |c| {
            Ok(c.query_row(
                &format!(
                    "SELECT {USER_COLUMNS} FROM users WHERE deleted_at IS NULL AND id =
                     (SELECT user_id FROM sessions WHERE token_hash = ?1 AND expires_at > ?2)"
                ),
                params![hash, now()],
                User::from_row,
            )
            .optional()?)
        })
        .await
}

#[derive(Serialize)]
pub struct SessionInfo {
    setup_required: bool,
    user: Option<User>,
}

pub async fn session(State(state): State<AppState>, jar: CookieJar) -> Result<Json<SessionInfo>> {
    let user = current_user(&state, &jar).await?;
    let setup_required = user.is_none() && !state.db.call(any_users).await?;
    Ok(Json(SessionInfo {
        setup_required,
        user,
    }))
}

#[derive(Deserialize)]
pub struct NewUser {
    pub username: String,
    pub display_name: String,
    pub password: String,
    #[serde(default)]
    pub is_admin: bool,
}

impl NewUser {
    pub fn validate(mut self) -> Result<Self> {
        self.username = self.username.trim().to_owned();
        if self.username.is_empty() {
            return Err(AppError::bad("Enter a username."));
        }
        self.display_name = self.display_name.trim().to_owned();
        if self.display_name.is_empty() {
            self.display_name = self.username.clone();
        }
        check_password(&self.password)?;
        Ok(self)
    }
}

/// Creates the first user, who is an admin. Only works while there are no users at all.
pub async fn setup(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(new): Json<NewUser>,
) -> Result<(CookieJar, Json<User>)> {
    let mut new = new.validate()?;
    new.is_admin = true;
    let hash = hash_password(new.password.clone()).await?;
    let (user, token) = state
        .db
        .call(move |c| {
            if any_users(c)? {
                return Err(AppError::conflict(
                    "Setup is already complete. Please log in.",
                ));
            }
            let user = insert_user(c, &new, &hash)?;
            let token = start_session(c, user.id)?;
            Ok((user, token))
        })
        .await?;
    Ok((jar.add(session_cookie(&state, token)), Json(user)))
}

#[derive(Deserialize)]
pub struct Credentials {
    username: String,
    password: String,
}

pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(creds): Json<Credentials>,
) -> Result<(CookieJar, Json<User>)> {
    let username = creds.username.trim().to_owned();
    let found = state
        .db
        .call(move |c| {
            Ok(c.query_row(
                &format!(
                    "SELECT {USER_COLUMNS}, password_hash FROM users
                     WHERE username = ?1 AND deleted_at IS NULL"
                ),
                [username],
                |r| Ok((User::from_row(r)?, r.get("password_hash")?)),
            )
            .optional()?)
        })
        .await?;
    let (user, hash) = match found {
        Some((user, hash)) => (Some(user), Some(hash)),
        None => (None, None),
    };
    let matches = verify_password(creds.password, hash).await?;
    let Some(user) = user.filter(|_| matches) else {
        return Err(AppError::Unauthorized(
            "Incorrect username or password.".into(),
        ));
    };
    let id = user.id;
    let token = state.db.call(move |c| start_session(c, id)).await?;
    Ok((jar.add(session_cookie(&state, token)), Json(user)))
}

pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode)> {
    if let Some(cookie) = jar.get(COOKIE) {
        let hash = hash_token(cookie.value());
        state
            .db
            .call(move |c| Ok(c.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash])?))
            .await?;
    }
    let jar = jar.remove(Cookie::build(COOKIE).path("/"));
    Ok((jar, StatusCode::NO_CONTENT))
}

#[derive(Deserialize)]
pub struct ProfileUpdate {
    display_name: String,
}

pub async fn update_me(
    user: User,
    State(state): State<AppState>,
    Json(update): Json<ProfileUpdate>,
) -> Result<Json<User>> {
    let display_name = update.display_name.trim().to_owned();
    if display_name.is_empty() {
        return Err(AppError::bad("Enter a display name."));
    }
    let user = state
        .db
        .call(move |c| {
            Ok(c.query_row(
                &format!(
                    "UPDATE users SET display_name = ?2 WHERE id = ?1 RETURNING {USER_COLUMNS}"
                ),
                params![user.id, display_name],
                User::from_row,
            )?)
        })
        .await?;
    Ok(Json(user))
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current_password: String,
    new_password: String,
}

/// Changes the password and logs the user out everywhere else.
pub async fn change_password(
    user: User,
    State(state): State<AppState>,
    jar: CookieJar,
    Json(change): Json<PasswordChange>,
) -> Result<StatusCode> {
    check_password(&change.new_password)?;
    let old_hash: String = state
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT password_hash FROM users WHERE id = ?1",
                [user.id],
                |r| r.get(0),
            )?)
        })
        .await?;
    if !verify_password(change.current_password, Some(old_hash)).await? {
        return Err(AppError::bad("Your current password is incorrect."));
    }
    let new_hash = hash_password(change.new_password).await?;
    let this_session = jar.get(COOKIE).map(|c| hash_token(c.value()));
    state
        .db
        .call(move |c| {
            c.execute(
                "UPDATE users SET password_hash = ?2 WHERE id = ?1",
                params![user.id, new_hash],
            )?;
            c.execute(
                "DELETE FROM sessions WHERE user_id = ?1 AND token_hash IS NOT ?2",
                params![user.id, this_session],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn any_users(c: &Connection) -> Result<bool> {
    Ok(c.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |r| r.get(0))?)
}

pub fn insert_user(c: &Connection, new: &NewUser, hash: &str) -> Result<User> {
    c.query_row(
        &format!(
            "INSERT INTO users (username, display_name, password_hash, is_admin)
             VALUES (?1, ?2, ?3, ?4) RETURNING {USER_COLUMNS}"
        ),
        params![new.username, new.display_name, hash, new.is_admin],
        User::from_row,
    )
    .map_err(|e| username_error(c, e, &new.username))
}

/// Explains a username that is already taken, possibly by a deleted user.
pub fn username_error(c: &Connection, e: rusqlite::Error, username: &str) -> AppError {
    if !is_unique_violation(&e) {
        return e.into();
    }
    let deleted = c.query_row(
        "SELECT deleted_at IS NOT NULL FROM users WHERE username = ?1",
        [username],
        |r| r.get(0),
    );
    AppError::conflict(match deleted {
        Ok(true) => "A deleted user has that username. Restore them, or choose another.",
        _ => "That username is already taken.",
    })
}

fn start_session(c: &Connection, user_id: i64) -> Result<String> {
    let token = random_hex();
    c.execute("DELETE FROM sessions WHERE expires_at <= ?1", [now()])?;
    c.execute(
        "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
        params![hash_token(&token), user_id, now() + SESSION_SECONDS],
    )?;
    Ok(token)
}

fn session_cookie(state: &AppState, token: String) -> Cookie<'static> {
    let mut cookie = Cookie::new(COOKIE, token);
    cookie.set_path("/");
    cookie.set_http_only(true);
    // Strict is also the CSRF defence: other sites' requests carry no session.
    cookie.set_same_site(SameSite::Strict);
    cookie.set_secure(state.secure_cookies);
    cookie.set_max_age(time::Duration::seconds(SESSION_SECONDS));
    cookie
}

pub fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(AppError::BadRequest(format!(
            "Use a password of at least {MIN_PASSWORD_CHARS} characters."
        )));
    }
    Ok(())
}

/// Password hashing is deliberately slow, so it runs off the async threads.
pub async fn hash_password(password: String) -> Result<String> {
    tokio::task::spawn_blocking(move || hash_blocking(&password))
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .map_err(|e| AppError::Internal(anyhow::anyhow!("hashing password: {e}")))
}

fn hash_blocking(password: &str) -> argon2::password_hash::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

/// With no stored hash (unknown user) this still does the same work, so
/// response times do not reveal which usernames exist.
async fn verify_password(password: String, hash: Option<String>) -> Result<bool> {
    static DUMMY: LazyLock<String> =
        LazyLock::new(|| hash_blocking("no such user").expect("hashing a constant"));
    tokio::task::spawn_blocking(move || {
        let known = hash.is_some();
        let hash = hash.unwrap_or_else(|| DUMMY.clone());
        let parsed = PasswordHash::new(&hash)
            .map_err(|e| AppError::Internal(anyhow::anyhow!("stored password hash: {e}")))?;
        let matches = Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
        Ok(known && matches)
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))?
}

/// 256 bits of randomness as hex.
pub fn random_hex() -> String {
    to_hex(&rand::random::<[u8; 32]>())
}

fn hash_token(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
