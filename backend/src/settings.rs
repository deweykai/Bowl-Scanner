//! Settings shared by everyone and changed only by admins.
//!
//! The inventory key never leaves the server: the browser is told only whether
//! there is one, and asks the server to do anything that needs it.

use axum::{Json, extract::State, http::StatusCode};
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;

use crate::{
    AppState,
    auth::User,
    error::{AppError, Result},
    users::require_admin,
};

pub fn inventory_key(c: &Connection) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT value FROM settings WHERE name = 'inventory_key'",
        [],
        |r| r.get(0),
    )
    .optional()?)
}

#[derive(Deserialize)]
pub struct InventoryKey {
    key: String,
}

/// Saves the key after checking that it works.
pub async fn set_inventory_key(
    user: User,
    State(state): State<AppState>,
    Json(InventoryKey { key }): Json<InventoryKey>,
) -> Result<StatusCode> {
    // Before contacting the inventory, as well as when saving below.
    let admin = user.clone();
    state.db.call(move |c| require_admin(c, &admin)).await?;

    let key = key.trim().to_owned();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err(AppError::bad("Enter a valid inventory key."));
    }
    state.inventory.check_key(&key).await?;
    state
        .db
        .call(move |c| {
            require_admin(c, &user)?;
            c.execute(
                "INSERT OR REPLACE INTO settings (name, value) VALUES ('inventory_key', ?1)",
                [key],
            )?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

pub async fn remove_inventory_key(user: User, State(state): State<AppState>) -> Result<StatusCode> {
    state
        .db
        .call(move |c| {
            require_admin(c, &user)?;
            c.execute("DELETE FROM settings WHERE name = 'inventory_key'", [])?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}
