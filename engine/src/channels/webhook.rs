//! Webhooks: signed deliveries into an `incoming` connection and JSON posts
//! to the fixed URL of an `outgoing` one.
//!
//! `POST /hooks/{id}` takes a JSON object of at most [`MAX_BYTES`], signed
//! as GitHub signs: exactly one `X-Hub-Signature-256: sha256=<hex>` with the
//! HMAC-SHA256 of the raw body under the connection's secret, and exactly
//! one of `X-GitHub-Delivery` and `X-Delivery-Id`. An unknown hook, another
//! provider, and a wrong signature all answer `401`; nothing about the body
//! is looked at before its signature holds. A valid delivery is queued by
//! [`runtime::accept`] and answers `202`, also when it is a duplicate.
//!
//! The signature covers the body only, not the delivery ID, so a captured
//! request can be sent again under another ID. The queued text is therefore
//! the body's canonical JSON, and the runtime drops a hook's delivery when
//! it has seen its ID or its text before: a sender's payloads must differ,
//! for example by a time or run ID, to count as different events.
//!
//! The route is under the engine's address policy ([`crate::ingress`]):
//! private networks only, unless the operator opens public hooks. The HTTP
//! layer refuses a query and any `Origin` before a delivery gets here.

use aws_lc_rs::hmac;
use axum::extract::{Path, Request, State};
use axum::http::header::{CONTENT_TYPE, USER_AGENT};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::Value;
use url::Url;

use super::commands::Operation;
use super::policy::Incoming;
use super::registry::{self, Connection, Secrets};
use super::runtime;
use crate::Fault;
use crate::http::{self, AppState};
use crate::mcp::transport;

/// Largest body of a delivery and of an outgoing payload.
pub(crate) const MAX_BYTES: usize = 64 * 1024;
/// Length of a signing secret. A captured delivery lets anyone guess at the
/// secret offline, so it must be too long to guess.
const SECRET_BYTES: std::ops::RangeInclusive<usize> = 32..=256;
/// Longest delivery ID.
const MAX_DELIVERY_BYTES: usize = 128;
const JSON: &str = "application/json";
const SIGNATURE: &str = "x-hub-signature-256";
const DELIVERIES: [&str; 2] = ["x-github-delivery", "x-delivery-id"];

/// Checks the secret of a webhook connection, already known to be visible
/// ASCII, without contacting anything: the signing secret of an `incoming`
/// one is as long as [`SECRET_BYTES`], the URL of an `outgoing` one a
/// [`transport::webhook_endpoint`]. A webhook has no platform identity, so
/// the answer is empty.
pub(crate) async fn validate(provider: &str, s: &Secrets) -> Result<String, Fault> {
    match provider {
        "incoming" if SECRET_BYTES.contains(&s.token.len()) => {}
        "outgoing" => drop(transport::webhook_endpoint(&s.token)?),
        _ => return Err(Fault::Invalid),
    }
    Ok(String::new())
}

/// Posts the payload of `op` once to the URL of an `outgoing` connection;
/// [`super::commands::deliver`] checked both. Only the status of the answer
/// is read. A failure may come after the receiver acted, so it must not be
/// retried.
pub(crate) async fn execute(_: &Connection, s: &Secrets, op: &Operation) -> Result<String, Fault> {
    let body = op.payload.as_ref().ok_or(Fault::Invalid)?.to_string();
    if body.len() > MAX_BYTES {
        return Err(Fault::Invalid);
    }
    let url = transport::webhook_endpoint(&s.token)?;
    let client = transport::webhook_client(&url).await?;
    post(&client, url, body).await?;
    Ok("delivered".to_owned())
}

async fn post(client: &reqwest::Client, url: Url, body: String) -> Result<(), Fault> {
    let response = client
        .post(url)
        .header(CONTENT_TYPE, JSON)
        .header(USER_AGENT, "croffle")
        .body(body)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Fault::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => Err(Fault::Limited),
        _ => Err(Fault::Unavailable),
    }
}

