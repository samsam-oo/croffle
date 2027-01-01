//! The built-in skills on the agent's own actions, one per topic, and two on
//! work across them, `croffle-help` and `verify-project`: what the
//! memory skill (`memory.md`), or in a channel turn the tool's description,
//! sends the agent to before it works with that topic. Each is a guide in
//! `ai/skills/` followed by the exact requests and answers of its actions,
//! the `HELP` of their modules, if it is on any.
//!
//! They are part of this build and hold no data of the engine, so every bot
//! may read them, by name only: no list or index names them.

use serde_json::{Value, json};

use crate::Fault;
use crate::ai::tools::asking::schema;
use crate::ai::tools::{
    bots, browser, channel, files, history, images, job, manual, mcp, nodes, notify, page,
    reactions, room, schedule, task, thread,
};
use crate::documents;

pub(super) struct Topic {
    name: &'static str,
    summary: &'static str,
    guide: &'static str,
    /// The help of each of its actions; none where the guide has it all.
    help: &'static [&'static str],
}

/// The topic `$name` with its guide `ai/skills/$name.md`.
macro_rules! topic {
    ($name:literal, $summary:literal, $help:expr) => {
        Topic {
            name: $name,
            summary: $summary,
            guide: include_str!(concat!("../../skills/", $name, ".md")),
            help: &$help,
        }
    };
}

static TOPICS: [Topic; 18] = [
    topic!(
        "memory",
        "Remember, recall, correct, and forget with /doc.",
        [documents::TOOL_HELP, documents::search::HELP]
    ),
    topic!(
        "thread",
        "Keep notes for this chat only with /thread.",
        [thread::HELP]
    ),
    topic!(
        "history",
        "Search this chat or recall other private chats with /history.",
        [history::HELP]
    ),
    topic!(
        "files",
        "Read files the user attached in this chat with /files.",
        [files::HELP]
    ),
    topic!("task", "Track work to be done with /task.", [task::HELP]),
    topic!(
        "reactions",
        "Quietly add or remove your reaction in this conversation with /reaction.",
        [reactions::HELP]
    ),
    topic!(
        "schedule",
        "Set reminders and routines with /schedule.",
        [schedule::HELP]
    ),
    topic!(
        "bots",
        "Work with other bots with /bots, /friends and /room; tell another chat with /notify.",
        [bots::HELP, notify::HELP, manual::FRIENDS, room::HELP]
    ),
    topic!(
        "skill",
        "Draft, enable, and follow reusable procedures with /skill.",
        [super::HELP]
    ),
    topic!(
        "nodes",
        "Find nodes with /nodes and run actions on them, long commands in the background with /job.",
        [nodes::HELP, job::HELP]
    ),
    topic!(
        "computer",
        "See and control a node's desktop with /computer; type saved Vault values there.",
        []
    ),
    topic!(
        "browser",
        "Use /browser and /secrets for 1Password or Dashlane metadata, secure fills and forms.",
        [browser::HELP]
    ),
    topic!(
        "ask",
        "Ask the user with /ask and keep lasting preferences from answers.",
        [schema::HELP]
    ),
    topic!(
        "images",
        "Show the user pictures, also files on a node, or make one with /images.",
        [images::HELP]
    ),
    topic!(
        "channels",
        "Read and post in channels with /discord, /slack, and /webhook.",
        [channel::HELP]
    ),
    topic!(
        "mcp",
        "Use connected services and MCP servers with /mcp.",
        [mcp::HELP]
    ),
    topic!(
        "croffle-help",
        "Answer how Croffle works, where a setting is, or why something failed.",
        []
    ),
    topic!(
        "verify-project",
        "Prove how the user's project runs and is checked, and save that as a skill.",
        []
    ),
];

/// The topic called exactly `name`.
pub(super) fn find(name: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|topic| topic.name == name)
}

impl Topic {
    /// The page of this skill from `offset`; `Invalid` past its end.
    pub(super) fn read(&self, offset: usize) -> Result<Value, Fault> {
        let answer = json!({
            "name": self.name,
            "summary": self.summary,
            "content": self.content(),
        });
        page(answer, offset)
    }

    /// The guide, then the help of its actions.
    fn content(&self) -> String {
        const HEADING: &str = "\n## Reference\n";
        let help: usize = self.help.iter().map(|help| help.len() + 2).sum();
        let mut content = String::with_capacity(self.guide.len() + HEADING.len() + help);
        content.push_str(self.guide);
        if !self.help.is_empty() {
            content.push_str(HEADING);
        }
        for help in self.help {
            content.push('\n');
            content.push_str(help);
            content.push('\n');
        }
        content
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::tools::answer;

    /// The guides name tokens and codes and give example requests; neither
    /// the secrets guard nor a page's limit may refuse any part of them, and
    /// following `content_next` gives the whole text.
    #[test]
    fn every_topic_reads_whole_in_guarded_pages() {
        for name in [
            "mcp",
            "memory",
            "thread",
            "history",
            "files",
            "task",
            "reactions",
            "schedule",
            "bots",
            "skill",
            "nodes",
            "computer",
            "browser",
            "ask",
            "images",
            "channels",
            "croffle-help",
            "verify-project",
        ] {
            let topic = find(name).expect(name);
            let whole = topic.content();
            let mut read = String::new();
            let mut offset = Some(0);
            while let Some(at) = offset {
                let text = answer(topic.read(at).expect(name)).expect(name);
                let page: Value = serde_json::from_str(&text).expect("a JSON answer");
                assert_eq!(page["name"], name);
                read.push_str(page["content"].as_str().expect("content"));
                offset = page["content_next"]
                    .as_u64()
                    .map(|next| usize::try_from(next).expect("an offset"));
                assert!(offset.is_none_or(|next| next > at), "{name} at {at}");
            }
            assert_eq!(read, whole, "{name}");
            assert_eq!(topic.read(whole.len() + 1), Err(Fault::Invalid), "{name}");
        }
    }

    /// A topic is read before the grants of a provider's guide are checked,
    /// so it must never take the name of one, nor that of the guide on
    /// `/manage`.
    #[test]
    fn topics_leave_other_names_alone() {
        for name in [
            "manage",
            "discord",
            "slack",
            "telegram",
            "webhook",
            "",
            "Memory",
            "../memory",
            "memory.md",
        ] {
            assert!(find(name).is_none(), "{name}");
        }
    }
}
