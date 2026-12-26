//! What the app itself asks before the page can have it start or remove the
//! node.
//!
//! The engine's page only proposes: over plain HTTP, someone on the network
//! can change it. The question in the app's own window says all that is
//! allowed by it. Only the names of bots come from the engine; they are
//! cleaned and quoted.

use std::borrow::Cow;

use serde::Serialize;

/// Every scope and its name on the page.
const SCOPES: [(u32, &str); 5] = [
    (SHELL, "Shell"),
    (FILES, "Files"),
    (SCREEN, "Screen"),
    (8, "Browser"),
    (MCP, "MCP"),
];
const SHELL: u32 = 1;
const FILES: u32 = 2;
const SCREEN: u32 = 4;
const MCP: u32 = 16;

/// More bots than these are only counted.
const NAMED_BOTS: usize = 8;
const MAX_NAME_CHARS: usize = 40;

/// Ends every question about starting the node.
const STARTS_WITH_APP: &str =
    "The node also starts whenever you open croffle, until you choose “Stop node”.";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Detail {
    label: &'static str,
    value: String,
}

impl Detail {
    pub(super) fn server(origin: &str) -> Self {
        Self {
            label: "Server",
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

/// Who may use this computer for what.
pub(super) struct Access<'a, N> {
    pub origin: &'a str,
    pub scopes: u32,
    /// `None` for every bot, also later ones.
    pub bot_ids: Option<&'a [i64]>,
    /// The name of a bot of the engine.
    pub name: N,
}

/// Asks to share this computer as `access` says. `running` when that
/// restarts the node.
pub(super) fn allow<'a>(
    access: &Access<'a, impl Fn(i64) -> Option<&'a str>>,
    running: bool,
) -> Question {
    let mut paragraphs = vec![warning(access.scopes)];
    if running {
        paragraphs.push("The node restarts, which ends its current work.".into());
    }
    paragraphs.push(STARTS_WITH_APP.into());
    Question {
        title: "Allow bots to use this computer?",
        accept: Some(if running {
            "Allow and restart"
        } else {
            "Allow and start"
        }),
        details: details("Permissions", access),
        paragraphs,
    }
}

/// Asks to share again what was allowed before. The scopes of `access` are
/// those allowed on this computer, whatever the engine grants of them now: it
/// can grant the rest while the node runs.
pub(super) fn start<'a>(access: &Access<'a, impl Fn(i64) -> Option<&'a str>>) -> Question {
    Question {
        title: "Start the node on this computer?",
        accept: Some("Start node"),
        details: details("Allowed on this computer", access),
        paragraphs: vec![
            warning(access.scopes),
            "Not all of this may be available now. The server decides which of these permissions \
             and which bots apply, and can change that later without asking here."
                .into(),
            STARTS_WITH_APP.into(),
        ],
    }
}

/// Asks to remove what an unfinished setup left on the engine at `origin`.
pub(super) fn remove(origin: &str) -> Question {
    Question {
        title: "Remove the unfinished node?",
        accept: Some("Remove node"),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            "The setup did not finish. This removes what it left on the server. \
             No files are deleted."
                .into(),
        ],
    }
}

fn details<'a>(
    label: &'static str,
    access: &Access<'a, impl Fn(i64) -> Option<&'a str>>,
) -> Vec<Detail> {
    let Access {
        origin,
        scopes,
        bot_ids,
        name,
    } = access;
    let bots = match bot_ids {
        None => "All bots, including new ones".to_owned(),
        Some([]) => "None right now".to_owned(),
        Some(ids) => {
            let mut bots: Vec<String> = ids
                .iter()
                .take(NAMED_BOTS)
                .map(|id| clean(name(*id).unwrap_or_default()))
                .collect();
            if ids.len() > NAMED_BOTS {
                bots.push(format!("and {} more", ids.len() - NAMED_BOTS));
            }
            bots.join(", ")
        }
    };
    vec![
        Detail::server(origin),
        Detail {
            label,
            value: names(*scopes),
        },
        Detail {
            label: "Bots",
            value: bots,
        },
    ]
}

