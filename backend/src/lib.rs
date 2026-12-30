mod auth;
mod bowls;
mod db;
mod error;
mod export;
mod inventory;
mod packages;
mod photos;
mod settings;
mod users;
pub mod verify;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderValue, header},
    routing::{get, patch, post, put},
};
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeader,
    trace::TraceLayer,
};

use crate::{db::Db, error::AppError, inventory::Inventory, verify::Verifier};

const MAX_PHOTO_BYTES: usize = 25 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    db: Db,
    photo_dir: Arc<PathBuf>,
    verifier: Arc<dyn Verifier>,
    inventory: Arc<Inventory>,
    secure_cookies: bool,
}

impl AppState {
    /// Opens (creating if needed) the database and photo store under `data_dir`.
    pub fn open(
        data_dir: &Path,
        verifier: Arc<dyn Verifier>,
        inventory_url: &str,
        secure_cookies: bool,
    ) -> anyhow::Result<Self> {
        let photo_dir = data_dir.join("photos");
        std::fs::create_dir_all(&photo_dir)?;
        Ok(Self {
            db: Db::open(&data_dir.join("bowls.db"))?,
            photo_dir: Arc::new(photo_dir),
            verifier,
            inventory: Arc::new(Inventory::new(inventory_url)?),
            secure_cookies,
        })
    }
}

/// The whole application: the JSON API under `/api`, and the built frontend
/// from `static_dir` for everything else.
pub fn router(state: AppState, static_dir: &Path) -> Router {
    let api = Router::new()
        .route("/session", get(auth::session))
        .route("/setup", post(auth::setup))
        .route("/login", post(auth::login))
        .route("/logout", post(auth::logout))
        .route("/me", patch(auth::update_me))
        .route("/me/password", post(auth::change_password))
        .route(
            "/inventory-key",
            put(settings::set_inventory_key).delete(settings::remove_inventory_key),
        )
        .route("/users", get(users::list).post(users::create))
        .route("/users/{id}", patch(users::update).delete(users::delete))
        .route("/users/{id}/restore", post(users::restore))
        .route("/packages", get(packages::list).post(packages::create))
        .route(
            "/packages/{id}",
            get(packages::show)
                .patch(packages::update)
                .delete(packages::delete),
        )
        .route("/packages/{id}/close", post(packages::close))
        .route("/packages/{id}/reopen", post(packages::reopen))
        .route(
            "/packages/{id}/photos",
            post(packages::upload_photo).layer(DefaultBodyLimit::max(MAX_PHOTO_BYTES)),
        )
        .route(
            "/package-photos/{id}",
            get(packages::show_photo).delete(packages::delete_photo),
        )
        .route("/packages/{id}/bowls", post(bowls::create))
        .route("/export", post(export::export))
        .route("/bowls", get(bowls::list))
        .route("/bowls/{id}", patch(bowls::update).delete(bowls::delete))
        .route("/bowls/{id}/product", get(bowls::show_product))
        .route("/bowls/{id}/lookup", post(bowls::lookup))
        .route("/bowls/{id}/verify", post(bowls::verify))
        .route(
            "/bowls/{id}/photos",
            post(bowls::upload_photo).layer(DefaultBodyLimit::max(MAX_PHOTO_BYTES)),
        )
        .route(
            "/photos/{id}",
            get(bowls::show_photo).delete(bowls::delete_photo),
        )
        .fallback(async || AppError::NotFound)
        .with_state(state);

    // Unknown paths get index.html so client-side routes survive a reload.
    let files = ServeDir::new(static_dir).fallback(ServeFile::new(static_dir.join("index.html")));
    // Browsers may keep these files but must check for a newer build each time.
    let spa = SetResponseHeader::overriding(
        files,
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );

    Router::new()
        .nest("/api", api)
        .fallback_service(spa)
        .layer(TraceLayer::new_for_http())
}