/// `POST /hooks/{id}`.
pub(crate) async fn receive(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    if !is_json(&parts.headers) {
        return http::json(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            r#"{"error":"unsupported_media_type"}"#,
        );
    }
    let Ok(body) = axum::body::to_bytes(body, MAX_BYTES).await else {
        return http::json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        );
    };
    match deliver(&state, &id, &parts.headers, &body).await {
        Ok(()) => http::json(StatusCode::ACCEPTED, r#"{"status":"accepted"}"#),
        Err(fault) => http::fault(fault),
    }
}

async fn deliver(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), Fault> {
    let signature = signature(headers).ok_or(Fault::Unauthorized)?;
    let member = crate::accounts::routing::member(state, id).await?;
    let state = member.as_ref().unwrap_or(state);
    let hook = match registry::get(&state.pool, id).await {
        Ok(hook) if hook.config.provider == "incoming" => hook,
        Err(Fault::Unavailable) => return Err(Fault::Unavailable),
        _ => return Err(Fault::Unauthorized),
    };
    verify(
        &registry::secrets(&state.pool, &hook)?.token,
        body,
        &signature,
    )?;
    state.auth.active().await?;
    let message = Incoming {
        id: delivery(headers).ok_or(Fault::Invalid)?.to_owned(),
        room: "hook".to_owned(),
        sender: "webhook".to_owned(),
        text: canonical(body)?,
        ..Incoming::default()
    };
    runtime::accept(state, &hook, message).await
}

fn is_json(headers: &HeaderMap) -> bool {
    single(headers, CONTENT_TYPE.as_str())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case(JSON))
}

/// The value of the header `name` when it is there exactly once.
fn single<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

fn signature(headers: &HeaderMap) -> Option<[u8; 32]> {
    let mut tag = [0; 32];
    let digits = single(headers, SIGNATURE)?.strip_prefix("sha256=")?;
    hex::decode_to_slice(digits, &mut tag).ok()?;
    Some(tag)
}

/// Compares in constant time.
fn verify(secret: &str, body: &[u8], signature: &[u8; 32]) -> Result<(), Fault> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, body, signature).map_err(|_| Fault::Unauthorized)
}

/// The delivery ID, in exactly one of the headers [`DELIVERIES`].
fn delivery(headers: &HeaderMap) -> Option<&str> {
    let mut named = DELIVERIES
        .into_iter()
        .filter(|name| headers.contains_key(*name));
    let (Some(name), None) = (named.next(), named.next()) else {
        return None;
    };
    single(headers, name).filter(|id| {
        (1..=MAX_DELIVERY_BYTES).contains(&id.len())
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
    })
}

