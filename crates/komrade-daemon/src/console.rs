//! Serving the console bundle next to the API.

use std::path::Path;

use axum::Router;
use tower_http::services::{ServeDir, ServeFile};

/// Where the console bundle is served from.
pub enum Console<'a> {
    /// A bundle directory on disk, e.g. a `dx build` output during development.
    Dir(&'a Path),
    /// The bundle embedded into the binary at build time.
    #[cfg(feature = "embed-console")]
    Embedded,
}

impl Console<'_> {
    /// Mount the console as `router`'s fallback, so unknown non-API paths
    /// (SPA deep links and refreshes) get `index.html`.
    pub fn mount(self, router: Router) -> Router {
        match self {
            Console::Dir(dir) => {
                let index = dir.join("index.html");
                router.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
            }
            #[cfg(feature = "embed-console")]
            Console::Embedded => router.fallback(embedded::serve),
        }
    }
}

#[cfg(feature = "embed-console")]
mod embedded {
    use axum::http::{StatusCode, Uri, header};
    use axum::response::{IntoResponse, Response};

    /// The release console bundle; build it with
    /// `dx build --package komrade-console --web --release` first.
    #[derive(rust_embed::Embed)]
    #[folder = "../../target/dx/komrade-console/release/web/public"]
    struct Bundle;

    pub async fn serve(uri: Uri) -> Response {
        let path = uri.path().trim_start_matches('/');
        match Bundle::get(path).or_else(|| Bundle::get("index.html")) {
            Some(file) => (
                [(header::CONTENT_TYPE, file.metadata.mimetype())],
                file.data,
            )
                .into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
}
