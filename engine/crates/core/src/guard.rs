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
//!   Discord bot tokens, Dashlane `dls_` service device keys,
//!   Composio project, organization, and user keys
//!   (`ak_`, `oak_`, `uak_`, at their exact lengths, also joined to other
//!   text by `_`, `-`, or `.`), JWTs (two `eyJ` segments), and the per-run
//!   helper credential (`croffle_run_` and 64 hex digits);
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
//!   similar labels, also past a short parenthesized note and a line break,
//!   except a one-time code a person passes on: 4 to 8 digits, also as
//!   `G-123456`, after "one-time code", "verification code", "login code",
//!   or "sign-in code". One with letters, and any after another label, may
//!   sign in a device or an app and stays refused.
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
//! credential split across deltas is never released in part. Where the text
//! pauses, such as at a tool call, [`Stream::pause`] lets go of the held last
//! word early only when it is plain prose that is neither a value nor the
//! start of a known token, and keeps checking it with what follows.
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

/// Prefixes of Composio project, organization, and user API keys and the
/// exact length of the random base64url body each has.
const COMPOSIO: [(&str, usize); 3] = [("ak_", 20), ("oak_", 20), ("uak_", 43)];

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

/// Program options, normalized like [`SECRET_NAMES`], that take a secret
/// besides those and [`SECRET_PARAMS`].
const SECRET_FLAGS: [&str; 3] = ["bearer", "pat", "pwd"];

/// Labels a sign-in code follows, and whether a [`numeric`] one passes there.
const CODE_LABELS: [(&str, bool); 8] = [
    ("one-time code", true),
    ("device code", false),
    ("user code", false),
    ("verification code", true),
    ("login code", true),
    ("sign-in code", true),
    ("authorization code", false),
    ("pairing code", false),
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

/// [`check`] for text that readers see decoded: also refuses a credential
/// that only a resolved backslash escape shows, such as `\u0042earer …` or
/// Markdown's `ghp\_…`.
pub fn check_shown(text: &str) -> Result<(), Fault> {
    check(text)?;
    if text.contains('\\') {
        check(&unescaped(text))?;
    }
    Ok(())
}

/// `text` with its `\uXXXX`, `\n`, `\r`, `\t`, and escaped punctuation
/// resolved; any other backslash stays.
fn unescaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('\\') {
        plain.push_str(before);
        let coded = after
            .strip_prefix('u')
            .and_then(|code| code.get(..4))
            .and_then(|code| u32::from_str_radix(code, 16).ok())
            .and_then(char::from_u32);
        let (character, taken) = match (coded, after.chars().next()) {
            (Some(character), _) => (character, 5),
            (None, Some('n')) => ('\n', 1),
            (None, Some('r')) => ('\r', 1),
            (None, Some('t')) => ('\t', 1),
            (None, Some(mark)) if mark.is_ascii_punctuation() => (mark, 1),
            _ => ('\\', 0),
        };
        plain.push(character);
        rest = &after[taken..];
    }
    plain.push_str(rest);
    plain
}

