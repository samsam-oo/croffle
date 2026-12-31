//! Browser destinations for the CLI prompts in `engine/crates/ai/src/ai/login.rs`.

use url::{Position, Url};

const CODEX: &str = "https://auth.openai.com/codex/device";
const CLAUDE_SHORT: &str = "https://claude.ai/oauth/authorize";
const CLAUDE_PAGES: [&str; 3] = [
    CLAUDE_SHORT,
    "https://claude.com/cai/oauth/authorize",
    "https://platform.claude.com/oauth/authorize",
];
const MANUAL_CALLBACK: &str = "https://platform.claude.com/oauth/code/callback";

/// The engine sends serialized URLs. Reject input the parser would repair
/// (including dot segments and empty credentials), and open only its result.
pub(super) fn page(input: &str) -> Option<Url> {
    if input.len() > 2048 {
        return None;
    }
    let url = Url::parse(input).ok()?;
    if url.as_str() != input || url.fragment().is_some() {
        return None;
    }
    if input == CODEX {
        return Some(url);
    }
    let endpoint = &url[..Position::AfterPath];
    let query = url.query()?;
    if !CLAUDE_PAGES.contains(&endpoint) {
        return None;
    }
    if endpoint == CLAUDE_SHORT
        && (16..=256).contains(&query.len())
        && query
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Some(url);
    }
    manual_sign_in(&url, query).then_some(url)
}

fn manual_sign_in(url: &Url, query: &str) -> bool {
    // query_pairs tolerates broken percent escapes. Check before decoding,
    // then count decoded keys so an encoded duplicate cannot slip through.
    let mut bytes = query.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%'
            && !(bytes.next().is_some_and(|b| b.is_ascii_hexdigit())
                && bytes.next().is_some_and(|b| b.is_ascii_hexdigit()))
        {
            return false;
        }
    }
    let mut callbacks = url
        .query_pairs()
        .filter(|(key, _)| key == "redirect_uri")
        .map(|(_, value)| value);
    callbacks.next().as_deref() == Some(MANUAL_CALLBACK) && callbacks.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REDIRECT: &str =
        "redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback";

    #[test]
    fn opens_the_device_page_and_both_claude_prompts_unchanged() {
        let device = "https://auth.openai.com/codex/device";
        assert_eq!(page(device).expect("device page").as_str(), device);
        for handle in ["a_bc-01234567890".to_owned(), "x".repeat(256)] {
            let short = format!("https://claude.ai/oauth/authorize?{handle}");
            assert_eq!(page(&short).expect("short prompt").as_str(), short);
        }
        for endpoint in [
            "https://claude.ai/oauth/authorize",
            "https://claude.com/cai/oauth/authorize",
            "https://platform.claude.com/oauth/authorize",
        ] {
            let manual = format!("{endpoint}?code=true&{REDIRECT}&state=s");
            assert_eq!(page(&manual).expect("manual prompt").as_str(), manual);
        }
    }

    #[test]
    fn refuses_other_destinations_and_repaired_urls() {
        for input in [
            "javascript:alert(1)",
            "http://auth.openai.com/codex/device",
            "https://auth.openai.com:443/codex/device",
            "https://@auth.openai.com/codex/device",
            "https://user:pass@auth.openai.com/codex/device",
            "https://auth.openai.com@example.com/codex/device",
            "https://auth.openai.com/codex/device?",
            "https://auth.openai.com/codex/device#",
            "https://auth.openai.com/codex/other/%2e%2e/device",
            "https://auth.openai.com/codex\\device",
            "https://auth.openai.com/codex/de\nvice",
            "https://claude.ai.example.com/oauth/authorize",
            "https://claude.ai:444/oauth/authorize",
            "https://user@claude.ai/oauth/authorize",
            "https://claude.ai/oauth/authorize/",
            "https://claude.ai/other/../oauth/authorize",
        ] {
            assert!(page(input).is_none());
            assert!(page(&format!("{input}?{REDIRECT}")).is_none());
        }
    }

    #[test]
    fn refuses_invalid_handles_and_missing_foreign_or_ambiguous_callbacks() {
        for query in [
            "",
            "abcdefghijklmno",
            &"a".repeat(257),
            "abcdefghijklmnop=",
            "abcdefghijklmnop&x",
            "abcdefghijklmnop#x",
            "client_id=c",
            "redirect_uri=http://localhost:5555/callback",
            "redirect_uri=https://evil.example/oauth/code/callback",
            "redirect_uri=https://user@platform.claude.com/oauth/code/callback",
            "redirect_uri=https://platform.claude.com/oauth/code/callback%23x",
            &format!("{REDIRECT}#{REDIRECT}"),
            &format!("{REDIRECT}&{REDIRECT}"),
            &format!("{REDIRECT}&redirect%5Furi=https://evil.example"),
            &format!("{REDIRECT}&state=%ZZ"),
            &format!("{REDIRECT}&state={}", "a".repeat(2048)),
        ] {
            assert!(page(&format!("{CLAUDE_SHORT}?{query}")).is_none());
        }
        for endpoint in &CLAUDE_PAGES[1..] {
            assert!(page(&format!("{endpoint}?abcdefghijklmnop")).is_none());
        }
    }
}
