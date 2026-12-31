//! Webhooks: signed deliveries into an `incoming` connection and JSON posts
//! to the fixed URL of an `outgoing` one.
//!
//! `POST /hooks/{id}` takes a JSON object of at most [`MAX_BYTES`], signed
//! as GitHub signs: exactly one `X-Hub-Signature-256: sha256=<hex>` with the
//! HMAC-SHA256 of the raw body under the connection's secret, and exactly
//! one of `X-GitHub-Delivery` and `X-Delivery-Id`. An unknown hook, another
//! provider, and a wrong signature all answer `401`; nothing about the body
//! is looked at before its signature holds. A valid delivery is queued by
//! the connection's worker and answers `202`, also when it is a duplicate.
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
use axum::http::header::{CONTENT_TYPE, USER_AGENT};
use axum::http::{HeaderMap, StatusCode};
use serde_json::Value;
use url::Url;

use super::commands::Operation;
use super::registry::{Connection, Secrets};
use crate::Fault;
use crate::mcp::transport;

/// Largest body of a delivery and of an outgoing payload.
pub const MAX_BYTES: usize = 64 * 1024;
/// Length of a signing secret. A captured delivery lets anyone guess at the
/// secret offline, so it must be too long to guess.
const SECRET_BYTES: std::ops::RangeInclusive<usize> = 32..=256;
/// Longest delivery ID.
const MAX_DELIVERY_BYTES: usize = 128;
pub const JSON: &str = "application/json";
pub const SIGNATURE: &str = "x-hub-signature-256";
pub const DELIVERIES: [&str; 2] = ["x-github-delivery", "x-delivery-id"];

/// Checks the secret of a webhook connection, already known to be visible
/// ASCII, without contacting anything: the signing secret of an `incoming`
/// one is as long as [`SECRET_BYTES`], the URL of an `outgoing` one a
/// [`transport::webhook_endpoint`]. A webhook has no platform identity, so
/// the answer is empty.
pub async fn validate(provider: &str, s: &Secrets) -> Result<String, Fault> {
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
pub async fn execute(_: &Connection, s: &Secrets, op: &Operation) -> Result<String, Fault> {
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

pub fn is_json(headers: &HeaderMap) -> bool {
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

pub fn signature(headers: &HeaderMap) -> Option<[u8; 32]> {
    let mut tag = [0; 32];
    let digits = single(headers, SIGNATURE)?.strip_prefix("sha256=")?;
    hex::decode_to_slice(digits, &mut tag).ok()?;
    Some(tag)
}

/// Compares in constant time.
pub fn verify(secret: &str, body: &[u8], signature: &[u8; 32]) -> Result<(), Fault> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, body, signature).map_err(|_| Fault::Unauthorized)
}

/// The delivery ID, in exactly one of the headers [`DELIVERIES`].
pub fn delivery(headers: &HeaderMap) -> Option<&str> {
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
pub fn canonical(body: &[u8]) -> Result<String, Fault> {
    match serde_json::from_slice(body) {
        Ok(value @ Value::Object(_)) => Ok(value.to_string()),
        _ => Err(Fault::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::Request;
    use axum::http::HeaderValue;
    use axum::http::header::LOCATION;
    use axum::response::IntoResponse;
    use axum::routing::any;
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    use super::*;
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
