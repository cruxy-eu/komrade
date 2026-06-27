use dioxus::prelude::*;
use komrade_api_client::ApiClient;

/// Install the shared [`ApiClient`] into the context tree. Call once, high up.
pub fn use_api_client_provider() {
    use_context_provider(|| ApiClient::new(api_base()));
}

/// Access the shared [`ApiClient`].
pub fn use_api_client() -> ApiClient {
    use_context::<ApiClient>()
}

/// Absolute same-origin API base, e.g. `http://127.0.0.1:8080/api`.
///
/// reqwest needs an absolute URL even in the browser; resolve it from the
/// current origin so it works whether served by the daemon or proxied by
/// `dx serve`.
fn api_base() -> String {
    let origin = web_sys::window()
        .map(|w| w.location().origin().unwrap_or_default())
        .unwrap_or_default();
    format!("{origin}/api")
}
