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
            (assets.join("notifications.js"), SCRIPT),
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
    assert_eq!(web.asset_count(), 4, "only servable regular files load");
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

/// A redirect to `page` on the same origin that repeats nothing of the
/// query, which held "leak".
fn assert_redirect(response: &RawResponse, page: &str) {
    assert_eq!(response.status, 303, "{page}: {response:?}");
    assert_eq!(response.header("location"), Some(page), "{response:?}");
    assert_eq!(response.body, "", "{page}");
    assert!(!format!("{response:?}").contains("leak"), "{response:?}");
    response.assert_security_headers();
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
    // The longest address of a new chat still fits a request target.
    let bots: Vec<String> = (0..64)
        .map(|below| (9_007_199_254_740_991_u64 - below).to_string())
        .collect();
    let full_group = format!("/chats/new?bots={}", bots.join(","));

    for page in [
        "/",
        "/chats",
        "/chats/new",
        "/chats/new-bot",
        "/chats/inbox",
        "/chats/people",
        "/chats/people/join",
        "/chats/shared/0123456789abcdef0123456789abcdef",
        "/chats/16",
        "/chats/16/messages/1",
        "/chats/9007199254740991/messages/9223372036854775807",
        "/chats/new?bots=7",
        "/chats/new?bots=7,3",
        "/chats/new?bots=9007199254740991",
        full_group.as_str(),
        "/chats/16/screen/3",
        "/chats/16/browser/default",
        "/chats/16/browser/3",
        "/chats/16/browser/default/bots/9",
        "/chats/16/browser/3/bots/9",
        "/settings",
        "/settings/general",
        "/settings/appearance",
        "/settings/bot-settings",
        "/settings/bot-settings/2",
        "/settings/bot-settings/2/model-order",
        "/settings/bot-settings/2/approvals",
        "/settings/bot-settings/2/asking",
        "/settings/bot-settings/2/answers",
        "/settings/bot-settings/2/browser-proxy",
        "/settings/bot-settings/2/learning",
        "/settings/bot-settings/2/delete-bot",
        "/settings/bot-settings/2/channels",
        "/settings/bot-settings/2/connected-apps",
        "/settings/bot-settings/2/app-inbox",
        // Several of these sections also route their items by ID and view.
        "/settings/general/items/theme",
        "/settings/general/items/reports",
        "/settings/general/items/auto-topic",
        "/settings/general/items/reply-finished",
        "/settings/general/items/helper-model",
        "/settings/appearance/items/theme",
        "/settings/privacy/items/reports",
        "/settings/ai-accounts/items/accounts",
        "/settings/usage",
        "/settings/usage/items/usage",
        "/settings/nodes/items/nodes",
        "/settings/devices/items/devices",
        "/settings/members",
        "/settings/members/items/members",
        "/settings/federation",
        "/settings/federation/items/federation",
        "/settings/mcp/items/mcp",
        "/settings/integrations/items/mcp",
        "/settings/integrations/items/integrations",
        "/settings/integrations/items/app-provider",
        "/settings/channels/items/channels",
        "/settings/notifications/items/reply-finished",
        "/settings/notifications/items/security-key-read",
        "/settings/helper-model/items/helper-model",
        "/settings/archived-chats/items/archived-chats",
        // The sections stay pages of their own beside their items.
        "/settings/channels",
        "/settings/channels/0123456789abcdef0123456789abcdef",
        "/settings/channels/0123456789abcdef0123456789abcdef/answers",
        "/settings/channels/0123456789abcdef0123456789abcdef/access",
        "/settings/channels/0123456789abcdef0123456789abcdef/bots",
        "/settings/channels/0123456789abcdef0123456789abcdef/setup",
        "/settings/channels/0123456789abcdef0123456789abcdef/events",
        "/settings/channels/new",
        "/settings/channels/new/discord",
        "/settings/channels/new/slack",
        "/settings/channels/new/incoming",
        "/settings/channels/new/outgoing",
        "/settings/nodes",
        "/settings/nodes/9007199254740991",
        "/settings/nodes/1/scopes",
        "/settings/devices",
        "/settings/devices/1",
        "/settings/ai-accounts",
        "/settings/ai-accounts/new",
        "/settings/ai-accounts/1",
        "/settings/ai-accounts/1/edit",
        "/settings/mcp",
        "/settings/mcp/new",
        "/settings/mcp/0123456789abcdef0123456789abcdef",
        "/settings/mcp/0123456789abcdef0123456789abcdef/access",
        "/settings/mcp/0123456789abcdef0123456789abcdef/signin",
        "/settings/mcp/0123456789abcdef0123456789abcdef/edit",
        "/settings/integrations",
        "/settings/integrations/app_0123456789abcdef0123456789abcdef",
        "/settings/integrations/app_0123456789abcdef0123456789abcdef/access",
        "/settings/integrations/app_0123456789abcdef0123456789abcdef/edit",
        "/settings/schedules",
        "/settings/schedules/new",
        "/settings/schedules/7",
        "/settings/schedules/7/edit",
        "/settings/schedules/bots/2",
        "/settings/schedules/items/schedules",
    ] {
        let document = support::get(addr, page).await;
        assert_document_headers(&document);
        assert_eq!(document.body, INDEX, "{page}");

        let head = support::request(addr, "HEAD", page, &[]).await;
        assert_document_headers(&head);
        assert_eq!(head.body, "", "{page}");

        // Opened from a pairing link: the token stays in the fragment, which
        // never reaches the server, and other query fields are dropped.
        let separator = if page.contains('?') { '&' } else { '?' };
        for method in ["GET", "HEAD"] {
            let target = format!("{page}{separator}pair=leak");
            assert_redirect(&support::request(addr, method, &target, &[]).await, page);
        }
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
async fn a_query_never_leads_away_from_the_page() {
    let root = WebRoot::new();
    let server = serve(&root).await;
    let addr = server.addr();

    for (target, page) in [
        ("/?", "/"),
        ("/chats/16?", "/chats/16"),
        ("/chats/16?leak=1&chat=17", "/chats/16"),
        ("/chats/16?next=//leak.example.com/", "/chats/16"),
        ("/settings?/../../leak?leak", "/settings"),
        // Only the new chat takes bots.
        ("/chats?bots=7", "/chats"),
        ("/chats/new-bot?bots=7,3", "/chats/new-bot"),
        ("/chats/new-bot?name=leak", "/chats/new-bot"),
        ("/chats/16?bots=7,3", "/chats/16"),
        ("/settings?bots=7,3", "/settings"),
        // An absolute request target: its host is no part of the answer.
        ("http://leak.example.com/chats/16?leak", "/chats/16"),
    ] {
        let response = support::request(addr, "GET", target, &["X-Forwarded-Host: leak"]).await;
        assert_redirect(&response, page);
    }

    // A query makes no page of another path.
    for target in [
        "/chats/0?leak",
        "/chats/16/?leak",
        "/chats/new/bots/7,3?leak",
        "/chats/new/?bots=7,3",
        "/chats/new-bot/?name=leak",
        "/chats/%6eew?bots=7,3",
        "/chats/16/screen/default?leak",
        "/settings/appearance/items/reports?leak",
        "/settings/bot-settings/2/order?leak",
        "//leak.example.com/chats/16?leak",
        "//chats?leak",
        "/index.html?leak",
        "/unknown?leak",
    ] {
        for method in ["GET", "HEAD"] {
            let response = support::request(addr, method, target, &[]).await;
            assert_eq!(response.status, 404, "{method} {target}: {response:?}");
            assert_eq!(response.header("location"), None, "{method} {target}");
            response.assert_security_headers();
        }
    }
    // The asset route still rejects queries. Retired app APIs are not UI
    // pages, with or without a query, and must not redirect or reach a DB.
    support::raw_request(addr, "GET", "/assets/index-Ab_9.js?leak", &[])
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    let retired = support::raw_request(addr, "GET", "/api/devices?leak", &[]).await;
    retired.assert_json(404, NOT_FOUND);
    assert_eq!(retired.header("location"), None);
    support::request(addr, "POST", "/chats/16?leak", &[])
        .await
        .assert_json(405, r#"{"error":"method_not_allowed"}"#);
    server.stop().await;
}

#[tokio::test]
async fn a_new_chat_keeps_only_a_valid_list_of_bots() {
    let root = WebRoot::new();
    let server = serve(&root).await;
    let addr = server.addr();

    let ids = |count: u64| -> Vec<String> {
        (0..count)
            .map(|below| (9_007_199_254_740_991 - below).to_string())
            .collect()
    };
    let encoded_group = format!("/chats/new?bots={}", ids(64).join("%2C"));
    let full_group = format!("/chats/new?bots={}", ids(64).join(","));
    let too_many = format!("/chats/new?bots={}", ids(65).join(","));

    for (target, page) in [
        ("/chats/new?bots=7%2C3", "/chats/new?bots=7,3"),
        ("/chats/new?bots=7%2c3,9", "/chats/new?bots=7,3,9"),
        ("/chats/new?foo=leak&bots=7,3&bar=y", "/chats/new?bots=7,3"),
        ("/chats/new?bots=3,7&", "/chats/new?bots=3,7"),
        (
            "/chats/new?bots=7&next=//leak.example.com/",
            "/chats/new?bots=7",
        ),
        (
            "/chats/new?leak=%0d%0aSet-Cookie:x&bots=7",
            "/chats/new?bots=7",
        ),
        (
            "http://leak.example.com/chats/new?bots=7%2C3",
            "/chats/new?bots=7,3",
        ),
        (encoded_group.as_str(), full_group.as_str()),
        // Anything but one valid list is dropped as a whole.
        (too_many.as_str(), "/chats/new"),
        ("/chats/new?", "/chats/new"),
        ("/chats/new?leak", "/chats/new"),
        ("/chats/new?bots", "/chats/new"),
        ("/chats/new?bots=", "/chats/new"),
        ("/chats/new?bots=0", "/chats/new"),
        ("/chats/new?bots=07", "/chats/new"),
        ("/chats/new?bots=-7", "/chats/new"),
        ("/chats/new?bots=7,", "/chats/new"),
        ("/chats/new?bots=7,,3", "/chats/new"),
        ("/chats/new?bots=7,7", "/chats/new"),
        ("/chats/new?bots=7+3", "/chats/new"),
        ("/chats/new?bots=7,leak", "/chats/new"),
        ("/chats/new?bots=9007199254740992", "/chats/new"),
        ("/chats/new?bots=%37", "/chats/new"),
        ("/chats/new?bots=7%252C3", "/chats/new"),
        ("/chats/new?bots=7&bots=3", "/chats/new"),
        ("/chats/new?bots=7&bots=leak", "/chats/new"),
        ("/chats/new?Bots=7", "/chats/new"),
        ("/chats/new?%62ots=7", "/chats/new"),
        ("/chats/new?bots=7%0d%0aSet-Cookie:leak", "/chats/new"),
        ("/chats/new?bots=//leak.example.com/", "/chats/new"),
    ] {
        for method in ["GET", "HEAD"] {
            let headers = ["Authorization: Bearer leak", "Cookie: leak=1"];
            let response = support::request(addr, method, target, &headers).await;
            assert_redirect(&response, page);
            assert_eq!(response.header("set-cookie"), None, "{method} {target}");
        }
    }
    // The length limit of a request target comes before its query is read.
    let too_long = format!("{full_group}&leak={}", "a".repeat(http::MAX_URI_LEN));
    support::get(addr, &too_long)
        .await
        .assert_json(414, r#"{"error":"uri_too_long"}"#);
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

    let worker = support::get(addr, "/assets/notifications.js").await;
    assert_ui_headers(&worker, "text/javascript; charset=utf-8");
    assert_eq!(worker.header("cache-control"), Some("no-store"));
    assert_eq!(worker.header("service-worker-allowed"), None);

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
        "/chat",
        "/chats/new-bot/",
        "/chats/new-bot/messages/1",
        "/chats/new%2Dbot",
        "/chats/New-bot",
        "/chats/inbox/",
        "/chats/inbox/messages/1",
        "/chat/people",
        "/chats/people/",
        "/chats/people/unknown",
        "/chats/people/other",
        "/chats/people/create",
        "/chats/people/join/code",
        "/chats/people/messages/1",
        "/chats/shared",
        "/chats/shared/1",
        "/chats/shared/0123456789abcdef0123456789abcde",
        "/chats/shared/0123456789abcdef0123456789abcdef0",
        "/chats/shared/0123456789abcdef0123456789abcdeF",
        "/chats/shared/0123456789abcdef0123456789abcdef/messages/1",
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
        "/chats/new/",
        "/chats/new/bots",
        "/chats/new/bots/7",
        "/chats/new/bots/7,3",
        "/chats/new/screen/3",
        "/chats/new/browser/default",
        "/chats/new/browser/default/bots/9",
        "/chats/16/bots/7",
        "/chats/16/screen",
        "/chats/16/screen/0",
        "/chats/16/screen/default",
        "/chats/16/screen/3/",
        "/chats/16/screen/3/bots/9",
        "/chats/16/browser",
        "/chats/16/browser/0",
        "/chats/16/browser/Default",
        "/chats/16/browser/default/",
        "/chats/16/browser/3/bots",
        "/chats/16/browser/3/bots/0",
        "/chats/16/browser/3/bots/7,9",
        "/chats/16/browser/3/bots/9/",
        "/chats/16/browser/..%2fsecret.txt",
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
        "/settings/bot-settings/2/order",
        "/settings/bot-settings/2/app-sharing",
        "/settings/bot-settings/2/profile",
        "/settings/bot-settings/2/channels/",
        "/settings/bot-settings/2/app-inbox/",
        "/settings/bot-settings/02/app-inbox",
        "/settings/bot-settings/items/model-order",
        "/settings/general/items/mcp",
        "/settings/general/items/notifications",
        "/settings/integrations/items/helper-model",
        "/settings/integrations/items/app-provider/",
        "/settings/appearance/items",
        "/settings/appearance/items/",
        "/settings/appearance/items/reports",
        "/settings/appearance/items/theme/",
        "/settings/channels/items/access",
        "/settings/nodes/items/scopes",
        "/settings/devices/items/theme",
        "/settings/members/items/invite",
        "/settings/members/1",
        "/settings/federation/items/members",
        "/settings/federation/1",
        "/settings/ai-accounts/items/edit",
        "/settings/mcp/items/signin",
        "/settings/unknown/items/unknown",
        "/settings/channels/",
        "/settings/channels/1",
        "/settings/channels/0123456789ABCDEF0123456789ABCDEF",
        "/settings/channels/%30123456789abcdef0123456789abcdef",
        "/settings/channels//0123456789abcdef0123456789abcdef",
        "/settings/channels/0123456789abcdef0123456789abcdef/",
        "/settings/channels/0123456789abcdef0123456789abcdef/signin",
        "/settings/channels/0123456789abcdef0123456789abcdef/%61ccess",
        "/settings/channels/0123456789abcdef0123456789abcdef/access/",
        "/settings/channels/0123456789abcdef0123456789abcdef/access/1",
        "/settings/channels/new/",
        "/settings/channels/new/access",
        "/settings/channels/new/..%2f..%2fsecret.txt",
        "/settings/nodes/0",
        "/settings/nodes/new",
        "/settings/nodes/9007199254740992",
        "/settings/nodes/0/scopes",
        "/settings/nodes/1/edit",
        "/settings/nodes/1/scopes/",
        "/settings/devices/01",
        "/settings/devices/1/",
        "/settings/devices/1/edit",
        "/settings/ai-accounts/0",
        "/settings/ai-accounts/new/edit",
        "/settings/ai-accounts/1/access",
        "/settings/mcp/1",
        "/settings/mcp/new/access",
        "/settings/mcp/new/edit",
        "/settings/mcp/0123456789abcdef0123456789abcdef/edit/",
        "/settings/mcp/0123456789abcdef0123456789abcdef/bots",
        "/settings/integrations/new",
        "/settings/integrations/0123456789abcdef0123456789abcdef",
        "/settings/integrations/app_0123456789abcdef0123456789abcdef/signin",
        "/settings/integrations/app_0123456789abcdef0123456789abcdef/edit/",
        "/settings/schedules/0",
        "/settings/schedules/new/edit",
        "/settings/schedules/7/runs",
        "/settings/schedules/bots",
        "/settings/schedules/bots/0",
        "/settings/schedules/bots/edit",
        "/settings/schedules/items/theme",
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
        ("GET", "/chats/new-bot"),
        ("GET", "/chats/inbox"),
        ("GET", "/chats/people"),
        ("GET", "/chats/shared/0123456789abcdef0123456789abcdef"),
        ("GET", "/chats/16"),
        ("HEAD", "/chats/16"),
        ("GET", "/chats/16/messages/1"),
        ("HEAD", "/chats/16/messages/1"),
        ("GET", "/settings"),
        ("GET", "/settings/appearance"),
        ("GET", "/settings/bot-settings/2"),
        ("GET", "/settings/channels/new/discord"),
        ("GET", "/settings/nodes/1/scopes"),
        ("GET", "/chats?x"),
        ("GET", "/chats/new?bots=7,3"),
        ("GET", "/chats/new?bots=7%2C3"),
        ("GET", "/chats/16/screen/3"),
        ("GET", "/chats/16/browser/default/bots/9"),
        ("GET", "/settings/bot-settings/2/app-inbox"),
        ("GET", "/settings/appearance/items/theme"),
        ("GET", "/assets/index-Ab_9.js"),
    ] {
        let response = support::request(server.addr(), method, target, &[]).await;
        assert_eq!(response.status, 404, "{method} {target}: {response:?}");
        response.assert_security_headers();
    }
    server.stop().await;
}
