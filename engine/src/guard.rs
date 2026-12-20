//! Secrets boundary: credential-shaped text never reaches the database, the
//! event log, or a log line.
//!
//! [`check`] refuses text that carries a recognizable credential:
//!
//! - vendor key and token formats: OpenAI and Anthropic `sk-` keys and
//!   OAuth tokens, Stripe `sk_`/`rk_` keys, GitHub `ghp_`, `gho_`, `ghu_`,
//!   `ghs_`, `ghr_`, and `github_pat_` tokens, GitLab `glpat-`, Slack
//!   `xox?-` and `xapp-`, Google `AIza` keys and `ya29.` tokens, npm, PyPI,
//!   and Hugging Face tokens, AWS `AKIA`/`ASIA` key IDs, Telegram bot tokens,
//!   Discord bot tokens, JWTs (two `eyJ` segments), and the per-run helper
//!   credential (`croffle_run_` and 64 hex digits);
//! - PEM private key blocks;
//! - `Bearer` values and `Authorization` header values;
//! - URLs with a password in their user info, and URLs or links whose query
//!   or fragment carries a sign-in or secret parameter (OAuth `code`,
//!   `code_challenge`, `access_token`, `client_secret`, signed-URL `sig`,
//!   `key`, croffle `#pair=` links, ...);
//! - assignments and JSON fields that give a secret-named key (`password`,
//!   `secret`, `token`, `api_key`, `access_key`, `private_key`, ...) a
//!   literal value, the shape of CLI `auth.json` and credential files and of
//!   `.env` lines;
//! - links to OAuth sign-in and code pages (`/oauth/authorize`,
//!   `/oauth/code/callback`) whose query carries any value, keyed or bare;
//! - sign-in codes after "device code", "user code", "one-time code", and
//!   similar labels, also past a short parenthesized note and a line break.
//!
//! A value counts only when it looks real: at least eight characters, not a
//! placeholder (`<...>`, `$VAR`, `example`, `xxxx`, `redacted`, ...), and
//! for assignments not bare words or numbers. Ordinary prose, code that
//! names a credential without a literal value, hashes, UUIDs, and opaque IDs
//! pass: there is deliberately no generic "random-looking string" rule. The
//! risk classifier in [`crate::risk`] still asks for approval on sensitive
//! but not credential-shaped text, as before.
//!
//! [`Stream`] applies the same check to text that arrives in pieces, so a
//! credential split across deltas is never released in part.
//!
//! # Limitations
//!
//! This recognizes credentials by shape. Short, numeric, encoded,
//! obfuscated, or split-by-whitespace secrets, credentials in formats it
//! does not know, and secrets described in prose pass. A hit refuses or
//! withholds the whole text; nothing is redacted in place and nothing is
//! cached, logged, or kept.

use crate::Fault;

/// Stored instead of untrusted text that carries a credential.
pub const WITHHELD: &str = "[withheld: credential-shaped text]";

/// Already released text kept by [`Stream`] so a key and its value that
/// arrive in different deltas are still seen together.
const CONTEXT_BYTES: usize = 256;
/// Shortest value treated as a real credential.
const MIN_VALUE: usize = 8;
/// Most bytes after a key, scheme, or label searched for its value.
const MAX_SCAN: usize = 4096;

/// Vendor token prefixes and the shortest body each needs.
const PREFIXES: [(&str, usize); 26] = [
    ("croffle_run_", 64),
    ("sk-", 20),
    ("sk_live_", 16),
    ("sk_test_", 16),
    ("rk_live_", 16),
    ("rk_test_", 16),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 30),
    ("glpat-", 20),
    ("xoxa-", 10),
    ("xoxb-", 10),
    ("xoxe-", 10),
    ("xoxp-", 10),
    ("xoxr-", 10),
    ("xoxs-", 10),
    ("xapp-", 10),
    ("AIza", 30),
    ("ya29.", 20),
    ("npm_", 30),
    ("pypi-", 30),
    ("hf_", 30),
    ("dop_v1_", 30),
];

/// Key names, without `_`, `-`, and `.` and in lower case, whose ending
/// marks a secret.
const SECRET_NAMES: [&str; 15] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "apikey",
    "accesskey",
    "privatekey",
    "secretkey",
    "sessionkey",
    "signingkey",
    "authkey",
    "credential",
    "credentials",
    "authorization",
];

