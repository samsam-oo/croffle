//! What the app itself asks before the page can have it start or remove the
//! node.
//!
//! The engine's page only proposes: over plain HTTP, someone on the network
//! can change it. So the question is the app's own, in a dialog of the
//! system, and says all that is allowed by it. The only text in it that is
//! not the app's are the names of bots, which are cleaned and quoted.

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
    "\n\nThe node also starts whenever you open croffle, until you choose “Stop node”.";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Question {
    pub title: &'static str,
    pub text: String,
    /// The button that agrees.
    pub accept: &'static str,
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
    let mut text = describe("Permissions", access);
    if running {
        text.push_str("\n\nThe node restarts, which ends its current work.");
    }
    text.push_str(STARTS_WITH_APP);
    Question {
        title: "Allow bots to use this computer?",
        text,
        accept: if running {
            "Allow and restart"
        } else {
            "Allow and start"
        },
    }
}

/// Asks to share again what was allowed before. The scopes of `access` are
/// those allowed on this computer, whatever the engine grants of them now: it
/// can grant the rest while the node runs.
pub(super) fn start<'a>(access: &Access<'a, impl Fn(i64) -> Option<&'a str>>) -> Question {
    let mut text = describe("Allowed on this computer", access);
    text.push_str(
        "\n\nNot all of this may be available now. The server decides which of these permissions \
         and which bots apply, and can change that later without asking here.",
    );
    text.push_str(STARTS_WITH_APP);
    Question {
        title: "Start the node on this computer?",
        text,
        accept: "Start node",
    }
}

/// Asks to remove what an unfinished setup left on the engine at `origin`.
pub(super) fn remove(origin: &str) -> Question {
    Question {
        title: "Remove the unfinished node?",
        text: format!(
            "Server: {origin}\n\nThe setup did not finish. This removes what it left on the \
             server. No files are deleted."
        ),
        accept: "Remove node",
    }
}

fn describe<'a>(label: &str, access: &Access<'a, impl Fn(i64) -> Option<&'a str>>) -> String {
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
    let mut text = format!(
        "Server: {origin}\n{label}: {}\nBots: {bots}\n\n",
        names(*scopes)
    );
    // Commands and MCP servers run as the user, and so does what is clicked.
    let unlimited = scopes & (SHELL | SCREEN | MCP);
    if unlimited != 0 {
        text.push_str(&format!(
            "These bots and your paired devices can act as you on this computer. {} can reach \
             everything your account can, not only your home folder.",
            names(unlimited)
        ));
    } else if scopes & FILES != 0 {
        text.push_str(
            "These bots and your paired devices can read and change files in your home folder.",
        );
    } else {
        text.push_str("These bots and your paired devices can use a browser on this computer.");
    }
    text.push_str(" Bots do not ask first unless their approvals are Manual.");
    text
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

    fn text(scopes: u32, bot_ids: Option<&[i64]>, name: &'static str) -> String {
        let access = Access {
            origin: ORIGIN,
            scopes,
            bot_ids,
            name: |_| Some(name),
        };
        allow(&access, false).text
    }

    #[test]
    fn the_question_names_everything_that_is_allowed() {
        let all = text(31, None, "");
        assert!(all.starts_with(
            "Server: https://engine.example.com\n\
             Permissions: Shell, Files, Screen, Browser, MCP\n\
             Bots: All bots, including new ones\n"
        ));
        assert!(all.contains("Shell, Screen, MCP can reach everything your account can"));

        let files = text(2, Some(&[3]), "Ada");
        assert!(files.contains("Permissions: Files\nBots: “Ada”\n"));
        assert!(files.contains("change files in your home folder"));
        assert!(!files.contains("act as you"));
    }

    #[test]
    fn starting_again_names_what_is_allowed_here_even_if_nothing_is_granted() {
        let access = Access {
            origin: ORIGIN,
            scopes: 3,
            bot_ids: Some(&[]),
            name: |_| None,
        };
        let text = start(&access).text;
        assert!(text.contains("Allowed on this computer: Shell, Files\nBots: None right now\n"));
        assert!(text.contains("Not all of this may be available now."));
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
            assert!(question.text.ends_with(STARTS_WITH_APP), "{question:?}");
        }
    }

    #[test]
    fn bots_that_are_not_named_are_counted() {
        let ids: Vec<i64> = (1..=10).collect();
        let text = text(2, Some(&ids), "Ada");
        assert_eq!(text.matches("“Ada”").count(), NAMED_BOTS);
        assert!(text.contains("”, and 2 more\n"));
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
