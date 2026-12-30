use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Redirect},
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    auth::{User, random_hex},
    error::{AppError, Result, is_unique_violation},
    packages::{self, reference},
    settings, verify,
};

#[derive(Serialize)]
pub struct Bowl {
    pub id: i64,
    pub package_id: i64,
    #[serde(flatten)]
    pub details: Details,
    pub status: String,
    pub status_detail: String,
    /// Display name of whoever verified the bowl by hand.
    pub verified_by: Option<String>,
    /// Whether a lookup found the bowl, so its product page can be opened.
    pub in_inventory: bool,
    pub photos: Vec<Photo>,
}

/// The facts recorded about a bowl. Blank means unknown.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Details {
    pub serial: String,
    pub size: String,
    pub note: String,
    pub previous_location: String,
    pub alchemy: String,
}

impl Details {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            serial: r.get("serial")?,
            size: r.get("size")?,
            note: r.get("note")?,
            previous_location: r.get("previous_location")?,
            alchemy: r.get("alchemy")?,
        })
    }

    /// How a bowl is named to users: [serial] size note alchemy, skipping
    /// blanks. The frontend's `bowlName` does the same.
    pub fn name(&self) -> String {
        let serial = match self.serial.as_str() {
            "" => "No serial number",
            serial => serial,
        };
        let mut name = format!("[{serial}]");
        for part in [&self.size, &self.note, &self.alchemy] {
            if !part.is_empty() {
                name.push(' ');
                name.push_str(part);
            }
        }
        name
    }

    pub fn load(c: &Connection, bowl_id: i64) -> Result<Self> {
        Ok(c.query_row(
            "SELECT * FROM bowls WHERE id = ?1",
            [bowl_id],
            Self::from_row,
        )?)
    }

    pub fn save(&self, c: &Connection, bowl_id: i64) -> Result<()> {
        c.execute(
            "UPDATE bowls SET serial = ?2, size = ?3, note = ?4, previous_location = ?5,
                              alchemy = ?6
             WHERE id = ?1",
            params![
                bowl_id,
                self.serial,
                self.size,
                self.note,
                self.previous_location,
                self.alchemy
            ],
        )
        .map_err(|e| {
            if is_unique_violation(&e) {
                AppError::Conflict(format!(
                    "Serial number {} is already in this package.",
                    self.serial
                ))
            } else {
                e.into()
            }
        })?;
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Photo {
    pub id: i64,
    pub kind: PhotoKind,
}

fn photos(c: &Connection, bowl_id: i64) -> Result<Vec<Photo>> {
    let mut stmt =
        c.prepare_cached("SELECT id, kind FROM photos WHERE bowl_id = ?1 ORDER BY id")?;
    let rows = stmt.query_map([bowl_id], |r| {
        Ok(Photo {
            id: r.get(0)?,
            kind: match r.get_ref(1)?.as_str()? {
                "label" => PhotoKind::Label,
                _ => PhotoKind::Extra,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

const SELECT: &str = "SELECT b.*, u.display_name AS verifier
                      FROM bowls b LEFT JOIN users u ON u.id = b.verified_by";

fn from_row(r: &Row) -> rusqlite::Result<Bowl> {
    Ok(Bowl {
        id: r.get("id")?,
        package_id: r.get("package_id")?,
        details: Details::from_row(r)?,
        status: r.get("status")?,
        status_detail: r.get("status_detail")?,
        verified_by: r.get("verifier")?,
        in_inventory: r.get::<_, Option<i64>>("inventory_id")?.is_some(),
        photos: Vec::new(),
    })
}

fn load(c: &Connection, id: i64) -> Result<Bowl> {
    let mut bowl = c.query_row(&format!("{SELECT} WHERE b.id = ?1"), [id], from_row)?;
    bowl.photos = photos(c, id)?;
    Ok(bowl)
}

pub fn for_package(c: &Connection, package_id: i64) -> Result<Vec<Bowl>> {
    let mut stmt = c.prepare(&format!("{SELECT} WHERE b.package_id = ?1 ORDER BY b.id"))?;
    let rows = stmt.query_map([package_id], from_row)?;
    let mut bowls = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    for bowl in &mut bowls {
        bowl.photos = photos(c, bowl.id)?;
    }
    Ok(bowls)
}

/// Fails unless the bowl exists and the user may change its package.
fn require_editable(c: &Connection, bowl_id: i64, user: &User) -> Result<()> {
    let package_id = c.query_row(
        "SELECT package_id FROM bowls WHERE id = ?1",
        [bowl_id],
        |r| r.get(0),
    )?;
    packages::require_editable(c, package_id, user)
}

/// A bowl entry together with the package it is recorded in.
#[derive(Serialize)]
pub struct BowlListing {
    id: i64,
    #[serde(flatten)]
    details: Details,
    status: String,
    package_id: i64,
    package_reference: String,
    package_date: String,
    source: String,
    destination: String,
}

/// Every bowl entry in every package, newest first.
pub async fn list(_: User, State(state): State<AppState>) -> Result<Json<Vec<BowlListing>>> {
    let bowls = state
        .db
        .call(|c| {
            let mut stmt = c.prepare(
                "SELECT b.*, p.package_date, p.source, p.destination
                 FROM bowls b JOIN packages p ON p.id = b.package_id ORDER BY b.id DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                let package_id = r.get("package_id")?;
                Ok(BowlListing {
                    id: r.get("id")?,
                    details: Details::from_row(r)?,
                    status: r.get("status")?,
                    package_id,
                    package_reference: reference(package_id),
                    package_date: r.get("package_date")?,
                    source: r.get("source")?,
                    destination: r.get("destination")?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await?;
    Ok(Json(bowls))
}

pub async fn create(
    user: User,
    State(state): State<AppState>,
    Path(package_id): Path<i64>,
) -> Result<(StatusCode, Json<Bowl>)> {
    let bowl = state
        .db
        .call(move |c| {
            packages::require_editable(c, package_id, &user)?;
            c.execute("INSERT INTO bowls (package_id) VALUES (?1)", [package_id])?;
            load(c, c.last_insert_rowid())
        })
        .await?;
    Ok((StatusCode::CREATED, Json(bowl)))
}

#[derive(Deserialize)]
pub struct BowlUpdate {
    serial: Option<String>,
    size: Option<String>,
    note: Option<String>,
    previous_location: Option<String>,
    alchemy: Option<String>,
}

/// Updates the given fields. Changing a verified bowl means it has to be
/// verified again.
pub async fn update(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(update): Json<BowlUpdate>,
) -> Result<Json<Bowl>> {
    let bowl = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            let before = Details::load(c, id)?;
            let pick = |new: Option<String>, old: &String| {
                new.map_or_else(|| old.clone(), |s| s.trim().to_owned())
            };
            let after = Details {
                serial: pick(update.serial, &before.serial),
                size: pick(update.size, &before.size),
                note: pick(update.note, &before.note),
                previous_location: pick(update.previous_location, &before.previous_location),
                alchemy: pick(update.alchemy, &before.alchemy),
            };
            if after.serial != before.serial {
                c.execute("UPDATE bowls SET inventory_id = NULL WHERE id = ?1", [id])?;
            }
            if after != before {
                after.save(c, id)?;
                c.execute(
                    "UPDATE bowls SET status = 'failed', verified_by = NULL,
                            status_detail = 'Changed since it was verified.'
                     WHERE id = ?1 AND status = 'verified'",
                    [id],
                )?;
            }
            load(c, id)
        })
        .await?;
    Ok(Json(bowl))
}

pub async fn delete(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode> {
    let files = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            let mut stmt = c.prepare("SELECT filename FROM photos WHERE bowl_id = ?1")?;
            let files = stmt
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            c.execute("DELETE FROM bowls WHERE id = ?1", [id])?;
            Ok(files)
        })
        .await?;
    for file in files {
        remove_file(&state, &file).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Lookup {
    /// The serial number the user sees, which must be the saved one.
    serial: String,
}

/// Fills in a bowl from the inventory and verifies it. The serial number
/// decides which bowl it is, so what the inventory says replaces what was
/// entered. Details the inventory lacks are kept but need checking by hand.
pub async fn lookup(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(Lookup { serial }): Json<Lookup>,
) -> Result<Json<Bowl>> {
    let serial = serial.trim().to_owned();
    if serial.is_empty() {
        return Err(AppError::bad("Enter the serial number first."));
    }
    let (expected, requester) = (serial.clone(), user.clone());
    let key: Option<String> = state
        .db
        .call(move |c| {
            require_editable(c, id, &requester)?;
            require_serial(c, id, &expected)?;
            settings::inventory_key(c)
        })
        .await?;
    let key = key.ok_or_else(|| AppError::bad("An admin needs to add the inventory key first."))?;
    let found = state.inventory.find(&key, &serial).await?;

    let bowl = state
        .db
        .call(move |c| {
            // The bowl may have changed while the inventory was answering.
            require_editable(c, id, &user)?;
            require_serial(c, id, &serial)?;
            let inventory_id = found.as_ref().map(|f| f.id);
            let (status, detail) = match found.map(|f| f.details) {
                Some(found) => {
                    let missing: Vec<&str> = [
                        ("size", &found.size),
                        ("note", &found.note),
                        ("alchemy", &found.alchemy),
                    ]
                    .into_iter()
                    .filter(|(_, value)| value.is_empty())
                    .map(|(name, _)| name)
                    .collect();
                    let before = Details::load(c, id)?;
                    let pick = |new: String, old: String| if new.is_empty() { old } else { new };
                    Details {
                        serial: before.serial,
                        size: pick(found.size, before.size),
                        note: pick(found.note, before.note),
                        alchemy: pick(found.alchemy, before.alchemy),
                        previous_location: pick(found.previous_location, before.previous_location),
                    }
                    .save(c, id)?;
                    if missing.is_empty() {
                        ("verified", "Verified from the inventory.".to_owned())
                    } else {
                        let missing = missing.join(", ");
                        (
                            "failed",
                            format!(
                                "The inventory has no {missing} for this bowl. Check it by hand."
                            ),
                        )
                    }
                }
                None => (
                    "failed",
                    format!("Serial number {serial} isn't a bowl in the inventory."),
                ),
            };
            c.execute(
                "UPDATE bowls SET status = ?2, status_detail = ?3, verified_by = NULL,
                                  inventory_id = ?4
                 WHERE id = ?1",
                params![id, status, detail, inventory_id],
            )?;
            load(c, id)
        })
        .await?;
    Ok(Json(bowl))
}

/// Sends the browser to the bowl's product page in Odoo.
pub async fn show_product(
    _: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Redirect> {
    let product: Option<i64> = state
        .db
        .call(move |c| {
            Ok(
                c.query_row("SELECT inventory_id FROM bowls WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?,
            )
        })
        .await?;
    let product = product.ok_or(AppError::NotFound)?;
    Ok(Redirect::to(&state.inventory.product_url(product)))
}

fn require_serial(c: &Connection, bowl_id: i64, serial: &str) -> Result<()> {
    if Details::load(c, bowl_id)?.serial != serial {
        return Err(AppError::conflict(
            "The serial number changed before it could be looked up. Try again.",
        ));
    }
    Ok(())
}

/// Marks a bowl as verified by the current user.
pub async fn verify(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Bowl>> {
    let bowl = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            let bowl = load(c, id)?;
            if bowl.status == "checking" {
                return Err(AppError::conflict("This bowl is still being checked."));
            }
            if bowl.details.serial.is_empty() {
                return Err(AppError::conflict(
                    "Enter the serial number before verifying.",
                ));
            }
            c.execute(
                "UPDATE bowls SET status = 'verified', status_detail = '', verified_by = ?2
                 WHERE id = ?1 AND status <> 'verified'",
                params![id, user.id],
            )?;
            load(c, id)
        })
        .await?;
    Ok(Json(bowl))
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PhotoKind {
    Label,
    Extra,
}

#[derive(Deserialize)]
pub struct UploadQuery {
    kind: PhotoKind,
}

/// Stores the photo in the request body. A label photo replaces any earlier
/// one and starts a background check of the bowl.
pub async fn upload_photo(
    user: User,
    State(state): State<AppState>,
    Path(bowl_id): Path<i64>,
    Query(UploadQuery { kind }): Query<UploadQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<Bowl>)> {
    let (extension, content_type) = image_type(&body)
        .ok_or_else(|| AppError::bad("Photos must be JPEG, PNG or WebP images."))?;
    // Check before writing the file, and again when recording it below.
    let uploader = user.clone();
    state
        .db
        .call(move |c| require_editable(c, bowl_id, &uploader))
        .await?;

    let filename = format!("{}.{extension}", random_hex());
    tokio::fs::write(state.photo_dir.join(&filename), &body).await?;

    let stored_name = filename.clone();
    let recorded = state
        .db
        .call(move |c| {
            require_editable(c, bowl_id, &user)?;
            let mut replaced: Option<String> = None;
            let mut check_id: Option<i64> = None;
            if kind == PhotoKind::Label {
                replaced = c
                    .query_row(
                        "DELETE FROM photos WHERE bowl_id = ?1 AND kind = 'label'
                         RETURNING filename",
                        [bowl_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                check_id = Some(c.query_row(
                    "UPDATE bowls SET status = 'checking', status_detail = '',
                            verified_by = NULL, check_id = check_id + 1
                     WHERE id = ?1 RETURNING check_id",
                    [bowl_id],
                    |r| r.get(0),
                )?);
            }
            let kind = match kind {
                PhotoKind::Label => "label",
                PhotoKind::Extra => "extra",
            };
            c.execute(
                "INSERT INTO photos (bowl_id, kind, filename, content_type)
                 VALUES (?1, ?2, ?3, ?4)",
                params![bowl_id, kind, stored_name, content_type],
            )?;
            Ok((load(c, bowl_id)?, replaced, check_id))
        })
        .await;

    let (bowl, replaced, check_id) = match recorded {
        Ok(ok) => ok,
        Err(e) => {
            remove_file(&state, &filename).await;
            return Err(e);
        }
    };
    if let Some(old) = replaced {
        remove_file(&state, &old).await;
    }
    if let Some(check_id) = check_id {
        verify::spawn_check(&state, bowl_id, check_id);
    }
    Ok((StatusCode::CREATED, Json(bowl)))
}

pub async fn show_photo(
    _: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse> {
    let (filename, content_type): (String, String) = state
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT filename, content_type FROM photos WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .await?;
    let bytes = tokio::fs::read(state.photo_dir.join(filename)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            // Photo ids are never reused and photos never change.
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable".into(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        bytes,
    ))
}

/// Deletes an additional photo. Label photos can only be replaced.
pub async fn delete_photo(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Bowl>> {
    let (bowl, filename) = state
        .db
        .call(move |c| {
            let (bowl_id, kind, filename): (i64, String, String) = c.query_row(
                "SELECT bowl_id, kind, filename FROM photos WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            require_editable(c, bowl_id, &user)?;
            if kind == "label" {
                return Err(AppError::conflict(
                    "A label photo can be replaced but not deleted.",
                ));
            }
            c.execute("DELETE FROM photos WHERE id = ?1", [id])?;
            Ok((load(c, bowl_id)?, filename))
        })
        .await?;
    remove_file(&state, &filename).await;
    Ok(Json(bowl))
}

/// Removes a photo the database no longer refers to. Failure only wastes disk
/// space, so it is logged rather than reported.
pub async fn remove_file(state: &AppState, filename: &str) {
    if let Err(e) = tokio::fs::remove_file(state.photo_dir.join(filename)).await {
        tracing::warn!("could not remove photo {filename}: {e}");
    }
}

/// Identifies an image by its contents, ignoring what the client claims.
fn image_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}
