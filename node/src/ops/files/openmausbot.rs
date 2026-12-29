// SPDX-License-Identifier: Apache-2.0
//! OpenMausBot data layout shared with desktop Local import. One data folder
//! holds every bot beside keys, sign-ins and other people's data, so this
//! names the few files that belong to one bot instead of walking the tree.
//! Each caller separately enforces its own path checks and read permissions.

use std::io::Read;

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, OpenOptions};
use serde::Deserialize;

/// The installation as shown in a bot's import folder, and its data folder.
/// Both are relative to the user's home.
pub(super) const INSTALLATIONS: [(&str, &str); 2] = [
    (".openmausbot", ".openmausbot"),
    (".openmausbot-server", ".openmausbot-server/data"),
];

const INVALID: &str = "invalid OpenMausBot data";
const MAX_INDEX: u64 = 16 * 1024 * 1024;
const MAX_NOTES: usize = 4096;
const MAX_NAME: usize = 200;

pub(super) struct Bot {
    pub(super) id: String,
    /// One line for display, never empty.
    pub(super) name: String,
    soul: String,
}

pub(super) enum Origin {
    /// Taken from the shared `bots.json`, which must never be sent itself.
    Text(String),
    /// A file relative to the data folder.
    File(String),
}

pub(super) struct Source {
    /// Relative to the bot, as the import review shows it.
    pub(super) path: String,
    pub(super) origin: Origin,
}

/// Splits `<installation>/<bot id>` into its data folder and bot ID.
pub(super) fn split(folder: &str) -> Option<(&'static str, &str)> {
    let (installation, id) = folder.split_once('/')?;
    let (_, data) = INSTALLATIONS
        .into_iter()
        .find(|(name, _)| *name == installation)?;
    valid_id(id).then_some((data, id))
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Every bot of the installation, including ones without anything to import.
pub(super) fn bots(data: &Dir) -> Result<Vec<Bot>, &'static str> {
    // Everything else in a record, such as connections and tasks, is dropped.
    #[derive(Deserialize)]
    struct Record {
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        soul: String,
    }
    let bytes = read(data, "bots.json")?.ok_or("not found")?;
    let records: Vec<Record> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    Ok(records
        .into_iter()
        .filter(|record| valid_id(&record.id))
        .map(|Record { id, name, soul }| {
            let mut name: String = name.chars().filter(|c| !c.is_control()).collect();
            name.truncate(name.floor_char_boundary(MAX_NAME));
            let name = match name.trim() {
                "" => id.clone(),
                name => name.to_owned(),
            };
            Bot { id, name, soul }
        })
        .collect())
}

/// What can be imported of one bot, in a stable order. Conversations and
/// notes that OpenMausBot keeps to one conversation are left out.
pub(super) fn sources(data: &Dir, bot: Bot) -> Result<Vec<Source>, &'static str> {
    let Bot { id, soul, .. } = bot;
    let mut sources = Vec::new();
    // The record is the source of truth; `bots/<id>/SOUL.md` only mirrors it.
    if !soul.trim().is_empty() {
        sources.push(Source {
            path: "SOUL.md".to_owned(),
            origin: Origin::Text(soul),
        });
    }
    let workspace = format!("workspaces/{id}");
    let Some(dir) = open(data, &workspace)? else {
        return Ok(sources);
    };
    let mut paths = Vec::new();
    if is_file(&dir, "MEMORY.md") {
        paths.push("MEMORY.md".to_owned());
    }
    for (folder, dated) in [("memory", false), ("memory/log", true)] {
        let Some(notes) = open(&dir, folder)? else {
            continue;
        };
        for (index, entry) in notes.entries().map_err(|_| INVALID)?.enumerate() {
            if index == MAX_NOTES {
                return Err("bot import exceeds 4096 files");
            }
            let entry = entry.map_err(|_| INVALID)?;
            if let Ok(name) = entry.file_name().into_string()
                && (if dated { daily(&name) } else { topic(&name) })
                && entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                paths.push(format!("{folder}/{name}"));
            }
        }
    }
    paths.sort_unstable();
    sources.extend(paths.into_iter().map(|path| Source {
        origin: Origin::File(format!("{workspace}/{path}")),
        path,
    }));
    for (name, folder) in skills(data, &dir, &id)? {
        if open(&dir, &folder)?.is_some_and(|skill| is_file(&skill, "SKILL.md")) {
            sources.push(Source {
                path: format!("skills/{name}/SKILL.md"),
                origin: Origin::File(format!("{workspace}/{folder}/SKILL.md")),
            });
        }
    }
    Ok(sources)
}