/// Refuses the arguments of a program that carry a secret with
/// [`Fault::Invalid`]. Beyond [`check`] of them all, in order, any value
/// counts, also a short one or a placeholder: after a secret option
/// (`--token x`, `--api-key=x`), assigned to a secret name (`API_KEY=x`,
/// `"password":"x"`, `X-Api-Key: x`), or as the password of a URL. Options
/// such as `--token-file` pass, and so does a secret option followed by
/// another option or nothing.
pub(crate) fn check_args(args: &[String]) -> Result<(), Fault> {
    let valued = args.iter().enumerate().any(|(index, arg)| {
        secret_value(arg)
            || (secret_flag(arg)
                && args
                    .get(index + 1)
                    .is_some_and(|next| !next.is_empty() && !next.starts_with('-')))
    });
    if valued {
        return Err(Fault::Invalid);
    }
    check(&args.join(" "))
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
/// released later are seen together. [`Stream::pause`] may release the
/// unfinished word early; it is still checked as part of the whole word
/// later. All released pieces concatenated equal the input. After a refusal
/// every call is refused.
#[derive(Default)]
pub struct Stream {
    /// Checked context, then the held word from `start`.
    buf: String,
    start: usize,
    /// End of the text returned so far: `start`, or the end of the held word
    /// when [`Stream::pause`] released it early.
    sent: usize,
    /// No text arrived since the last [`Stream::pause`].
    paused: bool,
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
        self.paused = false;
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

    /// Returns the held last word early where the text pauses, such as
    /// before a tool call, when it is clearly safe: plain prose (letters and
    /// digits of any script, emoji, and sentence punctuation) that, with the
    /// context before it, passes the check, cannot still grow into a known
    /// token format, and does not stand where a secret key's, scheme's,
    /// `Bearer`'s, or sign-in code label's value goes. Otherwise returns
    /// nothing and keeps holding it. The word stays held for checking
    /// together with what follows; only the released text moves on, so
    /// nothing is returned twice. A pause with no new text since the last
    /// one does nothing.
    pub fn pause(&mut self) -> String {
        if self.failed || self.paused {
            return String::new();
        }
        self.paused = true;
        let (context, word) = self.buf.split_at(self.start);
        if self.sent == self.buf.len()
            || !prose(word)
            || open_token(word)
            || value_expected(context)
            || credential(&self.buf)
        {
            return String::new();
        }
        let released = self.buf[self.sent..].to_owned();
        self.sent = self.buf.len();
        released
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
        let released = self.buf[self.sent..cut].to_owned();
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
        self.sent = self.start;
        Ok(released)
    }
}

/// Plain prose: letters and digits of any script, emoji, and sentence
/// punctuation, without the quotes, braces, and marks of keys, links, and
/// values, and not ending in an identifier joiner.
fn prose(word: &str) -> bool {
    !word.ends_with(['_', '-'])
        && word.chars().all(|c| {
            !c.is_ascii()
                || c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    '.' | ',' | '!' | '?' | ';' | '\'' | '(' | ')' | '_' | '-'
                )
        })
}

/// Whether the end of `word` may still grow into a vendor token, a JWT, or
/// a Discord or Telegram bot token, as [`tokens`] splits them.
fn open_token(word: &str) -> bool {
    let run = word
        .rsplit(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .next()
        .unwrap_or_default()
        .trim_start_matches('.');
    let id = run.split('.').next().unwrap_or_default();
    let bot = word
        .rsplit(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':')))
        .next()
        .unwrap_or_default();
    let grows = |prefix: &str| run.starts_with(prefix) || prefix.starts_with(run);
    let discord = id.starts_with(['M', 'N', 'O'])
        && base64url(id)
        && if run.contains('.') {
            (23..=28).contains(&id.len())
        } else {
            id.len() <= 28
        };
    (!run.is_empty()
        && (PREFIXES
            .iter()
            .map(|(prefix, _)| *prefix)
            .chain(["AKIA", "ASIA", "eyJ"])
            .any(grows)
            || open_joined(run)
            || discord))
        || (!bot.is_empty() && bot.len() <= 12 && bot.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a Composio or Dashlane key starts, or may still start, in `run`
/// or after a joiner in it.
fn open_joined(run: &str) -> bool {
    std::iter::once(run)
        .chain(
            run.match_indices(['_', '-', '.'])
                .map(|(at, _)| &run[at + 1..]),
        )
        .filter(|rest| !rest.is_empty())
        .any(|rest| {
            COMPOSIO
                .iter()
                .map(|(prefix, _)| *prefix)
                .chain(["dls_"])
                .any(|prefix| rest.starts_with(prefix) || prefix.starts_with(rest))
        })
}

/// Whether a word right after `context` is where the value of a secret key
/// (also past an authorization scheme), of `Bearer`, or of a sign-in code
/// label goes.
fn value_expected(context: &str) -> bool {
    let lower = context.to_ascii_lowercase();
    // Values follow on the same line, past spaces, tabs, quotes, and `=`.
    let line = context.rsplit('\n').next().unwrap_or_default();
    let line_lower = &lower[lower.len() - line.len()..];
    for (at, _) in line.rmatch_indices([':', '=']) {
        let gap = line[at + 1..].trim_matches([' ', '\t', '=', '"', '\'', '`']);
        if !gap.is_empty() && !SCHEMES.contains(&gap.to_ascii_lowercase().as_str()) {
            break;
        }
        if secret_name(&normalized(name_before(&line[..at]))) {
            return true;
        }
    }
    let head = line_lower.trim_end_matches([' ', '\t']);
    let bearer = head.len() < line_lower.len()
        && head.strip_suffix("bearer").is_some_and(|before| {
            before
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric())
        });
    bearer
        || CODE_LABELS.iter().any(|(label, _)| {
            lower.match_indices(label).any(|(at, _)| {
                let after = &context[at + label.len()..];
                let note = after.trim_start_matches([' ', '\t', ':', '=']);
                code_start(after).is_empty() || (note.starts_with('(') && !note.contains(')'))
            })
        })
}

