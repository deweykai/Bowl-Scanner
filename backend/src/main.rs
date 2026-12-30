use std::{env, path::PathBuf, sync::Arc};

use anyhow::Context;
use bowl_scanner::{AppState, router, verify};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().init();

    let var = |name: &str, default: &str| env::var(name).unwrap_or_else(|_| default.into());
    let addr = var("BOWL_ADDR", "127.0.0.1:3000");
    let data_dir = PathBuf::from(var("BOWL_DATA_DIR", "data"));
    let static_dir = PathBuf::from(var("BOWL_STATIC_DIR", "../frontend/dist"));
    let inventory_url = var("BOWL_INVENTORY_URL", "https://crystal-sedona.odoo.com");
    let secure_cookies = var("BOWL_SECURE_COOKIES", "false") == "true";

    let state = AppState::open(
        &data_dir,
        Arc::new(verify::NotConfigured),
        &inventory_url,
        secure_cookies,
    )
    .with_context(|| format!("opening data directory {}", data_dir.display()))?;
    verify::resume_pending(&state).await?;

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("listening on {addr}"))?;
    tracing::info!("listening on http://{addr}");
    axum::serve(listener, router(state, &static_dir))
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.ok();
        })
        .await?;
    Ok(())
}