fn warning(scopes: u32) -> Cow<'static, str> {
    // Commands and MCP servers run as the user, and so does what is clicked.
    let unlimited = scopes & (SHELL | SCREEN | MCP);
    if unlimited != 0 {
        format!(
            "These bots and your paired devices can act as you on this computer. {} can reach \
             everything your account can, not only your home folder. Bots do not ask first \
             unless their approvals are Manual.",
            names(unlimited)
        )
        .into()
    } else if scopes & FILES != 0 {
        "These bots and your paired devices can read and change files in your home folder. \
         Bots do not ask first unless their approvals are Manual."
            .into()
    } else {
        "These bots and your paired devices can use a browser on this computer. \
         Bots do not ask first unless their approvals are Manual."
            .into()
    }
}

fn names(scopes: u32) -> String {
    let names: Vec<&str> = SCOPES
        .iter()
        .filter(|(scope, _)| scopes & scope != 0)
        .map(|(_, name)| *name)
        .collect();
    names.join(", ")
}

/// A bot's name in quotes, on one line and without anything that hides or
/// reorders text or ends the quotes.
fn clean(name: &str) -> String {
    let visible: String = name
        .chars()
        .filter(|c| c.is_whitespace() || !(c.is_control() || hidden(*c) || quotes(*c)))
        .collect();
    let line = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return "a bot without a name".to_owned();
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

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://engine.example.com";

    fn question(scopes: u32, bot_ids: Option<&[i64]>, name: &'static str) -> Question {
        let access = Access {
            origin: ORIGIN,
            scopes,
            bot_ids,
            name: |_| Some(name),
        };
        allow(&access, false)
    }

    #[test]
    fn the_question_names_everything_that_is_allowed() {
        let all = question(31, None, "");
        assert_eq!(all.details[0], Detail::server(ORIGIN));
        assert_eq!(all.details[1].label, "Permissions");
        assert_eq!(all.details[1].value, "Shell, Files, Screen, Browser, MCP");
        assert_eq!(all.details[2].label, "Bots");
        assert_eq!(all.details[2].value, "All bots, including new ones");
        assert!(
            all.paragraphs[0].contains("Shell, Screen, MCP can reach everything your account can")
        );

        let files = question(2, Some(&[3]), "Ada");
        assert_eq!(files.details[1].value, "Files");
        assert_eq!(files.details[2].value, "“Ada”");
        assert!(files.paragraphs[0].contains("change files in your home folder"));
        assert!(!files.paragraphs[0].contains("act as you"));
    }

    #[test]
    fn starting_again_names_what_is_allowed_here_even_if_nothing_is_granted() {
        let access = Access {
            origin: ORIGIN,
            scopes: 3,
            bot_ids: Some(&[]),
            name: |_| None,
        };
        let question = start(&access);
        assert_eq!(question.details[1].label, "Allowed on this computer");
        assert_eq!(question.details[1].value, "Shell, Files");
        assert_eq!(question.details[2].value, "None right now");
        assert!(question.paragraphs[1].contains("Not all of this may be available now."));
    }

    #[test]
    fn every_question_about_starting_says_that_the_node_starts_with_the_app() {
        let access = Access {
            origin: ORIGIN,
            scopes: 2,
            bot_ids: None,
            name: |_| None,
        };
        for question in [allow(&access, false), allow(&access, true), start(&access)] {
            assert_eq!(
                question.paragraphs.last().expect("warning"),
                STARTS_WITH_APP
            );
        }
    }

    #[test]
    fn bots_that_are_not_named_are_counted() {
        let ids: Vec<i64> = (1..=10).collect();
        let question = question(2, Some(&ids), "Ada");
        let bots = &question.details[2].value;
        assert_eq!(bots.matches("“Ada”").count(), NAMED_BOTS);
        assert!(bots.ends_with("”, and 2 more"));
    }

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
