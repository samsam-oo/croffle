//! HTTP routes and request hardening.
//!
//! The only route is `/healthz`. Every response is JSON, carries restrictive
//! security headers, and has no CORS headers, so browsers keep the default
//! same-origin policy.

use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use sqlx::PgPool;

use crate::db;

/// Longest accepted request target (path plus query), in bytes.
pub const MAX_URI_LEN: usize = 2048;
/// Upper bound for handling one request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound for the database round trip of a readiness check.
pub const HEALTH_DB_TIMEOUT: Duration = Duration::from_secs(2);

const SECURITY_HEADERS: [(HeaderName, &str); 4] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; frame-ancestors 'none'",
    ),
    (header::REFERRER_POLICY, "no-referrer"),
];

/// Shared state of the HTTP layer.
#[derive(Clone)]
pub struct AppState {
    pool: PgPool,
}

impl AppState {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Builds the engine's HTTP application.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz).fallback(method_not_allowed))
        .fallback(not_found)
        .layer(middleware::from_fn(harden))
        .layer(middleware::from_fn(access_log))
        .with_state(state)
}

/// Readiness: 200 only when the database answers within
/// [`HEALTH_DB_TIMEOUT`]. The endpoint takes no input.
async fn healthz(State(state): State<AppState>, uri: Uri) -> Response {
    if uri.query().is_some() {
        return json(StatusCode::BAD_REQUEST, r#"{"error":"bad_request"}"#);
    }
    match db::ping(&state.pool, HEALTH_DB_TIMEOUT).await {
        Ok(()) => json(StatusCode::OK, r#"{"status":"ok"}"#),
        Err(failure) => {
            tracing::warn!(
                db.kind = failure.kind(),
                db.sqlstate = failure.sqlstate(),
                "database readiness check failed"
            );
            json(
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"status":"unavailable"}"#,
            )
        }
    }
}

async fn method_not_allowed() -> Response {
    json(
        StatusCode::METHOD_NOT_ALLOWED,
        r#"{"error":"method_not_allowed"}"#,
    )
}

async fn not_found() -> Response {
    json(StatusCode::NOT_FOUND, r#"{"error":"not_found"}"#)
}

/// Responds with a fixed JSON document.
fn json(status: StatusCode, body: &'static str) -> Response {
    (
        status,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        body,
    )
        .into_response()
}

/// Rejects oversized targets and any request body, bounds handling time,
/// and adds the security headers to every response.
async fn harden(request: Request, next: Next) -> Response {
    let mut response = if request
        .uri()
        .path_and_query()
        .is_some_and(|target| target.as_str().len() > MAX_URI_LEN)
    {
        json(StatusCode::URI_TOO_LONG, r#"{"error":"uri_too_long"}"#)
    } else if declares_body(&request) {
        // No route accepts a body yet, so any declared body is too large.
        json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        )
    } else {
        match tokio::time::timeout(REQUEST_TIMEOUT, next.run(request)).await {
            Ok(response) => response,
            Err(_) => json(StatusCode::SERVICE_UNAVAILABLE, r#"{"error":"timeout"}"#),
        }
    };
    add_security_headers(&mut response);
    response
}

fn add_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    for (name, value) in SECURITY_HEADERS {
        headers.insert(name, HeaderValue::from_static(value));
    }
}

/// Response for a request the ingress policy denies: the same for every
/// reason, with the security headers of every other response.
pub(crate) fn forbidden() -> Response {
    let mut response = json(StatusCode::FORBIDDEN, r#"{"error":"forbidden"}"#);
    add_security_headers(&mut response);
    response
}

fn declares_body(request: &Request) -> bool {
    let headers = request.headers();
    headers.contains_key(header::TRANSFER_ENCODING)
        || headers
            .get_all(header::CONTENT_LENGTH)
            .iter()
            .any(|value| value.as_bytes() != b"0")
}

/// Logs one line per request with the method, the matched route template
/// (never the raw path or query), the status, and the latency.
async fn access_log(request: Request, next: Next) -> Response {
    let method = method_label(request.method());
    let route = request.extensions().get::<MatchedPath>().cloned();
    let started = Instant::now();
    let response = next.run(request).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(
        http.method = method,
        http.route = route.as_ref().map_or("<unmatched>", MatchedPath::as_str),
        http.status = response.status().as_u16(),
        latency_ms,
        "request"
    );
    response
}

/// Standard methods are logged by name; extension methods are client
/// controlled and logged only as `OTHER`.
pub(crate) fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::PATCH => "PATCH",
        Method::OPTIONS => "OPTIONS",
        Method::TRACE => "TRACE",
        Method::CONNECT => "CONNECT",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_methods_are_not_logged_verbatim() {
        let custom = Method::from_bytes(b"EXFILTRATE").expect("valid extension method token");
        assert_eq!(method_label(&custom), "OTHER");
        assert_eq!(method_label(&Method::PATCH), "PATCH");
    }

    #[test]
    fn body_detection() {
        let req = |headers: &[(HeaderName, &str)]| {
            let mut builder = Request::builder().uri("/healthz");
            for (name, value) in headers {
                builder = builder.header(name, *value);
            }
            builder
                .body(axum::body::Body::empty())
                .expect("test request is well formed")
        };
        assert!(!declares_body(&req(&[])));
        assert!(!declares_body(&req(&[(header::CONTENT_LENGTH, "0")])));
        assert!(declares_body(&req(&[(header::CONTENT_LENGTH, "1")])));
        assert!(declares_body(&req(&[(header::CONTENT_LENGTH, "00")])));
        assert!(declares_body(&req(&[(
            header::TRANSFER_ENCODING,
            "chunked"
        )])));
    }
}
