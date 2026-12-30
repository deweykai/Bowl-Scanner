//! Photo files, shared by bowl and package photos.

use axum::{
    http::header,
    response::{IntoResponse, Response},
};

use crate::{
    AppState,
    auth::random_hex,
    error::{AppError, Result},
};

/// A photo written to disk but not yet recorded in the database.
#[derive(Clone)]
pub struct Stored {
    pub filename: String,
    pub content_type: &'static str,
}

/// Whether the bytes are a photo we accept: its file extension and type.
/// Goes by the contents, ignoring what the client claims.
pub fn image_type(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(("png", "image/png"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok(("webp", "image/webp"))
    } else {
        Err(AppError::bad("Photos must be JPEG, PNG or WebP images."))
    }
}

pub async fn store(state: &AppState, bytes: &[u8]) -> Result<Stored> {
    let (extension, content_type) = image_type(bytes)?;
    let filename = format!("{}.{extension}", random_hex());
    tokio::fs::write(state.photo_dir.join(&filename), bytes).await?;
    Ok(Stored {
        filename,
        content_type,
    })
}

pub async fn serve(state: &AppState, filename: &str, content_type: String) -> Result<Response> {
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
    )
        .into_response())
}

/// Removes a photo the database no longer refers to. Failure only wastes disk
/// space, so it is logged rather than reported.
pub async fn remove(state: &AppState, filename: &str) {
    if let Err(e) = tokio::fs::remove_file(state.photo_dir.join(filename)).await {
        tracing::warn!("could not remove photo {filename}: {e}");
    }
}
