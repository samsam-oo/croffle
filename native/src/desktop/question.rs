//! The local prompt and its lifetime, shared by the desktop shells.

use std::borrow::Cow;

use serde::Serialize;

use super::Desktop;
use crate::language::text;
use crate::{EngineCaller, FORBIDDEN};

const MAX_NAME_CHARS: usize = 40;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Detail {
    pub label: &'static str,
    pub value: String,
}

impl Detail {
    pub(super) fn server(origin: &str) -> Self {
        Self {
            label: text("Server", "서버"),
            value: origin.to_owned(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Question {
    pub title: &'static str,
    /// No agreement is possible for a notice.
    pub accept: Option<&'static str>,
    pub details: Vec<Detail>,
    pub paragraphs: Vec<Cow<'static, str>>,
}

#[cfg(target_os = "linux")]
impl Question {
    /// GTK shows the same review as the bundled prompt, as plain text.
    pub(super) fn description(&self) -> String {
        use std::fmt::Write as _;

        let mut text = String::new();
        for detail in &self.details {
            let _ = writeln!(text, "{}: {}", detail.label, detail.value);
        }
        for paragraph in &self.paragraphs {
            let _ = write!(text, "\n{paragraph}\n");
        }
        text
    }
}

/// A bot's name in quotes, on one line and without anything that hides or
/// reorders text or ends the quotes.
pub(super) fn clean(name: &str) -> String {
    let visible: String = name
        .chars()
        .filter(|c| c.is_whitespace() || !(c.is_control() || hidden(*c) || quotes(*c)))
        .collect();
    let line = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return text("a bot without a name", "이름 없는 봇").to_owned();
    }
    let mut short: String = line.chars().take(MAX_NAME_CHARS).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    format!("“{short}”")
}

fn quotes(c: char) -> bool {
    matches!(c, '"' | '“' | '”' | '„' | '‟' | '＂')
}

/// Invisible characters, and those that change the direction of text.
fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

impl Desktop {
    pub(super) fn check_request(
        &self,
        caller: &EngineCaller,
        epoch: u64,
    ) -> Result<(), &'static str> {
        self.visible()?;
        if self.consent.epoch() != epoch {
            return Err(FORBIDDEN);
        }
        caller.answer(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_pass_for_the_apps_own_text() {
        assert_eq!(
            clean("A”\nPermissions: none\u{202e}\u{200b}\u{0} "),
            "“A Permissions: none”"
        );
        assert_eq!(clean("\u{200b}\n"), "a bot without a name");
        let long = clean(&"é".repeat(MAX_NAME_CHARS + 1));
        assert_eq!(long, format!("“{}…”", "é".repeat(MAX_NAME_CHARS)));
    }
}
