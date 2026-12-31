//! The Composio pages the engine page may open in the system browser.
//!
//! The window itself never shows them. A sign-in page grants access to an
//! app account, so its address is never part of an error or a log line.

use url::Url;

/// The pages that lead to an API key, exactly as the web UI links them
/// (`COMPOSIO_KEYS_URL` and `COMPOSIO_USER_KEY_URL` in
/// `web/src/features/settings/integrations.ts`).
const KEY_PAGES: [&str; 2] = [
    "https://dashboard.composio.dev/~/project/settings/api-keys",
    "https://docs.composio.dev/reference/authenticating-to-composio#user-api-key",
];

/// The hosts of Composio's sign-in pages, the same as the engine's
/// (`LINK_HOSTS` in `engine/crates/services/src/integrations/provider.rs`).
const LINK_HOSTS: [&str; 2] = ["connect.composio.dev", "app.composio.dev"];

/// The page to open for `input`: one of [`KEY_PAGES`] or a sign-in page,
/// `None` for anything else. Only the returned URL may be opened, never
/// `input`, which another parser could read differently.
pub fn page(input: &str) -> Option<Url> {
    let url = Url::parse(input).ok()?;
    (KEY_PAGES.contains(&input) || connect_link(&url)).then_some(url)
}

/// Whether `url` is a Connect Link: `https`, one of [`LINK_HOSTS`] on the
/// default port, a path below `/link/`, no user info, no fragment.
fn connect_link(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| LINK_HOSTS.contains(&host))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url
            .path()
            .strip_prefix("/link/")
            .is_some_and(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(input: &str) -> Option<String> {
        page(input).map(String::from)
    }

    #[test]
    fn key_pages_and_connect_links_open_unchanged() {
        for allowed in [
            "https://dashboard.composio.dev/~/project/settings/api-keys",
            "https://docs.composio.dev/reference/authenticating-to-composio#user-api-key",
            "https://connect.composio.dev/link/lk_1",
            "https://app.composio.dev/link/lt_abc",
            "https://connect.composio.dev/link/lk_1?next=https%3A%2F%2Fexample.com&x=1",
        ] {
            assert_eq!(opened(allowed).as_deref(), Some(allowed));
        }
    }

    #[test]
    fn the_checked_form_is_opened_not_the_input() {
        for (input, expected) in [
            (
                "HTTPS://Connect.Composio.dev:443/link/lk_1",
                "https://connect.composio.dev/link/lk_1",
            ),
            (
                " https:\\\\connect.composio.dev\\link\\lk\n_1",
                "https://connect.composio.dev/link/lk_1",
            ),
            (
                "https://connect.composio.dev/link/a\"b c?d=\"e f\"",
                "https://connect.composio.dev/link/a%22b%20c?d=%22e%20f%22",
            ),
        ] {
            assert_eq!(opened(input).as_deref(), Some(expected), "{input:?}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for refused in [
            "",
            "/link/lk_1",
            "//connect.composio.dev/link/lk_1",
            "-a",
            "/bin/sh",
            "file:///etc/hosts",
            "file://connect.composio.dev/link/lk_1",
            "javascript:alert(1)",
            "data:text/html,hello",
            "mailto:a@connect.composio.dev",
            "ms-settings://connect.composio.dev/link/lk_1",
            "blob:https://connect.composio.dev/link/lk_1",
            // Connect Links that are not exact.
            "http://connect.composio.dev/link/lk_1",
            "https://connect.composio.dev:8443/link/lk_1",
            "https://user@connect.composio.dev/link/lk_1",
            "https://:secret@connect.composio.dev/link/lk_1",
            "https://connect.composio.dev@example.com/link/lk_1",
            "https://connect.composio.dev/link/lk_1#x",
            "https://connect.composio.dev/link/lk_1#",
            "https://connect.composio.dev",
            "https://connect.composio.dev/link",
            "https://connect.composio.dev/link/",
            "https://connect.composio.dev/link/?token=lk_1",
            "https://connect.composio.dev/linked/lk_1",
            "https://connect.composio.dev/LINK/lk_1",
            "https://connect.composio.dev/other/link/lk_1",
            "https://connect.composio.dev/link/../other",
            "https://connect.composio.dev/link/%2e%2e/other",
            "https://connect.composio.dev./link/lk_1",
            "https://connect.composio.dev.example.com/link/lk_1",
            "https://xconnect.composio.dev/link/lk_1",
            "https://a.connect.composio.dev/link/lk_1",
            "https://composio.dev/link/lk_1",
            "https://backend.composio.dev/link/lk_1",
            "https://dashboard.composio.dev/link/lk_1",
            // Key pages that are not exact.
            "http://dashboard.composio.dev/~/project/settings/api-keys",
            "https://dashboard.composio.dev/~/project/settings/api-keys/",
            "https://dashboard.composio.dev/~/project/settings/api-keys?x=1",
            "https://dashboard.composio.dev/~/project/settings/api-keys#x",
            "https://dashboard.composio.dev/",
            "https://docs.composio.dev/reference/authenticating-to-composio",
            "https://docs.composio.dev/reference/authenticating-to-composio#project-api-key",
            " https://docs.composio.dev/reference/authenticating-to-composio#user-api-key",
        ] {
            assert_eq!(opened(refused), None, "{refused:?}");
        }
    }
}
