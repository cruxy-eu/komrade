mod core;
mod dev;

use std::path::Path;

use axum::Router;
use tower_http::services::{ServeDir, ServeFile};

pub use core::CoreServer;
pub use dev::DevServer;

/// Layer the static console bundle at `assets` onto the API router.
///
/// Unknown non-API paths fall back to the directory's `index.html`, so the
/// client-side router handles deep links and refreshes (SPA fallback).
pub fn with_console_assets(api: Router, assets: &Path) -> Router {
    let index = assets.join("index.html");
    api.fallback_service(ServeDir::new(assets).fallback(ServeFile::new(index)))
}
