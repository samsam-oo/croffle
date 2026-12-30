//! Ingress policy enforced by the real listener over real TCP. These tests
//! serve a probe router and need no database.

use std::ffi::OsString;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::extract::{Request, State};
use axum::routing::get;
use croffle_engine::ingress::{
    ALLOW_PUBLIC, ClientAddr, IngressPolicy, PROXY_KEY, PUBLIC_HOOKS, TRAEFIK_HOST,
};

use crate::support::{self, RawResponse, TestServer};

/// Obviously fake key; never a real credential.
const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const WRONG_KEY: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const FORBIDDEN: &str = r#"{"error":"forbidden"}"#;
const PASSED_THROUGH: [&str; 8] = [
    "forwarded",
    "x-croffle-proxy-key",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-port",
    "x-forwarded-proto",
    "x-forwarded-server",
    "x-real-ip",
];

/// Reports the admitted client and whether any proof or forwarding header
/// reached the handler; counts every request that got past the listener.
async fn probe(State(hits): State<Arc<AtomicUsize>>, request: Request) -> String {
    hits.fetch_add(1, Ordering::SeqCst);
    let leaked = PASSED_THROUGH
        .iter()
        .any(|name| request.headers().contains_key(*name));
    match request.extensions().get::<ClientAddr>() {
        Some(client) => format!(
            "{}|{}{}|{}",
            client.ip(),
            client.via_proxy(),
            if client.https() { "|https" } else { "" },
            if leaked { "leaked" } else { "clean" }
        ),
        None => "no-client".to_owned(),
    }
}

struct Probe {
    server: TestServer,
    hits: Arc<AtomicUsize>,
}

impl Probe {
    async fn start(vars: &[(&str, &str)]) -> Self {
        let policy = IngressPolicy::from_lookup(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(*value))
        })
        .expect("valid ingress policy");
        let hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route("/probe", get(probe))
            .route("/hooks/{id}", get(probe).post(probe))
            .with_state(Arc::clone(&hits));
        let server = TestServer::serve(app, policy).await;
        Self { server, hits }
    }

    async fn get(&self, headers: &[&str]) -> RawResponse {
        support::request(self.server.addr(), "GET", "/probe", headers).await
    }

    async fn admitted(&self, headers: &[&str], expected: &str) {
        let response = self.get(headers).await;
        assert_eq!(response.status, 200, "{headers:?}: {response:?}");
        assert_eq!(response.body, expected, "{headers:?}");
    }

    async fn denied(&self, headers: &[&str]) {
        let before = self.hits.load(Ordering::SeqCst);
        let response = self.get(headers).await;
        response.assert_json(403, FORBIDDEN);
        assert!(!response.body.contains(KEY), "{response:?}");
        assert_eq!(
            self.hits.load(Ordering::SeqCst),
            before,
            "a denied request reached the router: {headers:?}"
        );
    }

    async fn finish(self) {
        self.server.stop().await;
    }
}

fn header(name: &str, value: impl std::fmt::Display) -> String {
    format!("{name}: {value}")
}

fn proof(key: &str) -> String {
    header("X-Croffle-Proxy-Key", key)
}

fn forwarded_for(value: impl std::fmt::Display) -> String {
    header("X-Forwarded-For", value)
}

/// Private test addresses are built, never written as literals.
fn private_v4(c: u8, d: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 0, c, d)
}

#[tokio::test]
async fn direct_mode_admits_loopback_and_never_trusts_forwarding() {
    let probe = Probe::start(&[]).await;
    probe.admitted(&[], "127.0.0.1|false|clean").await;
    // X-Forwarded-Host/-Proto are ignored and stripped, not trusted.
    probe
        .admitted(
            &[
                "X-Forwarded-Proto: https",
                "X-Forwarded-Host: engine.example.com",
            ],
            "127.0.0.1|false|clean",
        )
        .await;

    let client = private_v4(0, 1);
    for forged in [
        forwarded_for(client),
        header("Forwarded", format!("for={client}")),
        header("X-Real-IP", client),
        proof(KEY),
    ] {
        probe.denied(&[&forged]).await;
    }
    probe.finish().await;
}

