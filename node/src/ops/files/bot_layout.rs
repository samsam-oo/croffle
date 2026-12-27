// SPDX-License-Identifier: Apache-2.0
//! File layout shared with desktop Local import. Each caller separately
//! enforces its own directory boundary, path checks and read permissions.

#[derive(Clone, Copy)]
pub(super) enum Section {
    Base,
    Workspace,
    Memories,
    Memory,
    Skills,
    App,
    Prompt,
    Agents,
    Agent,
    AgentSessions,
    Sessions,
    File,
}

impl Section {
    pub(super) fn child(self, name: &str, history: bool) -> Option<Self> {
        use Section::*;
        if name.starts_with('.') {
            return None;
        }
        Some(match (self, name) {
            (Base, "workspace") => Workspace,
            (Base | Workspace, "memory") => Memory,
            (Base | Workspace, "skills") => Skills,
            (Base | Workspace, _)
                if ["SOUL.md", "IDENTITY.md", "MEMORY.md", "SKILL.md"]
                    .iter()
                    .any(|file| name.eq_ignore_ascii_case(file)) =>
            {
                File
            }
            (Base, "memories") => Memories,
            (Memories, _) if name.eq_ignore_ascii_case("MEMORY.md") => File,
            (Memory, _) if dated_note(name) => File,
            (Skills, _) if name.eq_ignore_ascii_case("SKILL.md") => File,
            (Skills, _)
                if !excluded(name)
                    && !["assets", "examples", "references", "scripts"]
                        .iter()
                        .any(|dir| name.eq_ignore_ascii_case(dir)) =>
            {
                Skills
            }
            (Base, "app") => App,
            (App, "prompt") => Prompt,
            (Prompt, "manus.py") => File,
            (Base, "agents") if history => Agents,
            (Agents, _) if !excluded(name) => Agent,
            (Agent, "sessions") => AgentSessions,
            (Base, "sessions") if history => Sessions,
            (Sessions | AgentSessions, _) if session(name, matches!(self, Sessions)) => File,
            (
                Base,
                "state.db"
                | "history.json"
                | "history.jsonl"
                | "messages.json"
                | "messages.jsonl"
                | "conversations.json"
                | "conversations.jsonl",
            ) if history => File,
            _ => return None,
        })
    }
}

pub(super) fn excluded(name: &str) -> bool {
    [
        "auth",
        "config",
        "credentials",
        "secrets",
        "backup",
        "backups",
        "profiles",
    ]
    .iter()
    .any(|dir| name.eq_ignore_ascii_case(dir))
}

fn session(name: &str, allow_json: bool) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    (ext == "jsonl" || allow_json && ext == "json")
        && !excluded(stem)
        && ![
            "auth-profiles",
            "token",
            "tokens",
            "user",
            "sessions",
            "openclaw",
            "models",
            "settings",
        ]
        .iter()
        .any(|word| stem.eq_ignore_ascii_case(word))
}

fn dated_note(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    ext.eq_ignore_ascii_case("md")
        && stem.as_bytes().get(..10).is_some_and(|date| {
            date.iter().enumerate().all(|(i, byte)| match i {
                4 | 7 => *byte == b'-',
                _ => byte.is_ascii_digit(),
            })
        })
}