fn credential(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    private_key(text)
        || tokens(text)
        || composio(text)
        || dashlane(text)
        || links(text)
        || assignments(text, &lower)
        || bearer(text, &lower)
        || codes(text, &lower)
}

fn private_key(text: &str) -> bool {
    text.lines().any(|line| {
        ["-----BEGIN", "-----END"].into_iter().any(|marker| {
            line.find(marker)
                .is_some_and(|at| line[at..].contains("PRIVATE KEY"))
        })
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

/// A Composio API key that no letter or digit directly touches; `_` and `-`
/// may, as in Markdown italics or a joined name, although they can also be
/// part of a key. A name of exactly this shape is refused as well.
fn composio(text: &str) -> bool {
    let touches = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_alphanumeric);
    COMPOSIO.iter().any(|(prefix, len)| {
        text.match_indices(prefix).any(|(at, _)| {
            let start = at + prefix.len();
            let end = start + len;
            !touches(text.as_bytes()[..at].last())
                && !touches(text.as_bytes().get(end))
                && text
                    .get(start..end)
                    .is_some_and(|body| base64url(body) && literal(body))
        })
    })
}

/// `dcli devices register` appends base64 JSON (including the master
/// password) to the device access key. Match its opening `{"` even inside
/// a label, without requiring digits or splitting base64 on `+` or `/`.
fn dashlane(text: &str) -> bool {
    text.match_indices("dls_").any(|(at, prefix)| {
        let rest = &text[at + prefix.len()..];
        let payload = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        // The first ten encoded characters cover only the JSON login key.
        payload.len() < rest.len() && payload.starts_with('_') && jwt_segment(payload.get(1..11))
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
    text.rsplit_once(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .map_or(text, |(_, name)| name)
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
    CODE_LABELS.iter().any(|&(label, passes)| {
        lower.match_indices(label).any(|(at, _)| {
            let rest = code_start(window(&text[at + label.len()..]));
            let code = &rest[..rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(rest.len())];
            (6..=32).contains(&code.len())
                && code
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
                && code.bytes().any(|c| c.is_ascii_digit() || c == b'-')
                && !code.starts_with('-')
                && !(passes && numeric(code))
        })
    })
}

/// Whether `code` is of the kind a site sends a person: 4 to 8 digits, with
/// or without Google's `G-`.
fn numeric(code: &str) -> bool {
    let digits = code.strip_prefix("G-").unwrap_or(code);
    (4..=8).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The text after a code label from where its code starts: past `:` or `=`,
/// a short note such as "(expires in 15 minutes)", a line break, "is", and
/// an opening quote.
fn code_start(rest: &str) -> &str {
    let rest = rest.trim_start_matches([' ', '\t', ':', '=']);
    let rest = rest
        .strip_prefix('(')
        .and_then(|note| note.split_once(')'))
        .filter(|(note, _)| note.len() <= MAX_NOTE)
        .map_or(rest, |(_, after)| after)
        .trim_start_matches([' ', '\t', '\r', '\n', ':', '=']);
    rest.strip_prefix("is ")
        .unwrap_or(rest)
        .trim_start_matches([' ', '\t', '"', '\'', '`'])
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

/// An option, such as `--api-key`, that takes a secret.
fn secret_flag(option: &str) -> bool {
    let name = option.trim_start_matches('-');
    if name.len() == option.len()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    let key = normalized(name);
    secret_name(&key)
        || SECRET_PARAMS.contains(&key.as_str())
        || SECRET_FLAGS.contains(&key.as_str())
}

/// Whether `arg` itself gives a secret option or name, or the user info of
/// a URL, any value.
fn secret_value(arg: &str) -> bool {
    let quote = |c: char| matches!(c, '"' | '\'' | '`');
    let assigned = arg.match_indices(['=', ':']).any(|(at, mark)| {
        let (before, after) = (&arg[..at], &arg[at + 1..]);
        let name = name_before(before);
        if !secret_name(&normalized(name)) && !secret_flag(before) {
            return false;
        }
        // `name==1.0` and `image/name:tag` are versions, not values.
        let assigns = if mark == "=" {
            !after.starts_with('=')
        } else {
            name.len() == before.len()
                || before.ends_with(quote)
                || after.starts_with(|c: char| c.is_whitespace() || quote(c))
        };
        let value = after.trim_start_matches(|c: char| c.is_whitespace() || quote(c));
        assigns && !value.is_empty() && !value.starts_with([',', '}'])
    });
    assigned
        || arg.match_indices("://").any(|(at, _)| {
            arg[at + 3..]
                .split(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace() || quote(c))
                .next()
                .and_then(|authority| authority.rsplit_once('@'))
                .and_then(|(user, _)| user.split_once(':'))
                .is_some_and(|(_, password)| !password.is_empty())
        })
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

    #[test]
    fn repeated_markers_keep_credential_checks_linear() {
        use std::time::{Duration, Instant};

        fn elapsed(text: &str) -> Duration {
            (0..3)
                .map(|_| {
                    let start = Instant::now();
                    assert_eq!(check(std::hint::black_box(text)), Ok(()));
                    start.elapsed()
                })
                .min()
                .expect("three measurements")
        }

        assert_eq!(check(&"a".repeat(1024 * 1024)), Ok(()));
        let small_time = elapsed(&"-----BEGIN".repeat(6_400));
        let large_time = elapsed(&"-----BEGIN".repeat(25_600));
        assert!(
            large_time <= small_time * 8 || large_time < Duration::from_millis(500),
            "{small_time:?} -> {large_time:?}"
        );
        assert_eq!(check("PRIVATE KEY -----BEGIN"), Ok(()));
        assert_eq!(check("-----BEGIN label PRIVATE KEY"), Err(Fault::Invalid));
        assert_eq!(check("-----BEGIN label\nPRIVATE KEY"), Ok(()));
        assert_eq!(check("PRIVATE KEY -----END"), Ok(()));
        assert_eq!(check("-----END label PRIVATE KEY"), Err(Fault::Invalid));
        assert_eq!(check("-----END label\nPRIVATE KEY"), Ok(()));
        assert_eq!(check(&"-----END".repeat(25_600)), Ok(()));
    }

    #[test]
    fn resolved_escapes_hide_no_credential() {
        for shown in [
            r"\u0042earer fake123456789012",
            r"api\_key = fake123456789012",
            r#"{\"token\":\"fake123456789012\"}"#,
        ] {
            assert_eq!(check(shown), Ok(()), "{shown}");
            assert_eq!(check_shown(shown), Err(Fault::Invalid), "{shown}");
        }
        for plain in [r"C:\new\u12", r"a \ b\", r"\한\u00e9 \ud800"] {
            assert_eq!(check_shown(plain), Ok(()), "{plain}");
        }
        assert_eq!(unescaped(r"\u00e9\_\n\한\"), "é_\n\\한\\");
    }

    #[test]
    fn program_arguments_never_give_a_secret_a_value() {
        let of = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            check_args(&args)
        };
        // Short values and placeholders count too; option and value are
        // built apart so no credential-shaped literal sits in the source.
        let value = "ab";
        for option in [
            "--token",
            "-token",
            "--api-key",
            "--API_KEY",
            "--github-token",
            "--client.secret",
            "--password",
            "--pass",
            "--pwd",
            "--pat",
            "--bearer",
            "--key",
        ] {
            assert_eq!(of(&["-y", option, value]), Err(Fault::Invalid), "{option}");
            let joined = format!("{option}={value}");
            assert_eq!(of(&[&joined]), Err(Fault::Invalid), "{joined}");
            for open in [&[option][..], &[option, ""], &[option, "--verbose"]] {
                assert_eq!(of(open), Ok(()), "{open:?}");
            }
        }
        for arg in [
            format!("API_KEY={value}"),
            format!("--env=GITHUB_TOKEN={value}"),
            format!("GITHUB_TOKEN=${{{value}}}"),
            format!("X-Api-Key: {value}"),
            format!("Authorization:{value}"),
            format!("{{\"apiKey\":\"{value}\"}}"),
            format!("Server=db;User=u;Password={value}"),
            format!("postgres://user:{value}@localhost/db"),
            format!("--db=postgres://user:{value}@localhost/db"),
            format!("https://mcp.example.com/?key={}", "a1b2c3d4e5"),
            format!("sk-{}-{}", "proj", "Ab1".repeat(14)),
        ] {
            assert_eq!(of(&["-y", &arg]), Err(Fault::Invalid), "{arg}");
        }
        // A value split from its name or scheme is still seen.
        let bearer = "Ab1".repeat(14);
        assert_eq!(
            of(&["--header", "Authorization:", "Bearer", &bearer]),
            Err(Fault::Invalid)
        );
        for args in [
            &[][..],
            &[
                "-y",
                "@modelcontextprotocol/server-filesystem",
                "/home/me/My Files",
            ],
            &["--token-file", "/run/secrets/token"],
            &["--max-tokens", "4096"],
            &["--from", "git-secret==1.2", "git-secret"],
            &["run", "-i", "--rm", "ghcr.io/example/get-token:latest"],
            &["--api-key=", "{\"token\":\"\"}"],
            &[
                "https://user@mcp.example.com/mcp",
                "http://127.0.0.1:3845/mcp",
            ],
            &["--port", "8080", "--name=key", "--sort", "key=asc"],
        ] {
            assert_eq!(of(args), Ok(()), "{args:?}");
        }
    }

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
            format!(
                "Team_dls_{}_eyJsb2dpbiI6Ii+/{}==",
                "abcdefab",
                "Ab".repeat(30)
            ),
            format!("{}-1234567890-{mixed}", "xoxb"),
            format!("{}{}", "AKIA", "ABCDEFGH23456789"),
            format!("{}{mixed}", "AIza"),
            format!("{}.{mixed}", "ya29"),
            format!("{}_{}", "ak", "Ab1_-".repeat(4)),
            format!("use {}_{}.Then retry", "ak", "aBcDe".repeat(4)),
            format!("{{\"key\":\"{}_{}\"}}", "oak", "Ab1_-".repeat(4)),
            format!("{}_{}", "uak", &mixed[..41]) + "-_",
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
            "export DASHLANE_SERVICE_DEVICE_KEYS=dls_[deviceAccessKey]_[payload]".to_owned(),
            "dls_device_configuration_settings".to_owned(),
            "dls_test_eyJ".to_owned(),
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
            // Composio prefixes: other lengths, longer words, opaque IDs,
            // and placeholders.
            "let ak_len = ak_from_env(); // oak_tree uak_".to_owned(),
            "ak_123e4567-e89b-12d3-a456-426614174000".to_owned(),
            format!("ak_{hex} break_{}", "a1b2c".repeat(4)),
            format!("ak_{} ak_{}", "Ab1".repeat(6), "Ab1".repeat(7)),
            format!("uak_{} peak_{}", "Ab1_-".repeat(4), "Ab1_-".repeat(4)),
            "set the Composio key to ak_your_Project_Key_001".to_owned(),
            "the bearer of bad news".to_owned(),
            format!("-----BEGIN {} KEY-----", "PUBLIC"),
        ];
        for text in passing {
            assert_eq!(check(&text), Ok(()), "{text:?}");
            assert_eq!(withhold(text.clone()), text);
        }
    }

    #[test]
    fn only_a_numeric_one_time_code_passes_after_its_label() {
        for label in [
            "one-time code",
            "verification code",
            "Login code",
            "sign-in code",
        ] {
            for code in ["1234", "123456", "12345678", "G-123456", "123 456"] {
                for text in [
                    format!("the {label} is {code}"),
                    format!("{label}: {code}."),
                    format!("{label} (expires soon)\n{code}"),
                ] {
                    assert_eq!(check(&text), Ok(()), "{text:?}");
                    let pieces: Vec<&str> = text.split_inclusive(['3', ' ']).collect();
                    assert_eq!(stream(&pieces), Ok(text.clone()));
                }
            }
            for code in [
                "8F3K2Q",
                "WDJB-MJHT",
                "12345A",
                "123456789",
                "G-123456789",
                "G-12345A",
                "1234-56789",
            ] {
                let text = format!("the {label} is {code}");
                assert_eq!(check(&text), Err(Fault::Invalid), "{text:?}");
                let (head, tail) = text.split_at(text.len() - 3);
                assert_eq!(stream(&[head, tail]), Err(Fault::Invalid), "{text:?}");
            }
        }
        for label in [
            "device code",
            "user code",
            "authorization code",
            "pairing code",
            "one-time device code",
        ] {
            for code in ["123456", "12345678", "G-123456"] {
                let text = format!("{label}: {code}");
                assert_eq!(check(&text), Err(Fault::Invalid), "{text:?}");
            }
        }
    }

    /// Composio keys in mixed case, without digits, in one case, and with
    /// letters only.
    fn composio_fakes() -> Vec<String> {
        vec![
            format!("{}_{}", "ak", "Ab1_-".repeat(4)),
            format!("{}_{}", "ak", "aBcDe".repeat(4)),
            format!("{}_{}", "ak", "a1b2c".repeat(4)),
            format!("{}_{}", "oak", "7Q2KX".repeat(4)),
            format!("{}_{}", "ak", "qwzkv".repeat(4)),
            format!("{}_{}", "uak", &"a1B2c".repeat(9)[..43]),
        ]
    }

    #[test]
    fn composio_keys_are_refused_however_they_are_joined() {
        for key in composio_fakes() {
            for (before, after) in [
                ("", ""),
                ("_", "_"),
                ("__", "__"),
                ("***", "***"),
                ("~~", "~~"),
                ("키", "입니다"),
                ("home-", "-old"),
                ("project_", "_backup"),
                ("cfg.", ".bak"),
                ("a/", "/b"),
                ("[", "](https://example.org)"),
                ("\"", "\\n"),
            ] {
                let text = format!("{before}{key}{after}");
                assert_eq!(check(&text), Err(Fault::Invalid), "{text:?}");
            }
            // Inside a longer word it is not a key of this format.
            assert_eq!(check(&format!("bre{key}")), Ok(()), "{key:?}");
            assert_eq!(check(&format!("{key}Z")), Ok(()), "{key:?}");
        }
    }

    #[test]
    fn stream_holds_joined_composio_keys_back() {
        for key in composio_fakes() {
            for (before, after) in [
                ("_", "_"),
                ("home-", "-old"),
                ("cfg.", ".bak"),
                ("키", "는"),
            ] {
                for (cut, _) in key.char_indices().skip(1) {
                    let mut guard = Stream::default();
                    // The joined text may be released before the key starts.
                    assert_eq!(guard.push(before).as_deref(), Ok(""));
                    guard.pause();
                    assert_eq!(guard.push(&key[..cut]).as_deref(), Ok(""));
                    assert_eq!(guard.pause(), "", "{before}{key} at {cut}");
                    assert_eq!(guard.push(&key[cut..]).as_deref(), Ok(""));
                    assert_eq!(guard.pause(), "", "{before}{key} at {cut}");
                    assert_eq!(guard.push(after).as_deref(), Ok(""));
                    assert_eq!(guard.pause(), "", "{before}{key}{after} at {cut}");
                    assert_eq!(guard.push(" "), Err(Fault::Invalid));
                }
            }
        }
    }

    #[test]
    fn multibyte_text_before_assignment_marks() {
        // Two-, three-, and four-byte characters right before `:` or `=`.
        for text in ["café: open", "관련: 완료", "\"관련\"=1", "\u{10400}: x"] {
            assert_eq!(check(text), Ok(()), "{text:?}");
        }
        // A secret key name right after a wider character is still the key.
        for wide in ["é", "관", "\u{10400}"] {
            let text = format!("{wide}password: {}", "hunter22x");
            assert_eq!(check(&text), Err(Fault::Invalid), "{text:?}");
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
    fn stream_passes_multibyte_prose_with_marks() {
        let text = "알림 설정 관련: 완료, 값=다음 단계\n".repeat(8);
        let pieces: Vec<&str> = text.split_inclusive(':').collect();
        assert_eq!(stream(&pieces), Ok(text.clone()));
        assert_eq!(
            stream(&["설정", "password: ", "hunter22x", " "]),
            Err(Fault::Invalid)
        );
    }

    #[test]
    fn pause_releases_safe_prose_once() {
        let mut guard = Stream::default();
        assert_eq!(
            guard
                .push("연결된 맥에서 😀 macOS 버전을 확인해 볼게.")
                .as_deref(),
            Ok("연결된 맥에서 😀 macOS 버전을 확인해 ")
        );
        assert_eq!(guard.pause(), "볼게.");
        // Consecutive calls without new text release nothing again.
        assert_eq!(guard.pause(), "");
        assert_eq!(guard.push(" 다음 🎉").as_deref(), Ok(" 다음 "));
        assert_eq!(guard.pause(), "🎉");
        assert_eq!(guard.push("Let me check").as_deref(), Ok("Let me "));
        assert_eq!(guard.pause(), "check");
        assert_eq!(guard.push(" it, done.").as_deref(), Ok(" it, "));
        assert_eq!(guard.pause(), "done.");
        assert_eq!(guard.finish().as_deref(), Ok(""));

        // A released word that grows is not sent twice.
        let mut guard = Stream::default();
        assert_eq!(guard.pause(), "");
        assert_eq!(guard.push("확인").as_deref(), Ok(""));
        assert_eq!(guard.pause(), "확인");
        assert_eq!(guard.push("해").as_deref(), Ok(""));
        assert_eq!(guard.pause(), "해");
        assert_eq!(guard.push("요 끝").as_deref(), Ok("요 "));
        assert_eq!(guard.finish().as_deref(), Ok("끝"));
    }

    #[test]
    fn pause_holds_ambiguous_ends() {
        let mixed = "Ab1".repeat(14);
        let held = [
            "my login: {\"refresh_".to_owned(),
            "see snake_".to_owned(),
            "password: hunt".to_owned(),
            "{\"api_key\": \"Ab1".to_owned(),
            "Authorization: Basic dXNl".to_owned(),
            "curl -H Bearer Ab1Ab1".to_owned(),
            "Enter the device code: WDJB".to_owned(),
            "the verification code is 123456".to_owned(),
            "one-time code (expires soon)\nWD".to_owned(),
            "open https://example.org/a?q".to_owned(),
            format!("key {}", &format!("sk-{}-{mixed}", "proj")[..12]),
            "AKIA".to_owned(),
            "ey".to_owned(),
            format!("M{}", "a1".repeat(6)),
            "bot 1234567".to_owned(),
            "x=1".to_owned(),
        ];
        for text in held {
            let mut guard = Stream::default();
            let released = guard.push(&text).expect("no credential yet");
            assert_eq!(guard.pause(), "", "{text:?}");
            assert!(text.starts_with(&released));
        }
    }

    #[test]
    fn pause_never_leaks_split_values() {
        // The value of a key, a scheme, and a code label stay held across a
        // tool call and fail the stream once complete.
        let mixed = "Ab1".repeat(8);
        for (head, value) in [
            ("password: ", "hunter22x"),
            ("Authorization: Bearer ", mixed.as_str()),
            ("{\"refresh_token\": \"", mixed.as_str()),
            ("Enter the device code: ", "WDJB-MJHT"),
        ] {
            let (first, rest) = value.split_at(4);
            let mut guard = Stream::default();
            let mut out = guard.push(head).expect("key only");
            out.push_str(&guard.push(first).expect("held"));
            out.push_str(&guard.pause());
            assert!(!out.contains(first), "{head:?}");
            assert_eq!(guard.push(rest).as_deref(), Ok(""), "{head:?}");
            assert_eq!(guard.pause(), "", "{head:?}");
            assert_eq!(guard.push("\" "), Err(Fault::Invalid), "{head:?}");
        }

        // A vendor key split at a tool call: no part is released.
        let key = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
        let (head, tail) = key.split_at(10);
        let mut guard = Stream::default();
        assert_eq!(guard.push("here ").as_deref(), Ok("here "));
        assert_eq!(guard.push(head).as_deref(), Ok(""));
        assert_eq!(guard.pause(), "");
        assert_eq!(guard.push(tail).as_deref(), Ok(""));
        assert_eq!(guard.pause(), "");
        assert_eq!(guard.finish(), Err(Fault::Invalid));

        // A prose word released early stays checked with what follows it.
        let mut guard = Stream::default();
        assert_eq!(guard.push("set pass").as_deref(), Ok("set "));
        assert_eq!(guard.pause(), "pass");
        assert_eq!(guard.push("word: ").as_deref(), Ok("word: "));
        assert_eq!(guard.push("hunter22x "), Err(Fault::Invalid));
        assert_eq!(guard.pause(), "");
    }

    #[test]
    fn pause_inside_tokens_releases_none_of_them() {
        let mixed = "Ab1".repeat(14);
        let tokens = [
            format!("sk-{}-{mixed}", "proj"),
            format!("{}{mixed}", "sk_live_"),
            format!("{}_{mixed}", "ghp"),
            format!("{}{mixed}", "github_pat_"),
            format!("{}{mixed}", "glpat-"),
            format!("{}-1234567890-{mixed}", "xoxb"),
            format!("{}{mixed}", "AIza"),
            format!("{}.{mixed}", "ya29"),
            format!("{}_{mixed}", "npm"),
            format!("{}_{mixed}", "hf"),
            format!("{}_{}", "ak", "Ab1_-".repeat(4)),
            format!("{}_{}", "oak", "Ab1_-".repeat(4)),
            format!("{}_{}", "uak", &"Ab1_-".repeat(9)[..43]),
            format!("{}_{}", "croffle_run", "0123456789abcdef".repeat(4)),
            format!("dls_{}_eyJsb2dpbiI6Ii+/{}==", "abcdefab", "Ab".repeat(30)),
            format!("{}{}", "AKIA", "ABCDEFGH23456789"),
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
        ];
        for token in &tokens {
            // A tool call at every point inside the token, also after a
            // prose word released early that the token continues.
            for (lead, prose) in [("here ", ""), ("here 확인", "확인")] {
                for (cut, _) in token.char_indices().skip(1) {
                    let mut guard = Stream::default();
                    let mut out = guard.push(lead).expect("prose");
                    out.push_str(&guard.pause());
                    assert_eq!(out, ["here ", prose].concat());
                    out.push_str(&guard.push(&token[..cut]).expect("held"));
                    out.push_str(&guard.pause());
                    assert_eq!(out, ["here ", prose].concat(), "{token:?} at {cut}");
                    assert_eq!(guard.push(&token[cut..]).as_deref(), Ok(""));
                    assert_eq!(guard.pause(), "", "{token:?} at {cut}");
                    assert_eq!(guard.finish(), Err(Fault::Invalid), "{token:?}");
                }
            }
        }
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