#[tokio::test]
async fn proxy_mode_requires_a_valid_proof_and_one_private_client() {
    let probe = Probe::start(&[(PROXY_KEY, KEY)]).await;
    let client = private_v4(3, 4);
    let lan = Ipv4Addr::new(192, 168, 40, 2);
    let ula = Ipv6Addr::new(0xfd12, 0x3456, 0x789a, 1, 0, 0, 0, 1);

    // Local health checks: bare loopback without forwarding headers.
    probe.admitted(&[], "127.0.0.1|false|clean").await;

    let key = proof(KEY);
    probe
        .admitted(
            &[
                &key,
                &forwarded_for(client),
                "X-Forwarded-Proto: http",
                "X-Forwarded-Host: localhost:8080",
            ],
            &format!("{client}|true|clean"),
        )
        .await;
    probe
        .admitted(&[&key, &forwarded_for(lan)], &format!("{lan}|true|clean"))
        .await;
    probe
        .admitted(&[&key, &forwarded_for(ula)], &format!("{ula}|true|clean"))
        .await;
    // IPv4-mapped IPv6 is reported as IPv4.
    probe
        .admitted(
            &[&key, &forwarded_for(client.to_ipv6_mapped())],
            &format!("{client}|true|clean"),
        )
        .await;
    // Hex case does not matter.
    probe
        .admitted(
            &[&proof(&KEY.to_ascii_uppercase()), &forwarded_for(client)],
            &format!("{client}|true|clean"),
        )
        .await;

    let other = private_v4(3, 5);
    let denied: Vec<Vec<String>> = vec![
        // Unverified forwarding.
        vec![forwarded_for(client)],
        vec![header("Forwarded", format!("for={client}"))],
        vec![header("X-Real-IP", client)],
        // Forged, malformed, or duplicate proofs.
        vec![proof(WRONG_KEY), forwarded_for(client)],
        vec![proof(&KEY[..63]), forwarded_for(client)],
        vec![proof(&format!("{KEY}00")), forwarded_for(client)],
        vec![proof("not-a-key"), forwarded_for(client)],
        vec![proof(KEY), proof(KEY), forwarded_for(client)],
        vec![proof(WRONG_KEY), proof(KEY), forwarded_for(client)],
        // Valid proof, but the client is missing, duplicated, or malformed.
        vec![proof(KEY)],
        vec![proof(KEY), forwarded_for(client), forwarded_for(client)],
        vec![proof(KEY), forwarded_for(format!("{other}, {client}"))],
        vec![proof(KEY), forwarded_for(format!("{client}:443"))],
        vec![proof(KEY), forwarded_for(format!("[{ula}]"))],
        vec![proof(KEY), forwarded_for("unknown")],
        // Valid proof with an extra spoofable header.
        vec![
            proof(KEY),
            forwarded_for(client),
            header("Forwarded", format!("for={other}")),
        ],
        vec![
            proof(KEY),
            forwarded_for(client),
            header("X-Real-IP", other),
        ],
        // Valid proof, public or unusable client.
        vec![proof(KEY), forwarded_for("203.0.113.7")],
        vec![proof(KEY), forwarded_for("::ffff:203.0.113.7")],
        vec![proof(KEY), forwarded_for("2001:db8::7")],
        vec![proof(KEY), forwarded_for("0.0.0.0")],
        // A future WebSocket upgrade gets no exemption.
        vec![
            "Upgrade: websocket".to_owned(),
            "Sec-WebSocket-Version: 13".to_owned(),
            "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==".to_owned(),
            forwarded_for(client),
        ],
    ];
    for headers in &denied {
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        probe.denied(&headers).await;
    }
    probe.finish().await;
}

#[tokio::test]
async fn traefik_requires_consistent_forwarding_for_https_and_websocket_upgrades() {
    let host = "engine.example.com";
    let probe = Probe::start(&[(TRAEFIK_HOST, host)]).await;
    let addr = probe.server.addr();
    let client = private_v4(3, 4);
    let send = |headers: &str| {
        let request = format!("GET /probe HTTP/1.1\r\nHost: {host}\r\n{headers}\r\n\r\n");
        async move { support::send_raw(addr, request.as_bytes()).await }
    };
    let edge = format!(
        "X-Forwarded-Host: {host}\r\nX-Real-IP: {client}\r\n\
         X-Forwarded-Port: 443\r\nX-Forwarded-Server: edge.example.com"
    );
    let https = format!("{edge}\r\nX-Forwarded-Proto: https\r\nConnection: close");
    let wss = format!("{edge}\r\nX-Forwarded-Proto: wss");
    let upgrade = "Connection: Upgrade, close\r\nUpgrade: websocket\r\n\
                   Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==";
    let client_header = forwarded_for(client);
    for headers in [
        format!("{https}\r\n{client_header}"),
        format!("{wss}\r\n{upgrade}\r\n{client_header}"),
    ] {
        let response = send(&headers).await;
        assert_eq!(response.status, 200, "{headers}: {response:?}");
        assert_eq!(response.body, format!("{client}|true|https|clean"));
    }

    let other = private_v4(3, 5);
    for headers in [
        "Connection: close".to_owned(),
        format!("{wss}\r\nConnection: close\r\n{client_header}"),
        format!("{https}\r\nX-Forwarded-For: {other}"),
        format!("{https}\r\nX-Forwarded-For: {other}, {client}"),
        format!("{https}\r\n{client_header}\r\nForwarded: for={other}"),
        format!("{https}\r\n{client_header}\r\n{}", proof(KEY)),
    ] {
        send(&headers).await.assert_json(403, FORBIDDEN);
    }
    assert_eq!(probe.hits.load(Ordering::SeqCst), 2);
    probe.finish().await;
}