/// Query and fragment parameters, normalized like [`SECRET_NAMES`], that
/// carry sign-in or secret values.
const SECRET_PARAMS: [&str; 17] = [
    "code",
    "codechallenge",
    "codeverifier",
    "usercode",
    "devicecode",
    "pair",
    "sig",
    "signature",
    "auth",
    "jwt",
    "otp",
    "key",
    "pass",
    "xamzsignature",
    "xamzcredential",
    "xgoogsignature",
    "xgoogcredential",
];

/// Labels a sign-in code follows.
const CODE_LABELS: [&str; 8] = [
    "one-time code",
    "device code",
    "user code",
    "verification code",
    "login code",
    "sign-in code",
    "authorization code",
    "pairing code",
];

/// Path endings of OAuth sign-in and code pages; any value in their query
/// belongs to one sign-in (Claude Code's short link carries a bare opaque
/// handle, not a `key=value` pair).
const SIGN_IN_PATHS: [&str; 2] = ["/oauth/authorize", "/oauth/code/callback"];

/// Longest note, such as "(expires in 15 minutes)", skipped between a code
/// label and its code.
const MAX_NOTE: usize = 64;

/// Authorization schemes followed by the credential itself.
const SCHEMES: [&str; 5] = ["bearer", "basic", "token", "digest", "negotiate"];

/// Refuses text that carries a recognizable credential with
/// [`Fault::Invalid`]. The text is never logged or kept.
pub fn check(text: &str) -> Result<(), Fault> {
    if credential(text) {
        Err(Fault::Invalid)
    } else {
        Ok(())
    }
}

/// `text` unchanged when [`check`] passes, else [`WITHHELD`]: for untrusted
/// text that must still be recorded, such as node output or channel
/// messages. Call it before any truncation, which can cut a credential past
/// recognition.
pub fn withhold(text: String) -> String {
    if credential(&text) {
        WITHHELD.to_owned()
    } else {
        text
    }
}

/// Guards text that arrives in pieces, such as AI output deltas.
///
/// [`Stream::push`] releases the checked text up to the last whitespace and
/// holds the unfinished word back, so a credential (which never contains
/// whitespace) is never released in part. Each check also covers the last
/// released bytes, so a key or `Bearer` released earlier and its value
/// released later are seen together. All released pieces concatenated equal
/// the input. After a refusal every call is refused.
#[derive(Default)]
pub struct Stream {
    /// Checked context, then the held text from `start`.
    buf: String,
    start: usize,
    failed: bool,
}

impl Stream {
    /// Adds `delta` and returns the newly releasable text, possibly empty.
    /// `Invalid` when the text carries a credential: stop, release nothing
    /// more.
    pub fn push(&mut self, delta: &str) -> Result<String, Fault> {
        if self.failed {
            return Err(Fault::Invalid);
        }
        let from = self.buf.len();
        self.buf.push_str(delta);
        let Some((at, space)) = self.buf[from..]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
        else {
            return Ok(String::new());
        };
        self.release(from + at + space.len_utf8())
    }

    /// Checks and returns the held rest at the end of the stream.
    pub fn finish(mut self) -> Result<String, Fault> {
        if self.failed {
            return Err(Fault::Invalid);
        }
        let end = self.buf.len();
        self.release(end)
    }

    fn release(&mut self, cut: usize) -> Result<String, Fault> {
        if credential(&self.buf[..cut]) {
            self.failed = true;
            self.buf = String::new();
            return Err(Fault::Invalid);
        }
        let released = self.buf[self.start..cut].to_owned();
        // Keep at most CONTEXT_BYTES of released text, starting at
        // whitespace so no word is cut into a new shape.
        let floor = self
            .buf
            .floor_char_boundary(cut.saturating_sub(CONTEXT_BYTES));
        let keep = if floor == 0 {
            0
        } else {
            self.buf[floor..cut]
                .find(char::is_whitespace)
                .map_or(cut, |at| floor + at)
        };
        self.buf.drain(..keep);
        self.start = cut - keep;
        Ok(released)
    }
}

