mod convert;
mod core;
mod dev;
mod error;
mod events;

use std::path::Path;

use axum::Router;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

pub use core::{CoreIssues, CoreServer};
pub use dev::{DevServer, seed_issues};
pub use events::EventBus;

/// Composition-root extensions for assembling the served app from the API
/// [`Router`].
pub trait RouterExt {
    /// Serve the static console bundle at `assets`, falling back to its
    /// `index.html` for unknown non-API paths (SPA deep links / refreshes).
    fn with_console_assets(self, assets: &Path) -> Self;

    /// Layer request/response tracing onto the app.
    fn with_tracing(self) -> Self;
}

impl RouterExt for Router {
    fn with_console_assets(self, assets: &Path) -> Self {
        let index = assets.join("index.html");
        self.fallback_service(ServeDir::new(assets).fallback(ServeFile::new(index)))
    }

    fn with_tracing(self) -> Self {
        self.layer(TraceLayer::new_for_http())
    }
}
