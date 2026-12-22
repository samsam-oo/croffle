//! Coarse description of the app a device paired or connected with, taken
//! from its `User-Agent` header, for the device list.
//!
//! Only fixed names leave this module: a browser family and an operating
//! system from short allowlists, shown as "Chrome on macOS", "Safari on
//! iPhone", just the browser or just the system when only one is
//! recognized, and nothing when neither is. The header itself, versions,
//! and any other part of it are never kept, stored, or logged.

use std::fmt;

use axum::http::HeaderMap;
use axum::http::header;

/// Browser families, checked in this order: browsers built on Chrome or
/// Safari also name those, so the more specific ones come first.
const BROWSERS: [(Browser, &[&str]); 6] = [
    (Browser::Edge, &["Edg/", "EdgA/", "EdgiOS/", "Edge/"]),
    (Browser::Opera, &["OPR/", "OPiOS/", "OPT/"]),
    (Browser::SamsungInternet, &["SamsungBrowser/"]),
    (Browser::Firefox, &["Firefox/", "FxiOS/"]),
    (Browser::Chrome, &["Chrome/", "CriOS/"]),
    (Browser::Safari, &[]),
];

/// Operating systems, checked in this order: iOS says "like Mac OS X" and
/// Android and ChromeOS say "Linux".
const SYSTEMS: [(System, &[&str]); 7] = [
    (System::Iphone, &["iPhone"]),
    (System::Ipad, &["iPad"]),
    (System::Android, &["Android"]),
    (System::ChromeOs, &["CrOS"]),
    (System::Windows, &["Windows"]),
    (System::MacOs, &["Macintosh", "Mac OS X"]),
    (System::Linux, &["Linux"]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Browser {
    Edge,
    Opera,
    SamsungInternet,
    Firefox,
    Chrome,
    Safari,
}

impl Browser {
    fn name(self) -> &'static str {
        match self {
            Self::Edge => "Edge",
            Self::Opera => "Opera",
            Self::SamsungInternet => "Samsung Internet",
            Self::Firefox => "Firefox",
            Self::Chrome => "Chrome",
            Self::Safari => "Safari",
        }
    }

    fn matches(self, tokens: &[&str], agent: &str) -> bool {
        match self {
            // Safari carries `Version/` next to `Safari/`; embedded web
            // views and other WebKit apps do not.
            Self::Safari => agent.contains("Safari/") && agent.contains("Version/"),
            _ => tokens.iter().any(|token| agent.contains(token)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum System {
    Iphone,
    Ipad,
    Android,
    ChromeOs,
    Windows,
    MacOs,
    Linux,
}

impl System {
    fn name(self) -> &'static str {
        match self {
            Self::Iphone => "iPhone",
            Self::Ipad => "iPad",
            Self::Android => "Android",
            Self::ChromeOs => "ChromeOS",
            Self::Windows => "Windows",
            Self::MacOs => "macOS",
            Self::Linux => "Linux",
        }
    }
}

/// A recognized client: a browser family, an operating system, or both.
/// Its [`Display`](fmt::Display) form is the label stored and listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Client {
    browser: Option<Browser>,
    system: Option<System>,
}

impl Client {
    /// The client named by a `User-Agent` value, or `None` when neither a
    /// browser nor a system is recognized.
    pub fn from_user_agent(agent: &str) -> Option<Self> {
        let browser = BROWSERS
            .iter()
            .find(|(browser, tokens)| browser.matches(tokens, agent))
            .map(|&(browser, _)| browser);
        let system = SYSTEMS
            .iter()
            .find(|(_, tokens)| tokens.iter().any(|token| agent.contains(token)))
            .map(|&(system, _)| system);
        (browser.is_some() || system.is_some()).then_some(Self { browser, system })
    }

    /// The client named by the only `User-Agent` header of a request;
    /// `None` when it is absent, repeated, or not visible ASCII.
    pub fn from_headers(headers: &HeaderMap) -> Option<Self> {
        let mut agents = headers.get_all(header::USER_AGENT).iter();
        let agent = agents.next()?;
        if agents.next().is_some() {
            return None;
        }
        Self::from_user_agent(agent.to_str().ok()?)
    }
}

impl fmt::Display for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.browser, self.system) {
            (Some(browser), Some(system)) => write!(f, "{} on {}", browser.name(), system.name()),
            (Some(browser), None) => f.write_str(browser.name()),
            (None, Some(system)) => f.write_str(system.name()),
            (None, None) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn label(agent: &str) -> Option<String> {
        Client::from_user_agent(agent).map(|client| client.to_string())
    }

    #[test]
    fn names_common_browsers_and_systems() {
        for (agent, expected) in [
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                "Chrome on macOS",
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 \
                 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1",
                "Safari on iPhone",
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
                "Firefox on Linux",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
                "Edge on Windows",
            ),
            (
                "Mozilla/5.0 (Linux; Android 14; SM-S918B) AppleWebKit/537.36 \
                 (KHTML, like Gecko) SamsungBrowser/26.0 Chrome/122.0.0.0 Mobile Safari/537.36",
                "Samsung Internet on Android",
            ),
            (
                "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 \
                 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1",
                "Chrome on iPad",
            ),
            (
                "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                "Chrome on ChromeOS",
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 OPR/115.0.0.0",
                "Opera on Windows",
            ),
        ] {
            assert_eq!(label(agent).as_deref(), Some(expected), "{agent}");
        }
    }

    #[test]
    fn keeps_only_what_it_recognizes() {
        // A WebKit view without Safari's `Version/` names only the system.
        assert_eq!(
            label(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
                 (KHTML, like Gecko)"
            )
            .as_deref(),
            Some("macOS"),
        );
        assert_eq!(label("Firefox/133.0").as_deref(), Some("Firefox"));
        for unknown in ["", "curl/8.5.0", "croffle-node/0.1", "Mozilla/5.0"] {
            assert_eq!(label(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn reads_one_ascii_header_only() {
        let chrome = "Mozilla/5.0 (X11; Linux x86_64) Chrome/131.0.0.0 Safari/537.36";
        let mut headers = HeaderMap::new();
        assert_eq!(Client::from_headers(&headers), None);
        headers.insert(header::USER_AGENT, HeaderValue::from_static(chrome));
        assert_eq!(
            Client::from_headers(&headers)
                .map(|client| client.to_string())
                .as_deref(),
            Some("Chrome on Linux"),
        );
        headers.append(header::USER_AGENT, HeaderValue::from_static(chrome));
        assert_eq!(Client::from_headers(&headers), None);
        let mut opaque = HeaderMap::new();
        opaque.insert(
            header::USER_AGENT,
            HeaderValue::from_bytes(b"Chrome/1 \xff Linux").expect("opaque header"),
        );
        assert_eq!(Client::from_headers(&opaque), None);
    }
}
