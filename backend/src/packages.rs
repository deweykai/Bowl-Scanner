use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    auth::User,
    bowls::{self, Bowl},
    error::{AppError, Result},
    photos,
};

#[derive(Clone, Serialize)]
pub struct Package {
    pub id: i64,
    pub reference: String,
    /// Free text from the user, unlike `reference`, which is assigned.
    pub reference_number: String,
    pub source: String,
    pub destination: String,
    pub package_date: String,
    pub status: String,
    /// Display name of the creator.
    pub created_by: String,
    pub created_by_id: i64,
    pub closed_at: Option<String>,
    pub bowl_count: i64,
    pub verified_count: i64,
}

const SELECT: &str = "
    SELECT p.*, u.display_name AS creator,
           (SELECT count(*) FROM bowls b WHERE b.package_id = p.id) AS bowl_count,
           (SELECT count(*) FROM bowls b WHERE b.package_id = p.id
                                           AND b.status = 'verified') AS verified_count
    FROM packages p JOIN users u ON u.id = p.created_by";

/// The number shown to users, such as PKG0003.
pub fn reference(id: i64) -> String {
    format!("PKG{id:04}")
}

impl Package {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        let id = r.get("id")?;
        Ok(Self {
            id,
            reference: reference(id),
            reference_number: r.get("reference_number")?,
            source: r.get("source")?,
            destination: r.get("destination")?,
            package_date: r.get("package_date")?,
            status: r.get("status")?,
            created_by: r.get("creator")?,
            created_by_id: r.get("created_by")?,
            closed_at: r.get("closed_at")?,
            bowl_count: r.get("bowl_count")?,
            verified_count: r.get("verified_count")?,
        })
    }

    fn load(c: &Connection, id: i64) -> Result<Self> {
        Ok(c.query_row(&format!("{SELECT} WHERE p.id = ?1"), [id], Self::from_row)?)
    }
}

/// Fails unless the package exists and is the user's own, or they are an admin.
/// Anyone may look at a package, but every change to one must pass this.
fn require_owner(c: &Connection, id: i64, user: &User) -> Result<()> {
    let owner: i64 = c.query_row("SELECT created_by FROM packages WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    if owner != user.id && !user.is_admin {
        return Err(AppError::Forbidden(
            "Only the person who created this package, or an admin, can change it.".into(),
        ));
    }
    Ok(())
}

/// Fails unless the user may change the package and it is still pending.
pub fn require_editable(c: &Connection, id: i64, user: &User) -> Result<()> {
    require_owner(c, id, user)?;
    let status: String = c.query_row("SELECT status FROM packages WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    if status != "pending" {
        return Err(AppError::conflict(
            "This package is confirmed. Reopen it to make changes.",
        ));
    }
    Ok(())
}

