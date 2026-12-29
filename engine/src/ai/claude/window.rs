//! How full a Claude Code session may get before the CLI compacts it in the
//! middle of a turn (ADR 0316).
//!
//! The engine hands the size to the CLI as [`VAR`] rather than as the
//! `--autocompact` flag: a CLI that does not know the flag refuses to start,
//! while one that does not know the variable ignores it. The CLI itself caps
//! the size at the model's own window.

/// The engine's own setting: a token count, `auto`, or `off`.
pub(in crate::ai) const SETTING: &str = "CROFFLE_CLAUDE_AUTOCOMPACT";
/// The variable Claude Code reads the size from, in tokens.
pub(in crate::ai) const VAR: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";

const DEFAULT: i64 = 200_000;
const LARGE: i64 = 1_000_000;
/// The CLI ignores a smaller size.
const MIN: i64 = 100_000;
/// The models that keep their whole window, in lower case.
const LARGE_MODELS: [&str; 3] = [
    "claude-opus-5-6",
    "claude-opus-5-5[1m]",
    "claude-sonnet-5-5[1m]",
];

/// Where sessions compact, by model unless [`SETTING`] says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ai) enum AutoCompact {
    #[default]
    ByModel,
    Tokens(i64),
    /// `auto` or `off`: the engine sets no size and the CLI keeps its own.
    /// Neither turns its compaction off.
    Cli,
}

impl AutoCompact {
    /// Reads [`SETTING`]: a count is clamped to what the CLI takes, and
    /// `None` stands for anything that is no setting.
    pub(in crate::ai) fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.eq_ignore_ascii_case("auto") || value.eq_ignore_ascii_case("off") {
            return Some(Self::Cli);
        }
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        // Only a count beyond any window fails to parse.
        match value.parse().unwrap_or(LARGE) {
            0 => None,
            tokens => Some(Self::Tokens(tokens.clamp(MIN, LARGE))),
        }
    }

    /// The size for runs of `model` (empty for the CLI's default), in
    /// tokens; `None` leaves it to the CLI.
    pub(in crate::ai) fn tokens(self, model: &str) -> Option<i64> {
        match self {
            Self::ByModel if LARGE_MODELS.iter().any(|m| m.eq_ignore_ascii_case(model)) => {
                Some(LARGE)
            }
            Self::ByModel => Some(DEFAULT),
            Self::Tokens(tokens) => Some(tokens),
            Self::Cli => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_models_keep_a_million_tokens() {
        let window = |model| AutoCompact::default().tokens(model);
        for model in [
            "claude-opus-5-6",
            "Claude-Opus-5-6",
            "claude-opus-5-5[1m]",
            "claude-sonnet-5-5[1m]",
        ] {
            assert_eq!(window(model), Some(1_000_000), "{model}");
        }
        for model in [
            "",
            "opus",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-opus-5-6[1m]",
            "claude-haiku-5-5",
            "unknown",
        ] {
            assert_eq!(window(model), Some(200_000), "{model}");
        }
    }

    #[test]
    fn the_setting_is_clamped_left_to_the_cli_or_ignored() {
        for (value, tokens) in [
            ("150000", 150_000),
            (" 250000 ", 250_000),
            ("1", 100_000),
            ("1000001", 1_000_000),
            ("99999999999999999999999", 1_000_000),
        ] {
            let set = AutoCompact::parse(value).expect(value);
            assert_eq!(set.tokens("claude-opus-5-6"), Some(tokens), "{value}");
            assert_eq!(set.tokens(""), Some(tokens), "{value}");
        }
        for value in ["auto", "off", " OFF "] {
            let set = AutoCompact::parse(value).expect(value);
            assert_eq!(set.tokens("claude-opus-5-6"), None, "{value}");
        }
        for value in ["", " ", "0", "-200000", "200k", "2e5", "1.5", "on"] {
            assert_eq!(AutoCompact::parse(value), None, "{value}");
        }
    }
}