/// The JSON object `body` in one spelling: compact, keys sorted, escapes
/// resolved, so equal events compare equal and the secret guard sees what
/// the bot would read.
fn canonical(body: &[u8]) -> Result<String, Fault> {
    match serde_json::from_slice(body) {
        Ok(value @ Value::Object(_)) => Ok(value.to_string()),
        _ => Err(Fault::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use crate::db::PgPool;
    use axum::Router;
    use axum::http::HeaderValue;
    use axum::http::header::LOCATION;
    use axum::response::IntoResponse;
    use axum::routing::any;
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::channels::registry::Config;
    use crate::channels::testing::Database;
    use crate::ingress::IngressPolicy;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, HeaderValue::from_str(value).expect("header value"));
        }
        headers
    }

    /// The example of GitHub's documentation for validating deliveries.
    #[test]
    fn signatures_match_githubs_and_cover_every_byte() {
        const SECRET: &str = "It's a Secret to Everybody";
        const TAG: &str = "757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        let signed = format!("sha256={TAG}");
        let tag = signature(&headers(&[(SIGNATURE, signed.as_str())])).expect("signature");
        assert_eq!(verify(SECRET, b"Hello, World!", &tag), Ok(()));
        for (secret, body) in [
            (SECRET, &b"Hello, World! "[..]),
            (SECRET, &b""[..]),
            ("another secret", &b"Hello, World!"[..]),
        ] {
            assert_eq!(verify(secret, body, &tag), Err(Fault::Unauthorized));
        }

        for bad in [
            TAG.to_owned(),
            format!("sha1={TAG}"),
            signed[..signed.len() - 2].to_owned(),
            format!("{signed}00"),
            "sha256=".to_owned(),
        ] {
            let headers = headers(&[(SIGNATURE, bad.as_str())]);
            assert_eq!(signature(&headers), None, "{bad}");
        }
        assert_eq!(signature(&HeaderMap::new()), None);
        let twice = headers(&[(SIGNATURE, signed.as_str()), (SIGNATURE, signed.as_str())]);
        assert_eq!(signature(&twice), None);
    }

    #[test]
    fn a_delivery_has_exactly_one_plain_id() {
        let [github, plain] = DELIVERIES;
        for name in DELIVERIES {
            assert_eq!(
                delivery(&headers(&[(name, "72d3162e-cc78")])),
                Some("72d3162e-cc78")
            );
        }
        let long = "a".repeat(MAX_DELIVERY_BYTES + 1);
        for bad in [
            &[][..],
            &[(github, "a"), (plain, "a")],
            &[(plain, "a"), (plain, "b")],
            &[(plain, "")],
            &[(plain, "a b")],
            &[(plain, long.as_str())],
        ] {
            assert_eq!(delivery(&headers(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn respelled_payloads_are_the_same_event() {
        let text = canonical(br#"{"b":"\u0061","a":[1, 2]}"#).expect("object");
        assert_eq!(text, r#"{"a":[1,2],"b":"a"}"#);
        assert_eq!(canonical(b" { \"a\" : [1,2], \"b\":\"a\" }\n"), Ok(text));
        let deep = format!("{{\"a\":{}{}}}", "[".repeat(200), "]".repeat(200));
        for bad in [
            &b"[]"[..],
            b"1",
            b"",
            b"{} {}",
            b"{\"a\":\xff}",
            deep.as_bytes(),
        ] {
            assert_eq!(canonical(bad), Err(Fault::Invalid));
        }
    }

    #[tokio::test]
    async fn a_secret_must_fit_its_direction() {
        let url = "https://hooks.example.com/run?sig=0123456789abcdef";
        for (provider, token, expected) in [
            ("incoming", "k".repeat(32), Ok(String::new())),
            ("incoming", "k".repeat(31), Err(Fault::Invalid)),
            ("incoming", "k".repeat(257), Err(Fault::Invalid)),
            ("outgoing", url.to_owned(), Ok(String::new())),
            ("outgoing", "k".repeat(32), Err(Fault::Invalid)),
            (
                "outgoing",
                "https://10.0.0.1/run".to_owned(),
                Err(Fault::Invalid),
            ),
        ] {
            let secrets = secrets(&token);
            assert_eq!(validate(provider, &secrets).await, expected, "{token}");
        }
    }

    fn secrets(token: &str) -> Secrets {
        Secrets {
            token: token.to_owned(),
            app_token: String::new(),
        }
    }

    /// Serves `app` on loopback; answers its base URL.
    async fn serve(app: Router) -> (String, JoinHandle<std::io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let server = tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        (base, server)
    }

    /// The hook of one connection on a real router and database.
    struct Hook {
        client: reqwest::Client,
        base: String,
        id: String,
        pool: PgPool,
    }

    impl Hook {
        /// The status of delivering `body` as `delivery` to `id`, signed
        /// with `secret`.
        async fn deliver(&self, id: &str, secret: &str, delivery: &str, body: &str) -> u16 {
            let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
            let tag = hex::encode(hmac::sign(&key, body.as_bytes()));
            self.client
                .post(format!("{}/hooks/{id}", self.base))
                .header(CONTENT_TYPE, JSON)
                .header(SIGNATURE, format!("sha256={tag}"))
                .header(DELIVERIES[1], delivery)
                .body(body.to_owned())
                .send()
                .await
                .expect("answer")
                .status()
                .as_u16()
        }

        /// The IDs of the stored deliveries, oldest first.
        async fn stored(&self) -> Vec<String> {
            sqlx::query_scalar(
                "SELECT message_id FROM croffle.channel_inbox \
                 WHERE connection_id = $1 AND room = 'hook' ORDER BY position",
            )
            .bind(&self.id)
            .fetch_all(&self.pool)
            .await
            .expect("stored deliveries")
        }
    }

    #[tokio::test]
    async fn an_event_is_stored_once_and_only_when_signed() {
        const SECRET: &str = "not-a-real-signing-secret-0123456789";
        let database = Database::create().await;
        let pool = database.pool.clone();
        let device = database.pair().await;
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(&pool)
        .await
        .expect("add a bot");
        let config = Config {
            name: "Builds".to_owned(),
            provider: "incoming".to_owned(),
            owner,
            enabled: true,
            ..Config::default()
        };
        let connection = registry::insert(&pool, device, config.clone(), secrets(SECRET), "")
            .await
            .expect("add a hook");
        let (base, server) = serve(http::router(AppState::new(pool.clone()))).await;
        let hook = Hook {
            client: crate::outbound::client().expect("client"),
            base,
            id: connection.id.clone(),
            pool: pool.clone(),
        };
        let id = hook.id.as_str();

        let (first, second) = (r#"{"run": 1, "ok": true}"#, r#"{"run":2}"#);
        assert_eq!(hook.deliver(id, SECRET, "d-1", first).await, 202);
        // Sent again, replayed under a fresh ID, and a used ID with a new
        // body are answered alike and not stored.
        for (delivery, body) in [("d-1", first), ("d-2", first), ("d-1", second)] {
            assert_eq!(hook.deliver(id, SECRET, delivery, body).await, 202);
        }
        assert_eq!(hook.stored().await, ["d-1"]);

        // An unknown hook answers like a wrong signature.
        let unknown = "0".repeat(32);
        let forged = SECRET.replace("real", "true");
        for (id, secret) in [(id, forged.as_str()), (unknown.as_str(), SECRET)] {
            assert_eq!(hook.deliver(id, secret, "d-3", second).await, 401);
        }
        assert_eq!(hook.deliver(id, SECRET, "d-3", "[1]").await, 400);
        assert_eq!(hook.deliver(id, SECRET, "d 3", second).await, 400);
        // None of that used up the delivery ID or the body.
        assert_eq!(hook.deliver(id, SECRET, "d-3", second).await, 202);
        assert_eq!(hook.stored().await, ["d-1", "d-3"]);

        let paused = Config {
            enabled: false,
            ..config
        };
        registry::save(&pool, device, Some(id), Some(1), paused, None)
            .await
            .expect("disable the hook");
        assert_eq!(hook.deliver(id, SECRET, "d-4", r#"{"run":3}"#).await, 403);
        assert_eq!(hook.stored().await, ["d-1", "d-3"]);

        server.abort();
        database.drop().await;
    }

    #[tokio::test]
    async fn a_post_is_sent_once_and_never_redirected_or_retried() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let app = Router::new().fallback(any(move |request: Request| {
            let log = Arc::clone(&log);
            async move {
                let (parts, body) = request.into_parts();
                let body = axum::body::to_bytes(body, MAX_BYTES).await.expect("body");
                let path = parts.uri.path().to_owned();
                let status = path[1..].parse::<u16>().expect("status path");
                log.lock().expect("log").push((
                    path,
                    single(&parts.headers, "content-type").map(str::to_owned),
                    String::from_utf8(body.to_vec()).expect("text"),
                ));
                let status = StatusCode::from_u16(status).expect("status");
                (status, [(LOCATION, "/200")], "a secret answer").into_response()
            }
        }));
        let (base, server) = serve(app).await;
        // The loopback receiver needs the client without the public pin.
        let client = crate::outbound::client().expect("client");
        for (status, expected) in [
            (200, Ok(())),
            (202, Ok(())),
            (302, Err(Fault::Unavailable)),
            (307, Err(Fault::Unavailable)),
            (403, Err(Fault::Unauthorized)),
            (429, Err(Fault::Limited)),
            (500, Err(Fault::Unavailable)),
        ] {
            let url = Url::parse(&format!("{base}/{status}")).expect("URL");
            let sent = post(&client, url, r#"{"a":1}"#.to_owned()).await;
            assert_eq!(sent, expected, "{status}");
            let requests = std::mem::take(&mut *seen.lock().expect("log"));
            assert_eq!(
                requests,
                [(
                    format!("/{status}"),
                    Some(JSON.to_owned()),
                    r#"{"a":1}"#.to_owned()
                )]
            );
        }
        server.abort();
    }
}