fn credential(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    private_key(text)
        || tokens(text)
        || links(text)
        || assignments(text, &lower)
        || bearer(text, &lower)
        || codes(text, &lower)
}

fn private_key(text: &str) -> bool {
    text.match_indices("-----BEGIN").any(|(at, _)| {
        text[at..]
            .lines()
            .next()
            .is_some_and(|line| line.contains("PRIVATE KEY"))
    })
}

/// Vendor tokens, JWTs, and Discord and Telegram bot tokens.
fn tokens(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .map(|run| run.trim_matches('.'))
        .any(|run| vendor(run) || jwt(run) || discord(run))
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':')))
            .any(telegram)
}

fn vendor(run: &str) -> bool {
    if let Some(id) = run
        .strip_prefix("AKIA")
        .or_else(|| run.strip_prefix("ASIA"))
    {
        return id.len() == 16
            && id
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    }
    PREFIXES.iter().any(|(prefix, min)| {
        run.strip_prefix(prefix).is_some_and(|body| {
            body.len() >= *min
                && literal(body)
                && body.bytes().any(|b| b.is_ascii_digit())
                && body.bytes().any(|b| b.is_ascii_alphabetic())
        })
    })
}

fn base64url(part: &str) -> bool {
    part.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn jwt(run: &str) -> bool {
    let mut parts = run.split('.');
    jwt_segment(parts.next()) && jwt_segment(parts.next()) && parts.next().is_some()
}

/// A JWT header or payload: base64url JSON starting with `{"`.
fn jwt_segment(part: Option<&str>) -> bool {
    part.is_some_and(|part| part.starts_with("eyJ") && part.len() >= 10 && base64url(part))
}

fn discord(run: &str) -> bool {
    let mut parts = run.split('.');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(id), Some(stamp), Some(mac), None) => {
            (23..=28).contains(&id.len())
                && id.starts_with(['M', 'N', 'O'])
                && stamp.len() == 6
                && mac.len() >= 27
                && [id, stamp, mac].iter().all(|part| base64url(part))
        }
        _ => false,
    }
}

fn telegram(run: &str) -> bool {
    run.split_once(':').is_some_and(|(bot, secret)| {
        (6..=12).contains(&bot.len())
            && bot.bytes().all(|b| b.is_ascii_digit())
            && secret.len() == 35
            && base64url(secret)
    })
}

/// URL passwords and secret query or fragment parameters.
fn links(text: &str) -> bool {
    text.split(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']')
    })
    .any(|word| {
        let password = word.split_once("://").is_some_and(|(_, rest)| {
            rest.split(['/', '?', '#'])
                .next()
                .and_then(|authority| authority.rsplit_once('@'))
                .and_then(|(user, _)| user.split_once(':'))
                .is_some_and(|(_, password)| literal(password))
        });
        password
            || sign_in(word)
            || word.find(['?', '#']).is_some_and(|at| {
                word[at + 1..].split(['&', ';', '?', '#']).any(|pair| {
                    pair.split_once('=').is_some_and(|(key, value)| {
                        let key = normalized(key);
                        (SECRET_PARAMS.contains(&key.as_str()) || secret_name(&key))
                            && literal(value)
                    })
                })
            })
    })
}

/// A link to a sign-in page whose query carries any literal value, with or
/// without a key.
fn sign_in(word: &str) -> bool {
    let Some((page, query)) = word.split_once('?') else {
        return false;
    };
    let page = page.to_ascii_lowercase();
    page.contains("://")
        && SIGN_IN_PATHS.iter().any(|path| page.ends_with(path))
        && query
            .split(['&', ';', '#'])
            .map(|pair| pair.split_once('=').map_or(pair, |(_, value)| value))
            .any(literal)
}

