//! Links that lead out of the app: which ones the system gets, and how.
//!
//! The main window never follows them itself. A click on a link asks for a new
//! window, which is refused, and the address goes from here to the system. The
//! texts with these links come from an AI, other people, and pages that a bot
//! read, so what they may name is decided here, not by the page.
//!
//! An address is never logged or part of an error.

use std::sync::Arc;

use tauri::{AppHandle, Manager as _};
use url::Url;

use crate::origin;
use crate::shell::{Session, Shell};
use crate::{EngineCaller, MAIN};

/// Whether the webview asks for a link in a new window as for a navigation:
/// WebKit asks about both in `decidePolicyForNavigationAction`, before it
/// would create the window, and Android's web view has no new windows. Wry
/// reports no new window at all on iOS and Android. `WebView2` and `WebKitGTK`
/// report one instead.
pub(crate) const ASKED_AS_NAVIGATION: bool = cfg!(any(target_vendor = "apple", mobile));

/// The longest address that is passed on, in bytes.
const MAX_BYTES: usize = 8 * 1024;

/// Schemes that are never passed on, beside those that start with `ms-cxh`;
/// the one list that documents why. `REFUSED_SCHEMES` in
/// `web/src/features/chat/safeHref.ts` is the same, so that such a link stays
/// text in chats; a test compares them.
const REFUSED: &[&str] = &[
    // Scripts, inline content, and local files.
    "about",
    "blob",
    "data",
    "file",
    "filesystem",
    "jar",
    "javascript",
    "vbscript",
    "view-source",
    "ws",
    "wss",
    // Tauri's, inside the app. Croffle registers none of its own.
    "asset",
    "ipc",
    "tauri",
    // Files on the network. Mounting or listing one can send the user's
    // login to whoever wrote the link.
    "afp",
    "cifs",
    "dav",
    "davs",
    "ftp",
    "ftps",
    "nfs",
    "sftp",
    "smb",
    "tftp",
    "webdav",
    "webdavs",
    // Windows handlers with known abuse: running commands or installers,
    // searching a stranger's share, or sending the user's login.
    "hcp",
    "ldap",
    "ldaps",
    "ms-appinstaller",
    "ms-msdt",
    "ms-officecmd",
    "search",
    "search-ms",
    "shell",
    // Refused by Chrome (`kDeniedSchemes`) or Firefox
    // (`network.protocol-handler.external.*`) as well: old help, disk, news
    // and resource handlers, and Script Editor on a Mac.
    "applescript",
    "disk",
    "disks",
    "help",
    "ie.http",
    "iehistory",
    "ierss",
    "mk",
    "moz-icon",
    "ms-help",
    "nntp",
    "res",
    "vnd.ms.radio",
    // Installs an app from any server, on Apple's systems.
    "itms-services",
    // Opens a manual page in a terminal, on a Mac.
    "x-man-page",
    // Name a part of another app, or its data, on Android.
    "android-app",
    "content",
    "intent",
    // Windows drops this prefix and opens what follows.
    "url",
    // Not a scheme but the start of an address without one.
    "localhost",
];

/// How a link opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `http` and `https`, in a browser.
    Web,
    /// `mailto` and `tel`, whose apps only prepare a message or a call.
    Direct,
    /// Any other scheme, in whatever app registered it. Asks the user first.
    App,
}

/// A link that may leave the app.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Link {
    pub kind: Kind,
    pub url: Url,
}

