//! The engine supplies only minimum shell versions. Neither the web page nor
//! the reply chooses a store, a destination, or whether to install anything.

use std::time::Duration;

use reqwest::{StatusCode, redirect::Policy};
use semver::Version;
use serde::Deserialize;
#[cfg(mobile)]
use tauri::{AppHandle, Manager, WindowEvent};

use crate::origin::EngineOrigin;
use crate::shell::Session;

const MAX_BYTES: usize = 1024;
const CHECK_SECONDS: u64 = 5 * 60;
const OFFER_SECONDS: u64 = 24 * 60 * 60;

enum Platform {
    Ios,
    Android,
}

fn outdated(body: &[u8], platform: Platform, installed: &Version) -> bool {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Minimum<'a> {
        ios: &'a str,
        android: &'a str,
    }

    // Serde also accepts a struct as an array; require named platforms.
    if !body.trim_ascii_start().starts_with(b"{") {
        return false;
    }
    let Ok(minimum) = serde_json::from_slice::<Minimum<'_>>(body) else {
        return false;
    };
    let (Ok(ios), Ok(android)) = (Version::parse(minimum.ios), Version::parse(minimum.android))
    else {
        return false;
    };
    let required = match platform {
        Platform::Ios => ios,
        Platform::Android => android,
    };
    installed.cmp_precedence(&required).is_lt()
}