#[tokio::test]
async fn denial_precedes_routing_and_keeps_the_connection_usable() {
    let probe = Probe::start(&[]).await;
    let forged = forwarded_for(private_v4(0, 9));
    for (method, target) in [("GET", "/missing"), ("POST", "/probe"), ("HEAD", "/probe")] {
        let response = support::request(probe.server.addr(), method, target, &[&forged]).await;
        assert_eq!(response.status, 403, "{method} {target}: {response:?}");
        response.assert_security_headers();
    }
    // Two requests on one keep-alive connection: denied, then admitted.
    let pipelined = format!(
        "GET /probe HTTP/1.1\r\nHost: localhost\r\n{forged}\r\n\r\n\
         GET /probe HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    );
    let response = support::send_raw(probe.server.addr(), pipelined.as_bytes()).await;
    assert_eq!(response.status, 403, "{response:?}");
    assert!(
        response.body.ends_with("127.0.0.1|false|clean"),
        "{response:?}"
    );
    probe.finish().await;
}

#[tokio::test]
async fn public_hooks_admit_only_https_deliveries_of_public_clients() {
    let public = "203.0.113.7";
    let hook = format!("/hooks/{}", "0a".repeat(16));
    let (key, client) = (proof(KEY), forwarded_for(public));
    let https = "X-Forwarded-Proto: https";
    let delivery = [key.as_str(), client.as_str(), https];

    let probe = Probe::start(&[(PROXY_KEY, KEY)]).await;
    let response = support::request(probe.server.addr(), "POST", &hook, &delivery).await;
    response.assert_json(403, FORBIDDEN);
    probe.finish().await;

    let probe = Probe::start(&[(PROXY_KEY, KEY), (PUBLIC_HOOKS, "1")]).await;
    let addr = probe.server.addr();
    let response = support::request(addr, "POST", &hook, &delivery).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(response.body, format!("{public}|true|https|clean"));

    let query = format!("{hook}?a=1");
    let http = [key.as_str(), client.as_str(), "X-Forwarded-Proto: http"];
    let unproven = [client.as_str(), https];
    let wrong = proof(WRONG_KEY);
    let forged = [wrong.as_str(), client.as_str(), https];
    for (method, target, headers) in [
        ("GET", hook.as_str(), &delivery[..]),
        ("POST", "/probe", &delivery[..]),
        ("POST", "/hooks/short", &delivery[..]),
        ("POST", query.as_str(), &delivery[..]),
        ("POST", hook.as_str(), &http[..]),
        ("POST", hook.as_str(), &delivery[..2]),
        ("POST", hook.as_str(), &unproven[..]),
        ("POST", hook.as_str(), &forged[..]),
    ] {
        let response = support::request(addr, method, target, headers).await;
        response.assert_json(403, FORBIDDEN);
    }
    assert_eq!(probe.hits.load(Ordering::SeqCst), 1);

    // Each request of one connection is decided on its own.
    let head = format!("Host: localhost\r\n{key}\r\n{client}\r\n{https}\r\n");
    let pipelined = format!(
        "POST {hook} HTTP/1.1\r\n{head}Content-Length: 0\r\n\r\n\
         GET /probe HTTP/1.1\r\n{head}Connection: close\r\n\r\n"
    );
    let response = support::send_raw(addr, pipelined.as_bytes()).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert!(response.body.ends_with(FORBIDDEN), "{response:?}");
    assert_eq!(probe.hits.load(Ordering::SeqCst), 2);
    probe.finish().await;
}

#[tokio::test]
async fn public_clients_need_allow_public_set_to_one() {
    let public = "203.0.113.7";
    let probe = Probe::start(&[(PROXY_KEY, KEY), (ALLOW_PUBLIC, "0")]).await;
    probe.denied(&[&proof(KEY), &forwarded_for(public)]).await;
    probe.finish().await;

    let probe = Probe::start(&[(PROXY_KEY, KEY), (ALLOW_PUBLIC, "1")]).await;
    probe
        .admitted(
            &[&proof(KEY), &forwarded_for(public)],
            &format!("{public}|true|clean"),
        )
        .await;
    // Still never unverified forwarding, unspecified, broadcast, or multicast.
    probe.denied(&[&forwarded_for(public)]).await;
    for never in ["0.0.0.0", "::", "255.255.255.255", "ff02::1"] {
        probe.denied(&[&proof(KEY), &forwarded_for(never)]).await;
    }
    probe.finish().await;
}
