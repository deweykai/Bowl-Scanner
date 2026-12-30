//! Background checking of bowls from their label photo.
//!
//! The label reading (OCR) and data lookup are not built yet. To add them,
//! implement [`Verifier`] and pass it to `AppState::open` in `main.rs` in place
//! of [`NotConfigured`]; everything around it already works.

use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use rusqlite::{OptionalExtension, params};

pub use crate::bowls::Details;
use crate::{
    AppState,
    error::{AppError, Result},
};

const TIMEOUT: Duration = Duration::from_secs(60);

#[async_trait]
pub trait Verifier: Send + Sync + 'static {
    /// Reads the label photo and looks the bowl up, returning what was found
    /// (blank for anything unknown). An error is a message to show the user.
    async fn check(&self, label_photo: PathBuf) -> Result<Details, String>;
}

/// Stands in until OCR exists: every check asks for an inventory lookup instead.
pub struct NotConfigured;

#[async_trait]
impl Verifier for NotConfigured {
    async fn check(&self, _: PathBuf) -> Result<Details, String> {
        Err(
            "Label photos can't be read automatically yet. Look the bowl up in the inventory."
                .into(),
        )
    }
}

pub fn spawn_check(state: &AppState, bowl_id: i64, check_id: i64) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = run_check(&state, bowl_id, check_id).await {
            tracing::error!("checking bowl {bowl_id}: {e:?}");
        }
    });
}

/// Restarts checks that were interrupted when the server last stopped.
pub async fn resume_pending(state: &AppState) -> anyhow::Result<()> {
    let checks: Vec<(i64, i64)> = state
        .db
        .call(|c| {
            let mut stmt = c.prepare("SELECT id, check_id FROM bowls WHERE status = 'checking'")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    for (bowl_id, check_id) in checks {
        spawn_check(state, bowl_id, check_id);
    }
    Ok(())
}

async fn run_check(state: &AppState, bowl_id: i64, check_id: i64) -> Result<()> {
    let filename: Option<String> = state
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT filename FROM photos WHERE bowl_id = ?1 AND kind = 'label'",
                [bowl_id],
                |r| r.get(0),
            )
            .optional()?)
        })
        .await?;
    let Some(filename) = filename else {
        return Ok(()); // The bowl was deleted.
    };

    // A separate task, so that even a panic ends in a "failed" bowl rather
    // than one stuck on "checking".
    let verifier = state.verifier.clone();
    let path = state.photo_dir.join(filename);
    let mut task = tokio::spawn(async move { verifier.check(path).await });
    let found = match tokio::time::timeout(TIMEOUT, &mut task).await {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => {
            tracing::error!("verifier crashed on bowl {bowl_id}: {e}");
            Err("The automatic check failed unexpectedly.".into())
        }
        Err(_) => {
            task.abort();
            Err("The automatic check took too long.".into())
        }
    };

    state
        .db
        .call(move |c| {
            // Skip if the bowl was deleted or its label replaced meanwhile.
            let current = c
                .query_row(
                    "SELECT 1 FROM bowls WHERE id = ?1 AND check_id = ?2 AND status = 'checking'",
                    [bowl_id, check_id],
                    |_| Ok(()),
                )
                .optional()?;
            if current.is_none() {
                return Ok(());
            }
            let result = match found {
                Ok(found) => {
                    let (merged, result) = merge(Details::load(c, bowl_id)?, found);
                    match merged.save(c, bowl_id) {
                        Ok(()) => result,
                        Err(AppError::Conflict(message)) => Err(message),
                        Err(e) => return Err(e),
                    }
                }
                Err(message) => Err(message),
            };
            let (status, detail) = match result {
                Ok(()) => ("verified", String::new()),
                Err(message) => ("failed", message),
            };
            c.execute(
                "UPDATE bowls SET status = ?2, status_detail = ?3 WHERE id = ?1",
                params![bowl_id, status, detail],
            )?;
            Ok(())
        })
        .await
}

/// Fills blanks in what the user `entered` with what was `found`. Anything the
/// user typed is kept, and a disagreement fails the check. Notes are free text,
/// so they are filled in but not compared.
fn merge(entered: Details, found: Details) -> (Details, Result<(), String>) {
    let mut mismatches = Vec::new();
    let mut field = |name: &str, entered: String, found: String| {
        let found = found.trim();
        if entered.is_empty() {
            return found.to_owned();
        }
        if !found.is_empty() && entered.to_lowercase() != found.to_lowercase() {
            mismatches.push(format!("{name} was found as “{found}”"));
        }
        entered
    };
    let merged = Details {
        serial: field("serial number", entered.serial, found.serial),
        size: field("size", entered.size, found.size),
        previous_location: field(
            "previous location",
            entered.previous_location,
            found.previous_location,
        ),
        alchemy: field("alchemy", entered.alchemy, found.alchemy),
        note: if entered.note.is_empty() {
            found.note.trim().to_owned()
        } else {
            entered.note
        },
    };
    let result = if merged.serial.is_empty() {
        Err("No serial number could be read from the label.".into())
    } else if !mismatches.is_empty() {
        Err(format!("Doesn't match: {}.", mismatches.join(", ")))
    } else {
        Ok(())
    };
    (merged, result)
}
