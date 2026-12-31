//! Which host names may be shown and logged.

use url::{Host, Url};

use crate::risk;

/// Shortest site name taken for an opaque handle.
pub const MIN_HANDLE: usize = 20;
/// Last labels of host names that are reserved or used only inside a network.
const INTERNAL_ENDS: [&str; 14] = [
    "alt",
    "arpa",
    "corp",
    "example",
    "home",
    "internal",
    "intranet",
    "invalid",
    "lan",
    "local",
    "localdomain",
    "localhost",
    "onion",
    "test",
];
/// Most digits of a host name that is logged; more may be an address or ID.
const MAX_HOST_DIGITS: usize = 3;

/// The host of `url` where it is a public-looking name of two labels, alone
/// or after `www.`. Any other name is left out as a whole, never shortened:
/// a further label may name a person, an organization, or a machine. So is
/// one that may be an address, an ID, or a secret. It decides what is
/// logged, never what a browser may open.
pub fn public_host(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let Some(Host::Domain(name)) = url.host() else {
        return None;
    };
    let name = name.strip_suffix('.').unwrap_or(name);
    let (site, end) = name.strip_prefix("www.").unwrap_or(name).split_once('.')?;
    let public = (2..=63).contains(&end.len())
        && end.bytes().all(|b| b.is_ascii_lowercase())
        && !INTERNAL_ENDS.contains(&end);
    let plain = (1..MIN_HANDLE).contains(&site.len())
        && !site.starts_with('-')
        && !site.ends_with('-')
        && site
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && site.bytes().filter(u8::is_ascii_digit).count() <= MAX_HOST_DIGITS;
    (public && plain && !risk::text_sensitive(name)).then(|| name.to_owned())
}

/// Whether `word` may hold a bare host name or IP address, which
/// [`safe_service`] lets pass: a dot inside it, several colons, or
/// `localhost`. This also takes names such as `Node.js`: they lose only the
/// hint.
pub fn host(word: &str) -> bool {
    let dotted = word
        .split(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}'])
        .filter(|label| label.contains(char::is_alphanumeric))
        .count()
        > 1;
    dotted || word.matches(':').count() > 1 || word.to_ascii_lowercase().contains("localhost")
}
