//! User management, for admins only.
//!
//! Admins cannot demote or delete themselves, so whoever makes a change is
//! still an admin afterwards and there is always at least one.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use rusqlite::{Connection, params};
use serde::Deserialize;

use crate::{
    AppState,
    auth::{
        NewUser, USER_COLUMNS, User, check_password, hash_password, insert_user, username_error,
    },
    error::{AppError, Result},
};

/// Checked inside each transaction, so two admins acting on each other at the
/// same moment cannot both succeed.
pub fn require_admin(c: &Connection, user: &User) -> Result<()> {
    let is_admin: bool = c.query_row(
        "SELECT is_admin AND deleted_at IS NULL FROM users WHERE id = ?1",
        [user.id],
        |r| r.get(0),
    )?;
    if !is_admin {
        return Err(AppError::Forbidden("Only admins can do that.".into()));
    }
    Ok(())
}

/// Everyone, including deleted users.
pub async fn list(admin: User, State(state): State<AppState>) -> Result<Json<Vec<User>>> {
    let users = state
        .db
        .call(move |c| {
            require_admin(c, &admin)?;
            let mut stmt = c.prepare(&format!(
                "SELECT {USER_COLUMNS} FROM users ORDER BY display_name COLLATE NOCASE"
            ))?;
            let users = stmt.query_map([], User::from_row)?;
            Ok(users.collect::<rusqlite::Result<_>>()?)
        })
        .await?;
    Ok(Json(users))
}

pub async fn create(
    admin: User,
    State(state): State<AppState>,
    Json(new): Json<NewUser>,
) -> Result<(StatusCode, Json<User>)> {
    let new = new.validate()?;
    let hash = hash_password(new.password.clone()).await?;
    let user = state
        .db
        .call(move |c| {
            require_admin(c, &admin)?;
            insert_user(c, &new, &hash)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(user)))
}

#[derive(Deserialize)]
pub struct UserUpdate {
    username: Option<String>,
    display_name: Option<String>,
    is_admin: Option<bool>,
    password: Option<String>,
}

/// Updates the given fields. A new password logs the user out everywhere.
pub async fn update(
    admin: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(update): Json<UserUpdate>,
) -> Result<Json<User>> {
    let username = update.username.map(|s| s.trim().to_owned());
    if username.as_deref() == Some("") {
        return Err(AppError::bad("Enter a username."));
    }
    let display_name = update.display_name.map(|s| s.trim().to_owned());
    if display_name.as_deref() == Some("") {
        return Err(AppError::bad("Enter a display name."));
    }
    if id == admin.id && update.is_admin == Some(false) {
        return Err(AppError::conflict(
            "You can't remove your own admin access.",
        ));
    }
    if id == admin.id && update.password.is_some() {
        return Err(AppError::conflict(
            "Change your own password on the Account page.",
        ));
    }
    let hash = match update.password {
        Some(password) => {
            check_password(&password)?;
            Some(hash_password(password).await?)
        }
        None => None,
    };
    let user = state
        .db
        .call(move |c| {
            require_admin(c, &admin)?;
            if hash.is_some() {
                c.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
            }
            c.query_row(
                &format!(
                    "UPDATE users SET username = coalesce(?2, username),
                                      display_name = coalesce(?3, display_name),
                                      is_admin = coalesce(?4, is_admin),
                                      password_hash = coalesce(?5, password_hash)
                     WHERE id = ?1 AND deleted_at IS NULL RETURNING {USER_COLUMNS}"
                ),
                params![id, username, display_name, update.is_admin, hash],
                User::from_row,
            )
            .map_err(|e| username_error(c, e, username.as_deref().unwrap_or_default()))
        })
        .await?;
    Ok(Json(user))
}

/// Marks a user as deleted. The row stays, because packages and bowls refer to
/// it, but the user can no longer log in.
pub async fn delete(
    admin: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<User>> {
    if id == admin.id {
        return Err(AppError::conflict("You can't delete yourself."));
    }
    let user = state
        .db
        .call(move |c| {
            require_admin(c, &admin)?;
            c.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
            Ok(c.query_row(
                &format!(
                    "UPDATE users SET deleted_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                     WHERE id = ?1 AND deleted_at IS NULL RETURNING {USER_COLUMNS}"
                ),
                [id],
                User::from_row,
            )?)
        })
        .await?;
    Ok(Json(user))
}

/// Lets a deleted user log in again, with the password they had.
pub async fn restore(
    admin: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<User>> {
    let user = state
        .db
        .call(move |c| {
            require_admin(c, &admin)?;
            Ok(c.query_row(
                &format!(
                    "UPDATE users SET deleted_at = NULL WHERE id = ?1 RETURNING {USER_COLUMNS}"
                ),
                [id],
                User::from_row,
            )?)
        })
        .await?;
    Ok(Json(user))
}