impl Link {
    /// The link to open for `url`, or `None` if it is refused. Only the
    /// returned address may be opened: characters with a meaning on a
    /// handler's command line, such as spaces and quotes, are escaped in it.
    pub(crate) fn to(url: &Url) -> Option<Self> {
        if url.as_str().len() > MAX_BYTES {
            return None;
        }
        let kind = match url.scheme() {
            "http" | "https" => {
                let host = url.host_str()?.trim_end_matches('.');
                if origin::reserved(host) || !url.username().is_empty() || url.password().is_some()
                {
                    return None;
                }
                Kind::Web
            }
            "mailto" | "tel" => Kind::Direct,
            // One letter is a Windows drive.
            scheme
                if scheme.len() == 1
                    || scheme.starts_with("ms-cxh")
                    || REFUSED.contains(&scheme) =>
            {
                return None;
            }
            _ => Kind::App,
        };
        let text = escaped(url.as_str());
        if text.len() > MAX_BYTES || (kind != Kind::Web && holds_control(&text)) {
            return None;
        }
        let url = Url::parse(&text).ok()?;
        Some(Self { kind, url })
    }
}

/// `text` with everything percent-encoded that is neither reserved nor
/// unreserved in an address; what is encoded already stays.
fn escaped(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~!*'();:@&=+$,/?#[]%".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    out
}

/// Whether an escape in `text` stands for a control character, which an app
/// could pass on decoded. Tabs and line breaks are ordinary in a prepared
/// message. A parsed address holds control characters only escaped.
fn holds_control(text: &str) -> bool {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    text.as_bytes().windows(3).any(|part| {
        part[0] == b'%'
            && matches!(
                (digit(part[1]), digit(part[2])),
                (Some(0), Some(0..=8 | 11 | 12 | 14 | 15))
                    | (Some(1), Some(_))
                    | (Some(7), Some(15))
            )
    })
}

/// Opens the link to `url` that the page in the main window asked for, if it
/// may leave the app. Returns at once: the webview waits on the main thread.
pub(crate) fn follow(app: &AppHandle, url: &Url) {
    let Some(link) = Link::to(url) else {
        return;
    };
    let Some(session) = app.state::<Arc<Shell>>().leaving(url) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(caller) = caller(&app, session) {
            open(&app, &caller, link).await;
        }
    });
}

/// The page of `session`, if the main window shows it, like for a command.
fn caller(app: &AppHandle, session: Session) -> Option<EngineCaller> {
    let page = app.get_webview_window(MAIN)?.url().ok()?;
    (session.is_open() && session.engine().origin.allows(&page)).then_some(EngineCaller(session))
}

#[cfg(desktop)]
async fn open(app: &AppHandle, caller: &EngineCaller, link: Link) {
    use crate::desktop::link;

    if link.kind == Kind::App && !link::confirm(app, caller, &link.url).await {
        return;
    }
    if !crate::open_page(app.clone(), link.url, None).await {
        link::report_failure(app, caller).await;
    }
}

/// The Swift side asks the user and reports a failure itself.
#[cfg(target_os = "ios")]
async fn open(app: &AppHandle, _caller: &EngineCaller, link: Link) {
    app.state::<crate::ios::IosPlugin>().open_link(&link).await;
}

