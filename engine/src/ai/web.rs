//! Provider-native web operations are reports, not `croffle` actions. Neither
//! CLI waits for our approval before searching, so decide at launch and only
//! send the chat a safe description of what the CLI reports afterwards.

use std::sync::atomic::Ordering;

use crate::db::PgPool;
use serde::Serialize;

use super::catalog::invisible;
use super::{Piece, Turn, tools};
use crate::config::ApprovalMode;
use crate::{Fault, guard, risk, settings};

const MAX_QUERY: usize = 200;
const MAX_SOURCES: usize = 5;

/// Only called for a turn in the user's own chats, whether a message or
/// something of croffle's own started it, for the CLI prepared for the next
/// one or a compaction, and for a channel turn, which always answers a person.
/// A launch never inherits another attempt's permission.
pub(super) async fn enabled(
    pool: &PgPool,
    bot: i64,
    fallback: ApprovalMode,
) -> Result<bool, Fault> {
    Ok(settings::approvals(pool, bot, fallback).await?.computer == ApprovalMode::Auto)
}

impl<'a> Turn<'a> {
    /// A search may already have left the CLI even if its result never arrives.
    pub(super) fn web_started(&self) {
        self.acted.store(true, Ordering::Relaxed);
    }

    /// Consume the adapter's borrowed result iterator synchronously. Only
    /// the owned, sanitized report and the sender belong in the future.
    pub(super) fn web_step<'u, I: Iterator<Item = &'u str>>(
        &self,
        op: &str,
        query: Option<&str>,
        urls: I,
        failed: bool,
    ) -> impl Future<Output = Result<(), Fault>> + Send + use<'a, I> {
        self.web_started();
        self.meter.bill.tool();
        let base = match op {
            _ if !self.web => Err(Fault::Forbidden),
            "search" => Ok("/web search"),
            "read" => Ok("/web read"),
            _ => Err(Fault::Invalid),
        };
        let label = base.map(|base| label(base, query, urls));
        let tx = self.tx;
        async move {
            tx.send(Piece::Web {
                label: label?,
                failed,
            })
            .await
            .map_err(|_| Fault::Unavailable)
        }
    }
}

#[derive(Serialize)]
struct Detail<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    query: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sources: Vec<String>,
}

fn label<'u>(base: &str, query: Option<&str>, urls: impl Iterator<Item = &'u str>) -> String {
    let query = query.and_then(shown);
    let mut sources = Vec::new();
    for host in urls.filter_map(source) {
        if !sources.contains(&host) {
            sources.push(host);
            if sources.len() == MAX_SOURCES {
                break;
            }
        }
    }
    if query.is_some() || !sources.is_empty() {
        let fields = serde_json::to_string(&Detail { query, sources }).expect("web detail strings");
        let label = format!("{base} {fields}");
        if guard::check(&label).is_ok() {
            return label;
        }
    }
    base.to_owned()
}

/// Withhold the entire query rather than clipping or removing characters
/// that might disguise a credential, an address or a private path.
fn shown(query: &str) -> Option<&str> {
    if query.len() > MAX_QUERY || query.chars().any(invisible) {
        return None;
    }
    let query = query.trim();
    let safe = !query.is_empty()
        && !query.contains(['@', '/', '\\', ':'])
        && !query.split_whitespace().any(tools::mcp::services::host)
        && !risk::text_sensitive(query)
        && guard::check(query).is_ok();
    safe.then_some(query)
}

/// Unlike `/browser`, the URL has not already been checked or canonicalized.
/// Do not let the URL parser repair a missing authority or strip user info.
fn source(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || authority.is_empty()
        || authority.contains(['@', '%'])
        || raw.contains(|c: char| c == '\\' || c.is_whitespace() || invisible(c))
    {
        return None;
    }
    // The parser only needs the origin, not a potentially large result URL.
    let origin = &raw[..scheme.len() + "://".len() + authority.len()];
    let host = tools::browser::public_host(origin)?;
    guard::check(&host).ok()?;
    Some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_escape_the_query_and_keep_only_distinct_public_sites_in_order() {
        let urls = [
            "HTTPS://Example.com.:8080/path?q=opaque#part",
            "https://example.com/again",
            "http://www.example.org/",
            "https://docs.example.org/",
            "https://example.net/",
            "https://example.edu/",
            "https://example.io/",
            "https://example.dev/",
        ];
        assert_eq!(
            label("/web search", Some("  \"서울\" 날씨  "), urls.into_iter()),
            r#"/web search {"query":"\"서울\" 날씨","sources":["example.com","www.example.org","example.net","example.edu","example.io"]}"#
        );
    }

    #[test]
    fn a_hidden_query_never_hides_a_safe_source_or_leaves_a_fragment() {
        let query = "한".repeat(MAX_QUERY / 3);
        assert_eq!(shown(&format!("{query}ab")).map(str::len), Some(MAX_QUERY));
        for unsafe_query in [
            "   ",
            &format!("{query}한"),
            &format!("check ghp_{}", "Ab1".repeat(14)),
            "password=short",
            "hello\nworld",
            "hello\u{2028}world",
            "hello\u{202e}world",
            "hello\u{200b}world",
            "person@example.com",
            "https://example.com/private",
            "example.com/login",
            "site.example.com",
            "site。example。com",
            "localhost",
            "[2001:db8::1]",
            "192.0.2.5",
        ] {
            assert_eq!(
                label(
                    "/web search",
                    Some(unsafe_query),
                    ["https://example.com"].into_iter(),
                ),
                r#"/web search {"sources":["example.com"]}"#
            );
        }
    }

    #[test]
    fn a_read_without_a_safe_site_has_only_the_operation_name() {
        let urls = [
            "example.com",
            "//example.com",
            "https:///example.com",
            "ftp://example.com/",
            "https://user:pass@example.com/",
            "https://@example.com/",
            "https://user%40example.com/",
            "https://example.com\\@example.org/",
            "https://exa\n mple.com/",
            "https://exam\u{200b}ple.com/",
            "https://192.0.2.1/",
            "http://[::1]/",
            "https://server.local/",
            "https://private.internal/",
            "https://secret.com/",
            "https://longopaqueidentifier.com/",
            "https://-bad.com/",
            "https://bad-.com/",
        ];
        assert_eq!(label("/web read", None, urls.into_iter()), "/web read");
    }
}
