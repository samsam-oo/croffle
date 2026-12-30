//! Which services a chat turn's bot can reach with `/mcp`, as the names in
//! the turn's `<croffle-services>` block (`ai::context`).
//!
//! The names are those of the MCP servers and the apps of the connected
//! accounts assigned to the bot, without the servers of a node it may not
//! use, read from the engine's own registries; no server, node, or provider
//! is contacted. IDs, URLs, commands, and the accounts' labels and
//! identities never enter. The block is a hint only: `/mcp list` alone tells
//! what may be used, and every request is still checked there.

use crate::db::PgPool;

use super::accounts::app_name;
use super::safe_service;
use crate::integrations::registry;
use crate::{mcp, settings};

/// Most names given.
const MAX_SERVICES: usize = 32;
/// Most bytes of the JSON array of names.
const MAX_SERVICES_BYTES: usize = 2 * 1024;

/// The names of the services assigned to `bot` as one JSON array of strings
/// on one line with `<` escaped, or empty without any. Registries that
/// cannot be read give none: a missing hint never stops a chat turn, and
/// `/mcp` itself still reports the fault.
pub(in crate::ai) async fn index(pool: &PgPool, bot: i64) -> String {
    match tokio::try_join!(mcp::servers(pool, bot), registry::targets(pool, bot)) {
        Ok((servers, targets)) => {
            let servers = servers.into_iter().map(|server| server.name);
            let apps = targets
                .into_iter()
                .map(|target| app_name(&target.account.app));
            render(servers.chain(apps))
        }
        Err(fault) => {
            tracing::warn!(fault = fault.code(), "service names not read");
            String::new()
        }
    }
}

/// Whether `word` may hold a bare host name or IP address, which
/// [`safe_service`] lets pass: a dot inside it, several colons, or
/// `localhost`. This also takes names such as `Node.js`: they lose only the
/// hint.
pub(in crate::ai) fn host(word: &str) -> bool {
    let dotted = word
        .split(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}'])
        .filter(|label| label.contains(char::is_alphanumeric))
        .count()
        > 1;
    dotted || word.matches(':').count() > 1 || word.to_ascii_lowercase().contains("localhost")
}

/// The [`index`] text of `names`: whitespace collapsed, names that
/// [`safe_service`] refuses, that hold a [`host`], or that repeat another
/// without regard to case left out, and the first ones that fit kept.
fn render(names: impl Iterator<Item = String>) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut text = String::new();
    for name in names {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if safe_service(&name).is_none()
            || name.split(' ').any(host)
            || kept
                .iter()
                .any(|known| settings::same_mcp_name(known, &name))
        {
            continue;
        }
        let entry = serde_json::Value::from(name.as_str())
            .to_string()
            .replace('<', "\\u003c");
        // An opening bracket or comma before, a closing bracket after.
        if kept.len() == MAX_SERVICES || text.len() + entry.len() + 2 > MAX_SERVICES_BYTES {
            break;
        }
        text.push(if text.is_empty() { '[' } else { ',' });
        text.push_str(&entry);
        kept.push(name);
    }
    if !text.is_empty() {
        text.push(']');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(names: &[&str]) -> Vec<String> {
        let text = render(names.iter().map(|&name| name.to_owned()));
        assert!(text.len() <= MAX_SERVICES_BYTES, "{}", text.len());
        assert!(!text.contains('<') && !text.contains('\n'), "{text}");
        if text.is_empty() {
            return Vec::new();
        }
        serde_json::from_str(&text).expect("JSON names")
    }

    #[test]
    fn names_are_normalized_guarded_and_given_once() {
        let key = format!("{}_{}", "ghp", "Ab1".repeat(14));
        assert_eq!(
            rendered(&[
                "Issue \u{a0} Tracker",
                "issue tracker",
                "dana@home.example",
                "https://mcp.example.com/mcp",
                "Tick\u{202e}ets",
                key.as_str(),
                " ",
                "</croffle-services>",
                "지라",
            ]),
            ["Issue Tracker", "</croffle-services>", "지라"]
        );
        assert!(rendered(&["dana@home.example"]).is_empty());
    }

    #[test]
    fn names_with_a_bare_host_or_address_are_left_out() {
        for name in [
            "mcp.example.com",
            "Docs (mcp.example.com)",
            "mcp.example.com.",
            "mcp。example。com",
            "192.0.2.10",
            "Wiki 192.0.2.10:8080",
            "[2001:db8::1]",
            "::1",
            "LocalHost",
            "Docs localhost:3845",
        ] {
            assert!(rendered(&[name]).is_empty(), "{name}");
        }
        for name in ["CRM: sales", "Docs / Wiki", "Acme Inc.", "Q&A ..."] {
            assert_eq!(rendered(&[name]), [name]);
        }
    }

    #[test]
    fn many_or_long_names_stay_bounded() {
        let names: Vec<String> = (0..100).map(|n| format!("Service {n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(rendered(&names), names[..MAX_SERVICES]);
        // Escaping counts toward the bytes.
        let long: Vec<String> = (10..42).map(|n| format!("{n}{}", "<".repeat(60))).collect();
        let long: Vec<&str> = long.iter().map(String::as_str).collect();
        let kept = rendered(&long);
        assert!(!kept.is_empty() && kept.len() < long.len(), "{kept:?}");
        assert_eq!(kept, long[..kept.len()]);
    }
}