/// This is not a webview request: no cookies, device key, or pairing link.
async fn fetch(origin: &EngineOrigin) -> Option<Vec<u8>> {
    #[cfg(target_os = "android")]
    let builder = crate::android::http_client();
    #[cfg(not(target_os = "android"))]
    let builder = reqwest::Client::builder();
    let client = builder
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    let mut url = origin.url().clone();
    url.set_path("/api/app-versions");
    let mut response = client.get(url).send().await.ok()?;
    if response.status() != StatusCode::OK {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_BYTES - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// Requests belong to one session. The reminder limit belongs to the whole
/// running app, so changing servers or a minimum cannot repeatedly prompt.
#[derive(Default)]
pub(super) struct Checks {
    session: Option<Session>,
    // None while the request for this session is in flight.
    checked_at: Option<u64>,
    offered_at: Option<u64>,
    suspended: bool,
}

impl Checks {
    fn begin(&mut self, session: &Session, now: u64) -> bool {
        if self.suspended || !session.is_open() {
            return false;
        }
        if self.session.as_ref().is_some_and(Session::is_open)
            && self
                .checked_at
                .is_none_or(|last| now.saturating_sub(last) < CHECK_SECONDS)
        {
            return false;
        }
        self.session = Some(session.clone());
        self.checked_at = None;
        true
    }

    fn finish(&mut self, session: &Session, now: u64, needed: bool) -> bool {
        if !session.is_open() {
            return false;
        }
        if self.suspended {
            // Retry on return rather than using up the reminder in the background.
            self.session = None;
            return false;
        }
        self.checked_at = Some(now);
        if !needed
            || self
                .offered_at
                .is_some_and(|last| now.saturating_sub(last) < OFFER_SECONDS)
        {
            return false;
        }
        self.offered_at = Some(now);
        true
    }
}

#[cfg(mobile)]
fn checks(app: &AppHandle) -> std::sync::MutexGuard<'_, Checks> {
    app.state::<std::sync::Mutex<Checks>>()
        .inner()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(mobile)]
pub(super) fn check(app: &AppHandle, session: &Session) {
    #[cfg(target_os = "ios")]
    if option_env!("CROFFLE_APP_STORE_ID").is_none_or(str::is_empty) {
        return;
    }
    if !checks(app).begin(session, crate::now()) {
        return;
    }
    let (app, session) = (app.clone(), session.clone());
    tauri::async_runtime::spawn(async move {
        let body = tokio::select! {
            biased;
            () = session.closed() => return,
            body = fetch(&session.engine().origin) => body,
        };
        let platform = if cfg!(target_os = "android") {
            Platform::Android
        } else {
            Platform::Ios
        };
        let needed =
            body.is_some_and(|body| outdated(&body, platform, &app.package_info().version));
        if checks(&app).finish(&session, crate::now(), needed) {
            #[cfg(target_os = "ios")]
            app.state::<crate::ios::IosPlugin>().offer_update().await;
            #[cfg(target_os = "android")]
            app.state::<crate::android::AndroidPlugin>()
                .offer_update()
                .await;
        }
    });
}

#[cfg(mobile)]
pub(super) fn on_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != crate::MAIN {
        return;
    }
    let app = window.app_handle();
    match event {
        WindowEvent::Suspended => checks(app).suspended = true,
        // On iOS a brief interruption can end with focus, without a full
        // background-to-foreground transition. Count the two events only once.
        WindowEvent::Resumed | WindowEvent::Focused(true) => {
            let resumed = std::mem::take(&mut checks(app).suspended);
            if resumed && let Some(session) = app.state::<std::sync::Arc<crate::Shell>>().session()
            {
                check(app, &session);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::shell::Shell;

    #[test]
    fn compares_only_the_installed_platform_by_semver_precedence() {
        let body = br#"{"ios":"1.10.0+store.2","android":"1.9.0"}"#;
        let installed = Version::new(1, 9, 9);
        assert!(outdated(body, Platform::Ios, &installed));
        assert!(!outdated(body, Platform::Android, &installed));
        assert!(!outdated(body, Platform::Ios, &Version::new(1, 10, 0)));
        let prerelease = Version::parse("1.9.0-rc.1").expect("version");
        assert!(outdated(body, Platform::Android, &prerelease));
    }

    #[test]
    fn missing_ambiguous_or_malformed_answers_never_offer_an_update() {
        for body in [
            "<html>not found</html>",
            r#"["2.0.0","2.0.0"]"#,
            r#"{"ios":"2.0.0"}"#,
            r#"{"ios":"2.0","android":"2.0.0"}"#,
            r#"{"ios":"2.0.0","ios":"3.0.0","android":"2.0.0"}"#,
            r#"{"ios":"2.0.0","android":"2.0.0","url":"https://example.com"}"#,
        ] {
            assert!(!outdated(
                body.as_bytes(),
                Platform::Ios,
                &Version::new(1, 0, 0)
            ));
        }
    }

    #[test]
    fn a_reopened_origin_gets_a_fresh_check_but_not_a_second_prompt() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        let shell = Shell::launcher(None, Some(origin.clone()), None);
        let old = shell.session().expect("session");
        let mut checks = Checks::default();
        assert!(checks.begin(&old, 0));
        assert!(!checks.begin(&old, 1));
        assert!(shell.leave(&old, None));
        let attempt = shell.attempt().expect("launcher");
        let session = shell.open(attempt, origin, false, |_| true).expect("open");
        assert!(checks.begin(&session, 2));
        assert!(!checks.finish(&old, 3, true));
        assert!(checks.finish(&session, 4, true));
        assert!(!checks.begin(&session, 5));
        assert!(checks.begin(&session, 4 + CHECK_SECONDS));
        assert!(!checks.finish(&session, 4 + CHECK_SECONDS, true));
        assert!(checks.begin(&session, 4 + OFFER_SECONDS));
        assert!(checks.finish(&session, 4 + OFFER_SECONDS, true));
    }

    #[test]
    fn a_background_answer_does_not_spend_the_next_foreground_offer() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        let shell = Shell::fixed(origin).expect("shell");
        let session = shell.session().expect("session");
        let mut checks = Checks::default();
        assert!(checks.begin(&session, 0));
        checks.suspended = true;
        assert!(!checks.finish(&session, 1, true));
        checks.suspended = false;
        assert!(checks.begin(&session, 2));
        assert!(!checks.finish(&session, 3, false));
        assert!(checks.begin(&session, 3 + CHECK_SECONDS));
        assert!(checks.finish(&session, 4 + CHECK_SECONDS, true));
    }

    async fn exchange(reply: &str) -> Option<Vec<u8>> {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        let origin = EngineOrigin::parse(&format!("http://{addr}")).expect("origin");
        let server = async {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert_ne!(socket.read_buf(&mut request).await.expect("read"), 0);
            }
            let request = String::from_utf8(request)
                .expect("HTTP")
                .to_ascii_lowercase();
            assert!(request.starts_with("get /api/app-versions http/1.1\r\n"));
            assert!(request.contains(&format!("\r\nhost: {addr}\r\n")));
            assert!(!request.contains("authorization:") && !request.contains("cookie:"));
            socket.write_all(reply.as_bytes()).await.expect("reply");
            drop(socket);
            listener.accept().await
        };
        tokio::select! {
            _ = server => panic!("unexpected redirect or retry"),
            body = fetch(&origin) => body,
        }
    }

    #[tokio::test]
    async fn only_a_bounded_200_from_the_exact_engine_is_used() {
        assert!(exchange("HTTP/1.0 404 Not Found\r\n\r\n").await.is_none());
        assert!(
            exchange("HTTP/1.0 307 Redirect\r\nLocation: /other\r\n\r\n")
                .await
                .is_none()
        );
        let mut reply = format!("HTTP/1.0 200 OK\r\n\r\n{}", " ".repeat(MAX_BYTES));
        assert_eq!(exchange(&reply).await.expect("body").len(), MAX_BYTES);
        reply.push(' ');
        assert!(exchange(&reply).await.is_none());
    }
}