/// `name = value`, `name: value`, and `"name": "value"` with a secret name
/// and a literal value, including `Authorization: <scheme> <value>`.
fn assignments(text: &str, lower: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.iter().enumerate().any(|(at, &b)| {
        if !matches!(b, b'=' | b':') {
            return false;
        }
        let before = at.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(at + 1).copied();
        // `::` paths, `==`, `!=`, `<=`, `>=`, `=>` are not assignments.
        if before.is_some_and(|c| b"=:!<>".contains(&c))
            || after.is_some_and(|c| c == b':' || (b == b'=' && matches!(c, b'=' | b'>')))
        {
            return false;
        }
        let name = name_before(&text[..at]);
        let key = normalized(name);
        if !secret_name(&key) {
            return false;
        }
        let mut rest = &text[at + 1..];
        if b == b':' {
            rest = rest.strip_prefix('=').unwrap_or(rest);
        }
        let rest = rest.trim_start_matches([' ', '\t']);
        let offset = text.len() - rest.len();
        let rest = window(rest);
        if let Some(quote) = rest
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\'' | '`'))
        {
            let inner = &rest[1..];
            return inner.find(quote).is_some_and(|end| {
                let value = &inner[..end];
                !value.contains(char::is_whitespace)
                    && literal(value)
                    && !value.bytes().all(|c| c.is_ascii_digit())
                    && (value.len() >= 16 || value.bytes().any(|c| c.is_ascii_digit()))
            });
        }
        let value = bare(rest);
        if key == "authorization" {
            let scheme = &lower[offset..offset + value.len()];
            if SCHEMES.contains(&scheme) {
                return literal(bare(rest[value.len()..].trim_start_matches([' ', '\t'])));
            }
        }
        !rest[value.len()..].starts_with('(')
            && literal(value)
            && value.bytes().any(|c| c.is_ascii_digit())
            && value.bytes().any(|c| c.is_ascii_alphabetic())
    })
}

/// The key name just before a `=` or `:`, past spaces and a closing quote.
fn name_before(text: &str) -> &str {
    let text = text.trim_end_matches([' ', '\t']);
    let text = text.strip_suffix(['"', '\'', '`']).unwrap_or(text);
    let start = text
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .map_or(0, |at| at + 1);
    &text[start..]
}

/// An unquoted value: up to whitespace, a quote, or a delimiter.
fn bare(text: &str) -> &str {
    let end = text
        .find(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'
                )
        })
        .unwrap_or(text.len());
    &text[..end]
}

/// `Bearer <token>` anywhere, for example in a quoted header or an error.
fn bearer(text: &str, lower: &str) -> bool {
    lower.match_indices("bearer").any(|(at, word)| {
        let starts_word = lower[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        let rest = window(&text[at + word.len()..]);
        let value = rest.trim_start_matches([' ', '\t']);
        let value = &value[..value
            .find(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=' | '~'))
            })
            .unwrap_or(value.len())];
        starts_word
            && rest.starts_with([' ', '\t'])
            && value.len() >= 16
            && literal(value)
            && value.bytes().any(|c| c.is_ascii_digit())
    })
}

/// A sign-in code after a label such as "device code: ABCD-1234".
fn codes(text: &str, lower: &str) -> bool {
    CODE_LABELS.iter().any(|label| {
        lower.match_indices(label).any(|(at, _)| {
            let rest = window(&text[at + label.len()..]).trim_start_matches([' ', '\t', ':', '=']);
            // A short note such as "(expires in 15 minutes)", then the code,
            // possibly on the next line.
            let rest = rest
                .strip_prefix('(')
                .and_then(|note| note.split_once(')'))
                .filter(|(note, _)| note.len() <= MAX_NOTE)
                .map_or(rest, |(_, after)| after)
                .trim_start_matches([' ', '\t', '\r', '\n', ':', '=']);
            let rest = rest
                .strip_prefix("is ")
                .unwrap_or(rest)
                .trim_start_matches([' ', '\t', '"', '\'', '`']);
            let code = &rest[..rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(rest.len())];
            (6..=32).contains(&code.len())
                && code
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
                && code.bytes().any(|c| c.is_ascii_digit() || c == b'-')
                && !code.starts_with('-')
        })
    })
}

/// The start of `text` a value is looked for in, so repeated keys cannot
/// make a check quadratic. Longer values are not treated as credentials.
fn window(text: &str) -> &str {
    &text[..text.floor_char_boundary(MAX_SCAN)]
}

/// Lower case without `_`, `-`, and `.`.
fn normalized(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '_' | '-' | '.'))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn secret_name(key: &str) -> bool {
    SECRET_NAMES.iter().any(|name| key.ends_with(name))
}

