//! Exports packages as an Excel workbook, one row per bowl, photos included.

use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::{Path, PathBuf},
};

use axum::{Json, extract::State, http::header, response::IntoResponse};
use image::{DynamicImage, ImageDecoder, ImageReader, codecs::jpeg::JpegEncoder};
use rayon::prelude::*;
use rust_xlsxwriter::{Format, FormatAlign, Image, ObjectMovement, Workbook, Worksheet, XlsxError};
use serde::Deserialize;

use crate::{
    AppState,
    auth::User,
    bowls::{self, Bowl, PhotoKind},
    error::{AppError, Result},
    packages::{self, Package},
};

const CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// Longest side of an exported photo: enough to read a label when enlarged,
/// without making the file huge.
const PHOTO_SIZE: u32 = 800;
const JPEG_QUALITY: u8 = 75;

const PHOTO_COLUMN_PIXELS: u32 = 180;
const PHOTO_ROW_PIXELS: u32 = 135;

const LABEL_COLUMN: u16 = 0;
/// The text columns, which follow the label photo. Additional photos come last.
const TEXT_COLUMNS: [(&str, u32); 10] = [
    ("Serial number", 100),
    ("Bowl", 280),
    ("Package number", 115),
    ("Reference number", 125),
    ("Note", 70),
    ("Alchemy", 220),
    ("Size", 55),
    ("Source", 140),
    ("Destination", 140),
    ("Additional photos", PHOTO_COLUMN_PIXELS),
];
const EXTRAS_COLUMN: u16 = TEXT_COLUMNS.len() as u16;

#[derive(Deserialize)]
pub struct ExportRequest {
    package_ids: HashSet<i64>,
}

/// A package with one of its bowls, or with none if it is empty.
struct Entry {
    package: Package,
    bowl: Option<Bowl>,
}

pub async fn export(
    _: User,
    State(state): State<AppState>,
    Json(request): Json<ExportRequest>,
) -> Result<impl IntoResponse> {
    let (entries, files) = state
        .db
        .call(move |c| {
            let mut entries = Vec::new();
            for package in packages::all(c)? {
                if !request.package_ids.contains(&package.id) {
                    continue;
                }
                let bowls = bowls::for_package(c, package.id)?;
                if bowls.is_empty() {
                    entries.push(Entry {
                        package,
                        bowl: None,
                    });
                } else {
                    entries.extend(bowls.into_iter().map(|bowl| Entry {
                        package: package.clone(),
                        bowl: Some(bowl),
                    }));
                }
            }
            let mut files = Vec::new();
            let mut stmt = c.prepare("SELECT filename FROM photos WHERE id = ?1")?;
            for photo in entries.iter().flat_map(|e| &e.bowl).flat_map(|b| &b.photos) {
                let name: String = stmt.query_row([photo.id], |r| r.get(0))?;
                files.push((photo.id, name));
            }
            drop(stmt);
            Ok((entries, files))
        })
        .await?;

    let photo_dir: PathBuf = state.photo_dir.to_path_buf();
    let bytes = tokio::task::spawn_blocking(move || {
        let photos: HashMap<i64, Vec<u8>> = files
            .into_par_iter()
            .filter_map(|(id, name)| match shrink(&photo_dir.join(&name)) {
                Ok(jpeg) => Some((id, jpeg)),
                Err(e) => {
                    tracing::warn!("leaving photo {name} out of an export: {e:#}");
                    None
                }
            })
            .collect();
        write(&entries, &photos)
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))?
    .map_err(|e| AppError::Internal(e.into()))?;
    Ok(([(header::CONTENT_TYPE, CONTENT_TYPE)], bytes))
}

/// A small, upright JPEG copy of a photo.
fn shrink(path: &Path) -> anyhow::Result<Vec<u8>> {
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    // Phones store photos sideways with a note of which way is up.
    let orientation = decoder.orientation()?;
    let mut photo = DynamicImage::from_decoder(decoder)?;
    if photo.width().max(photo.height()) > PHOTO_SIZE {
        photo = photo.thumbnail(PHOTO_SIZE, PHOTO_SIZE);
    }
    photo.apply_orientation(orientation);

    let mut jpeg = Cursor::new(Vec::new());
    photo
        .to_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY))?;
    Ok(jpeg.into_inner())
}

fn write(entries: &[Entry], photos: &HashMap<i64, Vec<u8>>) -> Result<Vec<u8>, XlsxError> {
    let heading = Format::new().set_bold();
    let cell = Format::new()
        .set_align(FormatAlign::VerticalCenter)
        .set_text_wrap();

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Bowls")?;
    sheet.set_freeze_panes(1, 0)?;
    sheet.write_with_format(0, LABEL_COLUMN, "Label photo", &heading)?;
    sheet.set_column_width_pixels(LABEL_COLUMN, PHOTO_COLUMN_PIXELS)?;
    for (col, (name, width)) in (1..).zip(TEXT_COLUMNS) {
        sheet.write_with_format(0, col, name, &heading)?;
        sheet.set_column_width_pixels(col, width)?;
    }

    for (row, Entry { package, bowl }) in (1..).zip(entries) {
        let details = bowl.as_ref().map(|b| b.details.clone()).unwrap_or_default();
        let name = bowl.as_ref().map(|b| b.details.name()).unwrap_or_default();
        let text = [
            &details.serial,
            &name,
            &package.reference,
            &package.reference_number,
            &details.note,
            &details.alchemy,
            &details.size,
            &package.source,
            &package.destination,
        ];
        for (col, value) in (1..).zip(text) {
            // Always as text, so serials keep leading zeros and nothing typed
            // by a user can act as a formula.
            sheet.write_string_with_format(row, col, value, &cell)?;
        }

        let Some(bowl) = bowl else { continue };
        if !bowl.photos.is_empty() {
            sheet.set_row_height_pixels(row, PHOTO_ROW_PIXELS)?;
        }
        let mut next_extra = EXTRAS_COLUMN;
        for photo in &bowl.photos {
            let (col, alt) = match photo.kind {
                PhotoKind::Label => (LABEL_COLUMN, format!("Label of {name}")),
                PhotoKind::Extra => {
                    let col = next_extra;
                    next_extra += 1;
                    sheet.set_column_width_pixels(col, PHOTO_COLUMN_PIXELS)?;
                    (col, format!("Photo of {name}"))
                }
            };
            place_photo(sheet, row, col, photos.get(&photo.id), &alt, &cell)?;
        }
    }
    workbook.save_to_buffer()
}

fn place_photo(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    jpeg: Option<&Vec<u8>>,
    alt: &str,
    cell: &Format,
) -> Result<(), XlsxError> {
    let Some(jpeg) = jpeg else {
        sheet.write_string_with_format(row, col, "Photo could not be read", cell)?;
        return Ok(());
    };
    let alt: String = alt.chars().take(100).collect();
    let image = Image::new_from_buffer(jpeg)?
        .set_alt_text(alt)
        // Keeps photos with their rows when rows are sorted or resized.
        .set_object_movement(ObjectMovement::MoveAndSizeWithCells);
    sheet.insert_image_fit_to_cell_centered(row, col, &image)?;
    Ok(())
}