/// The name and folder of each skill that is turned on: importing a skill
/// turns it on, so one that was off must not come along.
fn skills(data: &Dir, workspace: &Dir, id: &str) -> Result<Vec<(String, String)>, &'static str> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Entry {
        enabled: bool,
        storage_revision: Option<String>,
    }
    let mut found = Vec::new();
    let state = open(data, &format!("skill-state/{id}"))?;
    let mut index = match &state {
        Some(state) => read(state, "skills.json")?,
        None => None,
    };
    let folder = open(workspace, "skills")?;
    // Older versions kept the index where the bot itself can write, so it
    // may say which skills are off but not which revision was reviewed.
    let legacy = index.is_none();
    if legacy && let Some(folder) = &folder {
        index = read(folder, "skills.json")?;
    }
    if let Some(index) = index {
        // Reviewed skills are kept by content hash; only the index names them.
        let index: std::collections::BTreeMap<String, Entry> =
            serde_json::from_slice(&index).map_err(|_| INVALID)?;
        for (name, entry) in index {
            if !entry.enabled || !valid_skill(&name) {
                continue;
            }
            let folder = match entry.storage_revision {
                None => format!("skills/{name}"),
                Some(_) if legacy => format!("skills/{name}"),
                Some(hash) if valid_hash(&hash) => format!("skills/.revisions/{hash}"),
                Some(_) => continue,
            };
            found.push((name, folder));
        }
    } else if let Some(folder) = folder {
        for entry in folder.entries().map_err(|_| INVALID)?.take(MAX_NOTES) {
            let entry = entry.map_err(|_| INVALID)?;
            if let Ok(name) = entry.file_name().into_string()
                && valid_skill(&name)
            {
                let folder = format!("skills/{name}");
                found.push((name, folder));
            }
        }
        found.sort_unstable();
    }
    Ok(found)
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Names that the engine's own layout rules would refuse are left out, or
/// they would make it refuse the bot's whole manifest.
fn valid_skill(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !super::bot_layout::excluded(name)
        && !["assets", "examples", "references", "scripts"].contains(&name)
}

fn topic(name: &str) -> bool {
    !name.starts_with('.') && name.len() > 3 && name.ends_with(".md")
}

fn daily(name: &str) -> bool {
    name.len() == 13
        && name.ends_with(".md")
        && name.as_bytes()[..10]
            .iter()
            .enumerate()
            .all(|(i, byte)| match i {
                4 | 7 => *byte == b'-',
                _ => byte.is_ascii_digit(),
            })
}

fn is_file(dir: &Dir, name: &str) -> bool {
    dir.symlink_metadata(name).is_ok_and(|meta| meta.is_file())
}

/// Opens a folder without following a link in any part of `path`. A missing
/// folder is `None`: a bot that never ran has no workspace.
fn open(dir: &Dir, path: &str) -> Result<Option<Dir>, &'static str> {
    let mut current = None;
    for name in path.split('/') {
        let parent = current.as_ref().unwrap_or(dir);
        match parent.symlink_metadata(name) {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(INVALID),
            _ => return Ok(None),
        }
        current = Some(parent.open_dir_nofollow(name).map_err(|_| INVALID)?);
    }
    Ok(current)
}

/// Reads one of OpenMausBot's own indexes. Its text never leaves this module.
fn read(dir: &Dir, name: &str) -> Result<Option<Vec<u8>>, &'static str> {
    match dir.symlink_metadata(name) {
        Ok(meta) if meta.is_file() => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(INVALID),
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let file = dir.open_with(name, &options).map_err(|_| INVALID)?;
    let meta = file.metadata().map_err(|_| INVALID)?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > MAX_INDEX {
        return Err(INVALID);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_INDEX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX_INDEX {
        return Err(INVALID);
    }
    Ok(Some(bytes))
}