/// Every package, newest first.
pub fn all(c: &Connection) -> Result<Vec<Package>> {
    let mut stmt = c.prepare(&format!("{SELECT} ORDER BY p.id DESC"))?;
    let rows = stmt.query_map([], Package::from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub async fn list(_: User, State(state): State<AppState>) -> Result<Json<Vec<Package>>> {
    let packages = state.db.call(all).await?;
    Ok(Json(packages))
}

#[derive(Deserialize)]
pub struct NewPackage {
    /// Today's date where the user is, which the server cannot know.
    package_date: String,
    source: String,
    /// May be blank, to be filled in later.
    destination: String,
}

pub async fn create(
    user: User,
    State(state): State<AppState>,
    Json(new): Json<NewPackage>,
) -> Result<(StatusCode, Json<Package>)> {
    check_date(&new.package_date)?;
    let source = new.source.trim().to_owned();
    if source.is_empty() {
        return Err(AppError::bad("A package needs a source."));
    }
    let destination = new.destination.trim().to_owned();
    let package = state
        .db
        .call(move |c| {
            c.execute(
                "INSERT INTO packages (source, destination, package_date, created_by)
                 VALUES (?1, ?2, ?3, ?4)",
                params![source, destination, new.package_date, user.id],
            )?;
            Package::load(c, c.last_insert_rowid())
        })
        .await?;
    Ok((StatusCode::CREATED, Json(package)))
}

#[derive(Serialize)]
pub struct PackageDetail {
    #[serde(flatten)]
    package: Package,
    /// Photos of the package itself.
    photos: Vec<PackagePhoto>,
    bowls: Vec<Bowl>,
}

pub async fn show(
    _: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<PackageDetail>> {
    let detail = state
        .db
        .call(move |c| {
            Ok(PackageDetail {
                package: Package::load(c, id)?,
                photos: load_photos(c, id)?,
                bowls: bowls::for_package(c, id)?,
            })
        })
        .await?;
    Ok(Json(detail))
}

#[derive(Deserialize)]
pub struct PackageUpdate {
    reference_number: Option<String>,
    source: Option<String>,
    destination: Option<String>,
    package_date: Option<String>,
}

pub async fn update(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(update): Json<PackageUpdate>,
) -> Result<Json<Package>> {
    let source = update.source.map(|s| s.trim().to_owned());
    if source.as_deref() == Some("") {
        return Err(AppError::bad("A package needs a source."));
    }
    let destination = update.destination.map(|s| s.trim().to_owned());
    let reference_number = update.reference_number.map(|s| s.trim().to_owned());
    if let Some(date) = &update.package_date {
        check_date(date)?;
    }
    let package = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            c.execute(
                "UPDATE packages SET source = coalesce(?2, source),
                                     destination = coalesce(?3, destination),
                                     package_date = coalesce(?4, package_date),
                                     reference_number = coalesce(?5, reference_number)
                 WHERE id = ?1",
                params![
                    id,
                    source,
                    destination,
                    update.package_date,
                    reference_number
                ],
            )?;
            Package::load(c, id)
        })
        .await?;
    Ok(Json(package))
}

/// Deletes a pending package with its bowls and photos. Its reference is not
/// used again.
pub async fn delete(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode> {
    let files = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            let mut stmt = c.prepare(
                "SELECT filename FROM photos
                 WHERE bowl_id IN (SELECT id FROM bowls WHERE package_id = ?1)
                 UNION ALL SELECT filename FROM package_photos WHERE package_id = ?1",
            )?;
            let files = stmt
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            c.execute("DELETE FROM packages WHERE id = ?1", [id])?;
            Ok(files)
        })
        .await?;
    for file in files {
        photos::remove(&state, &file).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Confirms a package, which makes it read-only. Shown to users as "confirmed";
/// the stored status is "closed".
pub async fn close(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Package>> {
    let package = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            let package = Package::load(c, id)?;
            if package.destination.is_empty() {
                return Err(AppError::conflict("Set a destination before confirming."));
            }
            if package.bowl_count == 0 {
                return Err(AppError::conflict(
                    "Add at least one bowl before confirming.",
                ));
            }
            if package.verified_count < package.bowl_count {
                return Err(AppError::conflict(
                    "Every bowl must be verified before confirming.",
                ));
            }
            c.execute(
                "UPDATE packages SET status = 'closed',
                        closed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
                [id],
            )?;
            Package::load(c, id)
        })
        .await?;
    Ok(Json(package))
}

/// Makes a closed package editable again. Its bowls stay verified.
pub async fn reopen(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Package>> {
    let package = state
        .db
        .call(move |c| {
            require_owner(c, id, &user)?;
            c.execute(
                "UPDATE packages SET status = 'pending', closed_at = NULL WHERE id = ?1",
                [id],
            )?;
            Package::load(c, id)
        })
        .await?;
    Ok(Json(package))
}

fn check_date(date: &str) -> Result<()> {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    time::Date::parse(date, &format)
        .map(|_| ())
        .map_err(|_| AppError::bad("Enter a valid date."))
}

#[derive(Serialize)]
pub struct PackagePhoto {
    id: i64,
}

fn load_photos(c: &Connection, package_id: i64) -> Result<Vec<PackagePhoto>> {
    let mut stmt = c.prepare("SELECT id FROM package_photos WHERE package_id = ?1 ORDER BY id")?;
    let rows = stmt.query_map([package_id], |r| Ok(PackagePhoto { id: r.get(0)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Stores the photo in the request body and returns all of the package's own.
pub async fn upload_photo(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<(StatusCode, Json<Vec<PackagePhoto>>)> {
    photos::image_type(&body)?;
    // Check before writing the file, and again when recording it below.
    let uploader = user.clone();
    state
        .db
        .call(move |c| require_editable(c, id, &uploader))
        .await?;

    let stored = photos::store(&state, &body).await?;
    let photo = stored.clone();
    let recorded = state
        .db
        .call(move |c| {
            require_editable(c, id, &user)?;
            c.execute(
                "INSERT INTO package_photos (package_id, filename, content_type)
                 VALUES (?1, ?2, ?3)",
                params![id, photo.filename, photo.content_type],
            )?;
            load_photos(c, id)
        })
        .await;
    match recorded {
        Ok(photos) => Ok((StatusCode::CREATED, Json(photos))),
        Err(e) => {
            photos::remove(&state, &stored.filename).await;
            Err(e)
        }
    }
}

pub async fn show_photo(
    _: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let (filename, content_type): (String, String) = state
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT filename, content_type FROM package_photos WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .await?;
    photos::serve(&state, &filename, content_type).await
}

pub async fn delete_photo(
    user: User,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<PackagePhoto>>> {
    let (left, filename) = state
        .db
        .call(move |c| {
            let (package_id, filename): (i64, String) = c.query_row(
                "SELECT package_id, filename FROM package_photos WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            require_editable(c, package_id, &user)?;
            c.execute("DELETE FROM package_photos WHERE id = ?1", [id])?;
            Ok((load_photos(c, package_id)?, filename))
        })
        .await?;
    photos::remove(&state, &filename).await;
    Ok(Json(left))
}
