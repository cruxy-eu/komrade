//! Keeps a daemon that listens on this machine only from being asked by
//! web pages.
//!
//! Listening on loopback keeps other machines out, but not the browser on
//! this one: a page from anywhere can send requests to `127.0.0.1`, and one
//! that points its own name at `127.0.0.1` can read the answers too. Such
//! requests say so themselves: they are sent to a name that is not this
//! machine's, or from a page that was not served by it.

use axum::extract::Request;
use axum::http::uri::Authority;
use axum::http::{StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::net::IpAddr;

/// Answer only requests that were sent to this machine by name or loopback
/// address, and that come from no page or from a page served by it.
pub(crate) async fn only(request: Request, next: Next) -> Response {
    if !is_local(&request) {
        return (
            StatusCode::FORBIDDEN,
            "this daemon only answers requests made on its own machine",
        )
            .into_response();
    }
    next.run(request).await
}

fn is_local(request: &Request) -> bool {
    let headers = request.headers();
    // Over HTTP/2 the name asked for is in the address, not in a header.
    let asked = match headers.get(header::HOST) {
        Some(host) => host
            .to_str()
            .ok()
            .and_then(|host| host.parse::<Authority>().ok()),
        None => request.uri().authority().cloned(),
    };
    let Some(asked) = asked else {
        return false;
    };
    let from = match headers.get(header::ORIGIN) {
        Some(origin) => {
            let page = origin.to_str().ok().and_then(|o| o.parse::<Uri>().ok());
            match page.as_ref().and_then(Uri::host) {
                Some(host) => is_this_machine(host),
                None => false,
            }
        }
        None => true,
    };
    from && is_this_machine(asked.host())
}

/// Whether `host` is `localhost` or a loopback address.
fn is_this_machine(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn request(host: Option<&str>, origin: Option<&str>) -> Request {
        let mut request = Request::get("/api/health");
        if let Some(host) = host {
            request = request.header(header::HOST, host);
        }
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        request.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn a_request_that_is_not_local_is_refused_before_it_is_served() {
        use tower::ServiceExt;
        let app = axum::Router::new()
            .route("/api/health", axum::routing::get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(only));

        let local = app
            .clone()
            .oneshot(request(Some("127.0.0.1:8080"), None))
            .await
            .unwrap();
        let rebound = app
            .oneshot(request(Some("evil.example:8080"), None))
            .await
            .unwrap();

        assert_eq!(local.status(), StatusCode::OK);
        assert_eq!(rebound.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn a_request_to_this_machine_is_local() {
        for host in [
            "127.0.0.1:8080",
            "localhost:8080",
            "LOCALHOST",
            "[::1]:8080",
        ] {
            assert!(is_local(&request(Some(host), None)), "{host}");
        }
    }

    #[test]
    fn a_request_to_another_name_is_not_local() {
        for host in [
            "evil.example:8080",
            "127.0.0.1.evil.example",
            "192.168.1.5:8080",
            "",
        ] {
            assert!(!is_local(&request(Some(host), None)), "{host}");
        }
        assert!(!is_local(&request(None, None)));
    }

    #[test]
    fn a_page_served_by_this_machine_may_ask() {
        for origin in [
            "http://127.0.0.1:8080",
            "http://localhost:5173",
            "http://[::1]:8080",
        ] {
            assert!(
                is_local(&request(Some("127.0.0.1:8080"), Some(origin))),
                "{origin}"
            );
        }
    }

    #[test]
    fn a_page_from_elsewhere_may_not_ask() {
        for origin in [
            "https://evil.example",
            "null",
            "http://localhost.evil.example",
        ] {
            assert!(
                !is_local(&request(Some("127.0.0.1:8080"), Some(origin))),
                "{origin}"
            );
        }
    }

    #[test]
    fn over_http2_the_address_says_what_was_asked() {
        let local = Request::get("http://localhost:8080/api/health")
            .body(Body::empty())
            .unwrap();
        let other = Request::get("http://evil.example/api/health")
            .body(Body::empty())
            .unwrap();

        assert!(is_local(&local));
        assert!(!is_local(&other));
    }
}