/// Links to other apps stay closed: there is no question to ask first yet.
#[cfg(target_os = "android")]
async fn open(app: &AppHandle, _caller: &EngineCaller, link: Link) {
    if link.kind != Kind::App {
        crate::open_page(app.clone(), link.url, None).await;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn link(text: &str) -> Option<(Kind, String)> {
        let url = Url::parse(text).expect(text);
        Link::to(&url).map(|link| (link.kind, link.url.into()))
    }

    fn kind(text: &str) -> Option<Kind> {
        link(text).map(|(kind, _)| kind)
    }

    #[test]
    fn links_are_told_apart_by_scheme() {
        for (text, expected) in [
            ("https://example.com/a?b=c#d", Kind::Web),
            ("HTTP://Example.com:8080", Kind::Web),
            ("http://192.0.2.7/", Kind::Web),
            ("mailto:ada@example.com?subject=Hi", Kind::Direct),
            ("TEL:+123456", Kind::Direct),
            ("slack://channel?team=T1&id=C1", Kind::App),
            ("spotify:track:1", Kind::App),
            ("com.example.app:/callback", Kind::App),
            ("vscode://file/a/b.rs:3", Kind::App),
            // User names are part of such addresses.
            ("sip:ada@example.com", Kind::App),
            ("ssh://ada@example.com", Kind::App),
        ] {
            assert_eq!(kind(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn dangerous_and_internal_schemes_are_refused_in_any_case() {
        for scheme in REFUSED {
            for text in [
                format!("{scheme}:x"),
                format!("{}://example.com/x", scheme.to_uppercase()),
            ] {
                // Some need more than this to be an address at all.
                if let Ok(url) = Url::parse(&text) {
                    assert_eq!(Link::to(&url), None, "{text}");
                }
            }
        }
        for text in [
            "javascript:alert(1)",
            "java\tscript:alert(1)",
            "data:text/html,hello",
            "about:blank",
            "file:///etc/hosts",
            "blob:https://example.com/0f6c3a3e",
            "tauri://localhost/",
            "MS-MSDT:/id",
            "ms-cxh:x",
            "ms-cxh-full://0",
            "url:file:///c:/windows",
            r"c:\windows\system32",
            "localhost:3000/",
        ] {
            assert_eq!(kind(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_app_s_own_hosts_and_user_info_are_refused_in_web_links() {
        for text in [
            "http://tauri.localhost/",
            "https://IPC.localhost:8443/load_key",
            "http://asset.localhost./x",
            "https://ada@example.com/",
            "https://:secret@example.com/",
            "https://example.com@evil.example/",
        ] {
            assert_eq!(kind(text), None, "{text}");
        }
        assert_eq!(kind("http://app.localhost:3000/"), Some(Kind::Web));
        assert_eq!(
            kind("https://tauri.localhost.example.com/"),
            Some(Kind::Web)
        );
    }

    #[test]
    fn nothing_in_an_address_can_end_an_argument_of_its_handler() {
        assert_eq!(
            link("foo:a\" --run `b` \\c|d<e>^{f}"),
            Some((
                Kind::App,
                "foo:a%22%20--run%20%60b%60%20%5Cc%7Cd%3Ce%3E%5E%7Bf%7D".to_owned()
            ))
        );
        // What was escaped already means the same as before.
        let same = "https://example.com/a%20b?c=%22d%22&e[]=f#g";
        assert_eq!(link(same), Some((Kind::Web, same.to_owned())));
    }

    #[test]
    fn control_characters_never_reach_another_app() {
        for text in [
            "foo:a\u{1}b",
            "foo://x?a=%00",
            "foo://x?a=%1b[0m",
            "foo://x/%7F",
            "mailto:ada@example.com?body=%08",
        ] {
            assert_eq!(kind(text), None, "{text:?}");
        }
        assert_eq!(
            kind("mailto:ada@example.com?body=a%0D%0Ab%09c"),
            Some(Kind::Direct)
        );
        assert_eq!(
            link("https://example.com/a\u{1}b"),
            Some((Kind::Web, "https://example.com/a%01b".to_owned()))
        );
    }

    #[test]
    fn an_address_is_bounded_also_once_escaped() {
        let fits = format!("foo:{}", "a".repeat(MAX_BYTES - 4));
        assert_eq!(kind(&fits), Some(Kind::App));
        assert_eq!(kind(&format!("{fits}a")), None);
        assert_eq!(kind(&format!("foo:{}b", "\"".repeat(MAX_BYTES / 2))), None);
    }

    #[test]
    fn chats_refuse_the_same_schemes() {
        let web = include_str!("../../web/src/features/chat/safeHref.ts");
        let (_, rest) = web
            .split_once("REFUSED_SCHEMES: readonly string[] = [")
            .expect("the list");
        let (list, _) = rest.split_once(']').expect("its end");
        let web: BTreeSet<&str> = list.split('"').skip(1).step_by(2).collect();
        let native: BTreeSet<&str> = REFUSED.iter().copied().collect();
        assert_eq!(web, native);
    }
}
