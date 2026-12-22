//! The engine-served web UI over real TCP: only the document, at the app's
//! page addresses, and the loaded assets are served, with their media types
//! and policies, and nothing else on disk is reachable. Needs no database.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use croffle_engine::ingress::IngressPolicy;
use croffle_engine::web::{ASSET_CACHE, DOCUMENT_CSP, WebAssets};
use croffle_engine::{db, http};

use crate::support::{self, RawResponse, TestServer};

const INDEX: &str = r#"<!doctype html><script type="module" src="/assets/index-Ab_9.js"></script>"#;
const SCRIPT: &str = "export const ready = true;\n";
const STYLE: &str = "body{margin:0}\n";
const FONT: &str = "wOF2-placeholder";
const SECRET: &str = "outside-the-assets-directory";
const NOT_FOUND: &str = r#"{"error":"not_found"}"#;

/// A built UI in a fresh directory, with files around it that must never
/// be served. Removed on drop.
struct WebRoot(PathBuf);

impl WebRoot {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "croffle-web-it-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let assets = root.join("assets");
        fs::create_dir_all(assets.join("nested")).expect("create the web root");
        for (path, contents) in [
            (root.join("index.html"), INDEX),
            (root.join("secret.txt"), SECRET),
            (root.join("favicon.ico"), SECRET),
            (assets.join("index-Ab_9.js"), SCRIPT),
            (assets.join("index-Cd_0.css"), STYLE),
            (assets.join("geist-Ef_1.woff2"), FONT),
            (assets.join(".hidden.js"), SECRET),
            (assets.join("notes.txt"), SECRET),
            (assets.join("index-Ab_9.js.map"), SECRET),
            (assets.join("nested").join("inner.js"), SECRET),
        ] {
            fs::write(path, contents).expect("write a web file");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("secret.txt"), assets.join("link.js"))
            .expect("create a symlink");
        Self(root)
    }
}

impl Drop for WebRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The real router with the UI loaded and a database that is never
/// reached, behind the real listener.
async fn serve(root: &WebRoot) -> TestServer {
    let web = WebAssets::load(&root.0).expect("load the web UI");
    assert_eq!(web.asset_count(), 3, "only servable regular files load");
    let pool = db::connect_lazy(support::unreachable_options());
    TestServer::serve(
        http::router(http::AppState::new(pool).with_web(web)),
        IngressPolicy::default(),
    )
    .await
}

fn assert_ui_headers(response: &RawResponse, media_type: &str) {
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(
        response.header("content-type"),
        Some(media_type),
        "{response:?}"
    );
    assert_eq!(
        response.header("x-content-type-options"),
        Some("nosniff"),
        "{response:?}"
    );
    assert_eq!(
        response.header("referrer-policy"),
        Some("no-referrer"),
        "{response:?}"
    );
    assert_eq!(
        response.header("cross-origin-resource-policy"),
        Some("same-origin"),
        "{response:?}"
    );
    assert!(
        !response.has_header_prefix("access-control-"),
        "{response:?}"
    );
}

/// The document's own headers, on top of those of every UI response.
fn assert_document_headers(response: &RawResponse) {
    assert_ui_headers(response, "text/html; charset=utf-8");
    let length = INDEX.len().to_string();
    for (name, value) in [
        ("content-length", length.as_str()),
        ("cache-control", "no-store"),
        ("content-security-policy", DOCUMENT_CSP),
        ("cross-origin-opener-policy", "same-origin"),
    ] {
        assert_eq!(response.header(name), Some(value), "{name}: {response:?}");
    }
}