/// A value long enough to be a credential and not a placeholder.
fn literal(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    value.len() >= MIN_VALUE
        && !value.starts_with(['$', '%', '<', '{', '*'])
        && !value.bytes().all(|b| b == value.as_bytes()[0])
        && ![
            "example",
            "placeholder",
            "redacted",
            "withheld",
            "your",
            "xxxx",
            "...",
            "changeme",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Constructed fakes, never real values, built at run time so no
    /// credential-shaped literal sits in the source.
    fn fakes() -> Vec<String> {
        let mixed = "Ab1".repeat(14);
        let hex = "0123456789abcdef".repeat(4);
        vec![
            format!("sk-{}-{mixed}", "proj"),
            format!("error: invalid x-api-key sk-{}-{mixed}", "ant-api03"),
            format!("{}_{mixed}", "ghp"),
            format!("{}{}", "github_pat_", mixed),
            format!("{}-1234567890-{mixed}", "xoxb"),
            format!("{}{}", "AKIA", "ABCDEFGH23456789"),
            format!("{}{mixed}", "AIza"),
            format!("{}.{mixed}", "ya29"),
            format!(
                "{}.{}.{}",
                "eyJ".to_owned() + &"a".repeat(12),
                "eyJ".to_owned() + &"b".repeat(12),
                "c".repeat(12)
            ),
            format!(
                "{}.{}.{}",
                "M".to_owned() + &"a1".repeat(12),
                "Gh7Kx2",
                "z9".repeat(14)
            ),
            format!("{}:{}", "123456789", "A1b".repeat(11) + "c2"),
            format!("-----BEGIN RSA PRIVATE {}-----\nMIIE", "KEY"),
            format!("Authorization: Bearer {mixed}"),
            format!("curl -H 'authorization: bearer {hex}'"),
            format!("Authorization: Basic {}", "dXNlcjpwYXNzd29yZA=="),
            format!("https://user:{}@example.org/repo", "s3cr3tpw9"),
            format!("open https://claude.ai/oauth/authorize?code=true&code_challenge={mixed}"),
            format!("https://engine.example.com/#pair={hex}"),
            format!("CROFFLE_RUN={}_{hex}", "croffle_run"),
            format!("https://cdn.example.org/f?X-Amz-Signature={hex}"),
            format!("{{\"refresh_token\": \"{mixed}\"}}"),
            format!("{{\"accessToken\":\"{}\"}}", "abcdefghij".repeat(2)),
            format!("OPENAI_API_KEY={mixed}"),
            format!("export GITHUB_TOKEN={}", "a1b2c3d4e5"),
            format!("password: {}", "hunter22x"),
            format!("client_secret := \"{}\"", "a1b2c3d4"),
            format!("Enter the device code: {}", "WDJB-MJHT"),
            format!("your one-time code is {}", "8F3K2Q"),
            format!(
                "visit:\nhttps://claude.ai/oauth/authorize?{}",
                "Ab9_-".repeat(9)
            ),
            format!(
                "https://claude.com/cai/oauth/authorize?client_id={}&state=s",
                "Ab9_-".repeat(4)
            ),
            format!(
                "2. Enter this one-time code (expires in 15 minutes)\n   {}",
                "WXYZ-98765"
            ),
        ]
    }

    #[test]
    fn credentials_are_refused() {
        for text in fakes() {
            assert_eq!(check(&text), Err(Fault::Invalid), "{text:?}");
            assert_eq!(withhold(text.clone()), WITHHELD, "{text:?}");
        }
    }

    #[test]
    fn ordinary_text_passes() {
        let hex = "0123456789abcdef".repeat(4);
        let passing = [
            "hello, how are you?".to_owned(),
            "the token expired, please sign in again".to_owned(),
            "password: required".to_owned(),
            "Authorization: Basic abc".to_owned(),
            "/say slack the password is hunter".to_owned(),
            "/say telegram API_KEY=abc".to_owned(),
            "use https://user:pass@example.com/repo".to_owned(),
            "/say slack echo $DEPLOY_KEY".to_owned(),
            "/run cat ~/.ssh/id_ed25519".to_owned(),
            format!("sha256 {hex}"),
            format!("commit {}", &hex[..40]),
            "id 123e4567-e89b-12d3-a456-426614174000".to_owned(),
            "codex:12".to_owned(),
            "build Ab1Ab1Ab1Ab1Ab1Ab1Ab1Ab1Ab1 done".to_owned(),
            "let token = request.token();".to_owned(),
            "api_key: Option<String>,".to_owned(),
            "fn check(token: &str) -> bool { token == other }".to_owned(),
            "\"max_tokens\": 4096, \"input_tokens\": 123456789".to_owned(),
            "tokenizer: cl100k_base".to_owned(),
            "\"password_hash\": \"$argon2id$v=19$m=65536\"".to_owned(),
            "API_KEY=<your-key-here>".to_owned(),
            "OPENAI_API_KEY=sk-example-key-1234567890".to_owned(),
            "the device code flow and the user code-path".to_owned(),
            "sign in at https://claude.ai/oauth/authorize when asked".to_owned(),
            "https://auth.openai.com/codex/device".to_owned(),
            "the one-time code (shown once)\nis not stored".to_owned(),
            "https://github.com/org/repo/issues?state=open&q=is%3Aopen".to_owned(),
            "https://engine.example.com/#pair=<PAIRING_TOKEN>".to_owned(),
            "risk-assessment-2024-report-v12345 sklearn".to_owned(),
            "the bearer of bad news".to_owned(),
            format!("-----BEGIN {} KEY-----", "PUBLIC"),
        ];
        for text in passing {
            assert_eq!(check(&text), Ok(()), "{text:?}");
            assert_eq!(withhold(text.clone()), text);
        }
    }

    fn stream(pieces: &[&str]) -> Result<String, Fault> {
        let mut guard = Stream::default();
        let mut out = String::new();
        for piece in pieces {
            out.push_str(&guard.push(piece)?);
        }
        out.push_str(&guard.finish()?);
        Ok(out)
    }

    #[test]
    fn stream_releases_everything_in_order() {
        let text = "one two  three\nfour é five ".repeat(40) + "tail";
        let pieces: Vec<&str> = text
            .char_indices()
            .step_by(3)
            .zip(
                text.char_indices()
                    .step_by(3)
                    .skip(1)
                    .map(|(at, _)| at)
                    .chain([text.len()]),
            )
            .map(|((start, _), end)| &text[start..end])
            .collect();
        assert_eq!(stream(&pieces), Ok(text.clone()));
        assert_eq!(stream(&[&text]), Ok(text.clone()));
        assert_eq!(stream(&[]), Ok(String::new()));
    }

    #[test]
    fn stream_holds_split_credentials_back() {
        let key = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
        let (head, tail) = key.split_at(10);
        let mut guard = Stream::default();
        assert_eq!(guard.push("here: ").as_deref(), Ok("here: "));
        assert_eq!(guard.push(head).as_deref(), Ok(""));
        assert_eq!(guard.push(tail).as_deref(), Ok(""));
        assert_eq!(guard.push(" more"), Err(Fault::Invalid));
        assert_eq!(guard.push("ok "), Err(Fault::Invalid));
        assert_eq!(guard.finish(), Err(Fault::Invalid));

        let mut guard = Stream::default();
        guard.push(head).expect("held");
        assert_eq!(guard.push(tail).as_deref(), Ok(""));
        assert_eq!(guard.finish(), Err(Fault::Invalid));
    }

    #[test]
    fn stream_sees_keys_released_earlier() {
        let mixed = "Ab1".repeat(8);
        let filler = "word ".repeat(30);
        let header = ["Authorization: Bearer ", &filler, &mixed, " "].concat();
        assert_eq!(
            stream(&["Authorization: Bearer ", &mixed, " "]),
            Err(Fault::Invalid)
        );
        assert_eq!(
            stream(&["{\"refresh_token\": ", "\"", &mixed, "\"}"]),
            Err(Fault::Invalid)
        );
        assert_eq!(
            stream(&["Enter the device code: ", "WDJB-", "MJHT\n"]),
            Err(Fault::Invalid)
        );
        // A scheme followed by ordinary words is not a credential.
        assert_eq!(check(&header), Ok(()));
        let pieces: Vec<&str> = header.split_inclusive(' ').collect();
        assert_eq!(stream(&pieces), Ok(header.clone()));
    }
}