#[tokio::test]
async fn the_document_is_served_at_every_page_with_a_strict_policy() {
    let root = WebRoot::new();
    let server = serve(&root).await;
    let addr = server.addr();

    for directive in [
        "default-src 'none'",
        "script-src 'self'",
        "connect-src 'self' ipc: http://ipc.localhost",
        "frame-ancestors 'none'",
        "base-uri 'none'",
    ] {
        assert!(DOCUMENT_CSP.contains(directive), "{directive}");
    }
    assert!(!DOCUMENT_CSP.contains("unsafe"), "{DOCUMENT_CSP}");
    assert!(!DOCUMENT_CSP.contains('*'), "{DOCUMENT_CSP}");

    for page in [
        "/",
        "/chats",
        "/chats/new",
        "/chats/16",
        "/chats/16/messages/1",
        "/chats/9007199254740991/messages/9223372036854775807",
        "/settings",
        "/settings/appearance",
        "/settings/bot-settings",
        "/settings/bot-settings/2",
    ] {
        let document = support::get(addr, page).await;
        assert_document_headers(&document);
        assert_eq!(document.body, INDEX, "{page}");

        let head = support::request(addr, "HEAD", page, &[]).await;
        assert_document_headers(&head);
        assert_eq!(head.body, "", "{page}");

        // Opened from a pairing link: the token stays in the fragment, which
        // never reaches the server, and a query is refused.
        support::get(addr, &format!("{page}?pair=x"))
            .await
            .assert_json(400, r#"{"error":"invalid"}"#);
        for method in ["POST", "PUT", "DELETE", "OPTIONS"] {
            let response = support::request(addr, method, page, &[]).await;
            response.assert_json(405, r#"{"error":"method_not_allowed"}"#);
            assert_eq!(
                response.header("allow"),
                Some("GET,HEAD"),
                "{method} {page}"
            );
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn assets_are_served_with_their_media_types_and_cached() {
    let root = WebRoot::new();
    let server = serve(&root).await;
    let addr = server.addr();

    for (target, media_type, body) in [
        (
            "/assets/index-Ab_9.js",
            "text/javascript; charset=utf-8",
            SCRIPT,
        ),
        ("/assets/index-Cd_0.css", "text/css; charset=utf-8", STYLE),
        ("/assets/geist-Ef_1.woff2", "font/woff2", FONT),
    ] {
        let response = support::get(addr, target).await;
        assert_ui_headers(&response, media_type);
        assert_eq!(response.body, body, "{target}");
        assert_eq!(response.header("cache-control"), Some(ASSET_CACHE));
        assert_eq!(
            response.header("content-security-policy"),
            Some("default-src 'none'; frame-ancestors 'none'"),
            "assets are no documents"
        );

        let head = support::request(addr, "HEAD", target, &[]).await;
        assert_ui_headers(&head, media_type);
        assert_eq!(head.body, "");
        let length = body.len().to_string();
        assert_eq!(head.header("content-length"), Some(length.as_str()));
    }

    // Cross-origin requests get the file but no CORS grant.
    let cross = support::request(
        addr,
        "GET",
        "/assets/index-Ab_9.js",
        &["Origin: https://attacker.example.com"],
    )
    .await;
    assert_ui_headers(&cross, "text/javascript; charset=utf-8");

    support::get(addr, "/assets/index-Ab_9.js?v=1")
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let response = support::request(addr, "POST", "/assets/index-Ab_9.js", &[]).await;
    response.assert_json(405, r#"{"error":"method_not_allowed"}"#);
    server.stop().await;
}

#[tokio::test]
async fn nothing_else_on_disk_or_in_the_api_falls_through_to_the_ui() {
    let root = WebRoot::new();
    let server = serve(&root).await;
    let addr = server.addr();

    for target in [
        "/index.html",
        "/secret.txt",
        "/favicon.ico",
        "/assets",
        "/assets/",
        "/assets/.hidden.js",
        "/assets/notes.txt",
        "/assets/index-Ab_9.js.map",
        "/assets/link.js",
        "/assets/nested/inner.js",
        "/assets/../secret.txt",
        "/assets/%2e%2e/secret.txt",
        "/assets/..%2fsecret.txt",
        "/assets/%2e%2e%2fsecret.txt",
        "/assets/index-Ab_9.js/",
        "/assets/INDEX-AB_9.JS",
        "/assets/index-Ab_9%2ejs",
        "/assets//index-Ab_9.js",
        "//assets/index-Ab_9.js",
        "/api",
        "/api/",
        "/api/unknown",
        "/api/devices/1",
        "/chats/",
        "/chats/0",
        "/chats/016",
        "/chats/%31",
        "/chats/list",
        "/chats/16/",
        "/chats/16/17",
        "/chats/9007199254740992",
        "/chats/messages/1",
        "/chats//messages/1",
        "/chats/0/messages/1",
        "/chats/016/messages/1",
        "/chats/new/messages/1",
        "/chats/%31/messages/1",
        "/chats/9007199254740992/messages/1",
        "/chats/16/messages",
        "/chats/16/messages/",
        "/chats/16/messages/0",
        "/chats/16/messages/01",
        "/chats/16/messages/-1",
        "/chats/16/messages/%31",
        "/chats/16/messages/last",
        "/chats/16/messages/1/",
        "/chats/16/messages/1/2",
        "/chats/16/messages/9223372036854775808",
        "/chats/16/messages/..%2fsecret.txt",
        "/chats/16/Messages/1",
        "/chats/../secret.txt",
        "/chats/..%2fsecret.txt",
        "/settings/",
        "/settings/Appearance",
        "/settings/appearance/",
        "/settings/appearance/2",
        "/settings/secret.txt",
        "/settings/%2e%2e",
        "/settings/bot-settings/",
        "/settings/bot-settings/02",
        "/settings/bot-settings/2/3",
        "/unknown",
    ] {
        let response = support::get(addr, target).await;
        response.assert_json(404, NOT_FOUND);
        assert!(!response.body.contains(SECRET), "{target}");
    }
    support::get(addr, "/healthz")
        .await
        .assert_json(503, r#"{"status":"unavailable"}"#);
    server.stop().await;
}

/// Without a loaded UI (engine-only runs), the page addresses and `/assets/`
/// stay plain `404`s for every method.
#[tokio::test]
async fn an_engine_without_ui_serves_no_document() {
    let pool = db::connect_lazy(support::unreachable_options());
    let server = TestServer::serve(
        http::router(http::AppState::new(pool)),
        IngressPolicy::default(),
    )
    .await;
    for (method, target) in [
        ("GET", "/"),
        ("HEAD", "/"),
        ("POST", "/"),
        ("GET", "/chats"),
        ("GET", "/chats/16"),
        ("HEAD", "/chats/16"),
        ("GET", "/chats/16/messages/1"),
        ("HEAD", "/chats/16/messages/1"),
        ("GET", "/settings"),
        ("GET", "/settings/appearance"),
        ("GET", "/settings/bot-settings/2"),
        ("GET", "/assets/index-Ab_9.js"),
    ] {
        let response = support::request(server.addr(), method, target, &[]).await;
        assert_eq!(response.status, 404, "{method} {target}: {response:?}");
        response.assert_security_headers();
    }
    server.stop().await;
}
