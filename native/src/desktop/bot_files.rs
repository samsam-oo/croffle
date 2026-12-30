//! Local import has fixed entry points only: four installations with one bot
//! each, and the two data folders of OpenMausBot, whose index names its bots.
//! Never enumerate the home directory or resolve a path supplied by the webview.

#[path = "../../../node/src/ops/files/bot_layout.rs"]
mod bot_layout;
#[path = "../../../node/src/ops/files/hermes.rs"]
mod hermes;
#[path = "../../../node/src/ops/files/hermes_journal.rs"]
mod hermes_journal;
#[path = "../../../node/src/ops/files/hermes_vfs.rs"]
mod hermes_vfs;
#[path = "../../../node/src/ops/files/openmausbot.rs"]
mod openmausbot;

use std::io::{self, Read};
use std::path::Path;

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use serde::{Deserialize, Serialize};

use super::question::clean;
use crate::language::text;
use bot_layout::Section;

const MIB: usize = 1024 * 1024;
const MAX_DATABASE: u64 = 64 * MIB as u64;
const MAX_DATABASE_SOURCE: u64 = 8 * 1024 * MIB as u64;
const MAX_ENTRIES: usize = 16_384;
const MAX_DISCOVERY_DIRS: usize = 512;
const MAX_OPENMAUSBOTS: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Bot {
    OpenClaw,
    Hermes,
    OpenManus,
    #[serde(rename = "openmanus-hidden")]
    OpenManusHidden,
}

impl Bot {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::OpenClaw => "OpenClaw",
            Self::Hermes => "Hermes Agent",
            Self::OpenManus => "OpenManus",
            Self::OpenManusHidden => {
                text("OpenManus (hidden installation)", "OpenManus (숨김 설치)")
            }
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::OpenClaw => ".openclaw",
            Self::Hermes => ".hermes",
            Self::OpenManus => "OpenManus",
            Self::OpenManusHidden => ".openmanus",
        }
    }

    // Unlike an explicitly selected export, these are known installations.
    // In particular, never treat an unrelated state.db as a chat database.
    fn accepts(self, name: &str) -> bool {
        match name {
            "state.db" => self == Self::Hermes,
            "agents" => self == Self::OpenClaw,
            "app" => matches!(self, Self::OpenManus | Self::OpenManusHidden),
            _ => true,
        }
    }
}

pub(super) fn discover(home: &Path) -> Result<Vec<Bot>, &'static str> {
    let home = open_home(home)?;
    let mut bots = Vec::new();
    for bot in [
        Bot::OpenClaw,
        Bot::Hermes,
        Bot::OpenManus,
        Bot::OpenManusHidden,
    ] {
        // An absent, inaccessible or oversized tree cannot hide another bot.
        if matches!(scan(&home, bot, None), Ok(true)) {
            bots.push(bot);
        }
    }
    Ok(bots)
}

pub(super) fn load(home: &Path, bot: Bot, history: bool) -> Result<Vec<u8>, &'static str> {
    let mut bundle = Bundle {
        history,
        ..Bundle::default()
    };
    scan(&open_home(home)?, bot, Some(&mut bundle))?;
    Ok(bundle.bytes)
}

/// One bot of an OpenMausBot installation. The ID is its import folder, a
/// virtual name and not a path.
#[derive(Debug, Serialize)]
pub(super) struct OpenMausBot {
    id: String,
    name: String,
}

pub(super) fn discover_openmausbots(home: &Path) -> Result<Vec<OpenMausBot>, &'static str> {
    let home = open_home(home)?;
    let mut found = Vec::new();
    for (installation, folder) in openmausbot::INSTALLATIONS {
        // An absent or broken installation cannot hide the other one.
        let Ok((data, bots)) = openmausbots(&home, folder) else {
            continue;
        };
        for mut bot in bots {
            if found.len() == MAX_OPENMAUSBOTS {
                return Ok(found);
            }
            let id = format!("{installation}/{}", bot.id);
            let name = std::mem::take(&mut bot.name);
            if sources(&data, bot).is_ok_and(|mut sources| {
                sources.any(|source| match source.origin {
                    openmausbot::Origin::Text(_) => true,
                    openmausbot::Origin::File(path) => matches!(file(&data, &path), Ok(Some(_))),
                })
            }) {
                found.push(OpenMausBot { id, name });
            }
        }
    }
    Ok(found)
}

/// A well-formed choice of the page, which need not exist.
#[derive(Debug, PartialEq)]
pub(super) enum Selected {
    Installation(Bot),
    OpenMausBot { data: &'static str, id: String },
}

impl Selected {
    pub(super) fn parse(id: &str) -> Option<Self> {
        if let Some((data, id)) = openmausbot::split(id) {
            return Some(Self::OpenMausBot {
                data,
                id: id.to_owned(),
            });
        }
        serde_json::from_value(id.into())
            .ok()
            .map(Self::Installation)
    }

    /// OpenMausBot's chats are never imported, whatever the page requests.
    pub(super) fn has_history(&self) -> bool {
        matches!(self, Self::Installation(_))
    }

    /// For the app's own question, so never with a name from the page.
    pub(super) fn label(&self, home: &Path) -> Result<String, &'static str> {
        match self {
            Self::Installation(bot) => Ok(bot.label().to_owned()),
            Self::OpenMausBot { data, id } => {
                let (_, bot) = openmausbot(home, data, id)?;
                Ok(format!("OpenMausBot · {}", clean(&bot.name)))
            }
        }
    }

    pub(super) fn load(&self, home: &Path, history: bool) -> Result<Vec<u8>, &'static str> {
        let (data, bot) = match self {
            Self::Installation(bot) => return load(home, *bot, history),
            Self::OpenMausBot { data, id } => openmausbot(home, data, id)?,
        };
        let mut bundle = Bundle::default();
        for source in sources(&data, bot)? {
            match source.origin {
                openmausbot::Origin::Text(text) => {
                    bundle.append(text.as_bytes(), &source.path, text.len() as u64)?;
                }
                openmausbot::Origin::File(path) => {
                    if let Some((file, meta)) = file(&data, &path)? {
                        bundle.append(file, &source.path, meta.len())?;
                    }
                }
            }
        }
        Ok(bundle.bytes)
    }
}

fn openmausbot(home: &Path, data: &str, id: &str) -> Result<(Dir, openmausbot::Bot), &'static str> {
    let (data, bots) = openmausbots(&open_home(home)?, data)?;
    let bot = bots.into_iter().find(|bot| bot.id == id);
    Ok((data, bot.ok_or("unavailable")?))
}

fn openmausbots(home: &Dir, data: &str) -> Result<(Dir, Vec<openmausbot::Bot>), &'static str> {
    let data = descend(home, data)?;
    let bots = openmausbot::bots(&data).map_err(|_| "unavailable")?;
    Ok((data, bots))
}

fn sources(
    data: &Dir,
    bot: openmausbot::Bot,
) -> Result<impl Iterator<Item = openmausbot::Source>, &'static str> {
    let sources = openmausbot::sources(data, bot).map_err(|error| match error {
        "bot import exceeds 4096 files" => "large",
        _ => "unavailable",
    })?;
    Ok(sources
        .into_iter()
        .filter(|source| source.path.split('/').all(portable)))
}

/// Opens a file below `data` without following a link in any part of `path`.
fn file(data: &Dir, path: &str) -> Result<Option<(File, Metadata)>, &'static str> {
    match path.rsplit_once('/') {
        Some((folder, name)) => regular(&descend(data, folder)?, name),
        None => regular(data, path),
    }
}

fn descend(parent: &Dir, path: &str) -> Result<Dir, &'static str> {
    match path.split_once('/') {
        Some((name, rest)) => descend(&directory(parent, name)?, rest),
        None => directory(parent, path),
    }
}

fn open_home(home: &Path) -> Result<Dir, &'static str> {
    if !home.is_absolute() || !home.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
        return Err("unavailable");
    }
    Dir::open_ambient_dir(home, ambient_authority()).map_err(unavailable)
}

fn unavailable(_: io::Error) -> &'static str {
    "unavailable"
}

fn linked(meta: &Metadata) -> bool {
    // Also exclude junctions and other reparse points, not just symlinks.
    #[cfg(windows)]
    if cap_std::fs::MetadataExt::file_attributes(meta) & 0x400 != 0 {
        return true;
    }
    meta.is_symlink()
}

fn directory(parent: &Dir, name: &str) -> Result<Dir, &'static str> {
    let dir = parent.open_dir_nofollow(name).map_err(unavailable)?;
    #[cfg(windows)]
    if linked(&dir.dir_metadata().map_err(unavailable)?) {
        return Err("unavailable");
    }
    Ok(dir)
}

/// Without an output, stop at the first regular source (including history)
/// after inspecting the opened handle. Never read its contents on discovery.
fn scan(home: &Dir, bot: Bot, output: Option<&mut Bundle>) -> Result<bool, &'static str> {
    let root = directory(home, bot.folder())?;
    let mut scan = Scan {
        bot,
        output,
        entries: 0,
        directories: 1,
    };
    scan.visit(&root, Section::Base, &mut String::new(), 1)
}

struct Scan<'a> {
    bot: Bot,
    output: Option<&'a mut Bundle>,
    entries: usize,
    directories: usize,
}

impl Scan<'_> {
    fn visit(
        &mut self,
        dir: &Dir,
        section: Section,
        path: &mut String,
        depth: usize,
    ) -> Result<bool, &'static str> {
        let start = path.len();
        let history = self.output.as_ref().is_none_or(|bundle| bundle.history);
        for entry in dir.entries().map_err(unavailable)? {
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return Err("large");
            }
            let entry = entry.map_err(unavailable)?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(next) = section.child(name, history) else {
                continue;
            };
            if start + name.len() > 1024
                || !portable(name)
                || matches!(section, Section::Base) && !self.bot.accepts(name)
            {
                continue;
            }
            let kind = entry.file_type().map_err(unavailable)?;
            path.truncate(start);
            path.push_str(name);
            let result = if matches!(next, Section::File) {
                if !kind.is_file() {
                    continue;
                }
                self.source(dir, name, path)
            } else {
                if !kind.is_dir() || depth == 32 {
                    continue;
                }
                if self.output.is_none() && self.directories == MAX_DISCOVERY_DIRS {
                    continue;
                }
                self.directories += 1;
                path.push('/');
                directory(dir, name).and_then(|child| self.visit(&child, next, path, depth + 1))
            };
            match result {
                Ok(false) => {}
                Err("unavailable") if self.output.is_none() => continue,
                other => return other,
            }
        }
        Ok(false)
    }

    fn source(&mut self, dir: &Dir, name: &str, path: &str) -> Result<bool, &'static str> {
        let Some((file, meta)) = regular(dir, name)? else {
            return Ok(false);
        };
        let Some(output) = self.output.as_mut() else {
            return Ok(true);
        };
        if path != "state.db" {
            output.append(file, path, meta.len())?;
            return Ok(false);
        }

        // Only a requested history load from the detected Hermes installation
        // reaches this point. Discovery never opens the database with SQLite.
        if meta.len() > MAX_DATABASE_SOURCE {
            return Err("large");
        }
        let inspect = || hermes_journal::inspect(dir, |_| Ok(())).map_err(|_| "journal");
        let (wal, stamp) = inspect()?;
        let result = if wal.is_some() || stamp.has_persist() || meta.len() > MAX_DATABASE {
            hermes::preview(file, wal)
                .map_err(|error| match error {
                    "state.db has an active journal" => "journal",
                    _ => "database",
                })
                .and_then(|bytes| output.append(bytes.as_slice(), path, bytes.len() as u64))
        } else {
            output.append(file, path, meta.len())
        };

        // Check both the raw and projected paths, including a failed SQLite
        // read: a changing journal is not evidence of a malformed database.
        if inspect()?.1 != stamp {
            return Err("journal");
        }
        let current = dir.symlink_metadata(name).map_err(unavailable)?;
        if !current.is_file()
            || linked(&current)
            || current.nlink() != 1
            || meta.dev() != current.dev()
            || meta.ino() != current.ino()
            || meta.len() != current.len()
            || meta.modified().map_err(unavailable)? != current.modified().map_err(unavailable)?
        {
            return Err("unavailable");
        }
        result?;
        Ok(false)
    }
}

fn regular(dir: &Dir, name: &str) -> Result<Option<(File, Metadata)>, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let file = dir.open_with(name, &options).map_err(unavailable)?;
    let meta = file.metadata().map_err(unavailable)?;
    if !meta.is_file() || linked(&meta) || meta.nlink() != 1 {
        return Ok(None);
    }
    Ok(Some((file, meta)))
}

#[derive(Default)]
struct Bundle {
    history: bool,
    files: usize,
    paths: usize,
    data: usize,
    bytes: Vec<u8>,
}

impl Bundle {
    fn append(&mut self, file: impl Read, path: &str, size: u64) -> Result<(), &'static str> {
        let limit = if path == "state.db" {
            MAX_DATABASE
        } else {
            10 * MIB as u64
        };
        if size > limit
            || self.files == 4096
            || self.paths + path.len() > 512 * 1024
            || self.data + size as usize > 128 * MIB
        {
            return Err("large");
        }
        // Two little-endian byte lengths, the bot-relative UTF-8 path, then
        // the raw contents read straight into the IPC response. Probe one
        // byte past the checked size to reject growth as well as short reads.
        self.bytes.reserve(8 + path.len() + size as usize + 1);
        self.bytes
            .extend_from_slice(&(path.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(&(size as u32).to_le_bytes());
        self.bytes.extend_from_slice(path.as_bytes());
        let read = file
            .take(size + 1)
            .read_to_end(&mut self.bytes)
            .map_err(unavailable)?;
        if read != size as usize {
            return Err("unavailable");
        }
        self.files += 1;
        self.paths += path.len();
        self.data += read;
        Ok(())
    }
}

// Components come directly from directory entries, but a name legal on one
// machine can be a device, alternate stream or path separator on another.
fn portable(name: &str) -> bool {
    if name.len() > 255
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
    {
        return false;
    }
    !stem.split_at_checked(3).is_some_and(|(prefix, suffix)| {
        (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
            && (suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit()
                || matches!(suffix, "¹" | "²" | "³"))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    const DATA: &[u8] = b"\0\xff\x01";

    fn put(home: &Path, path: &str) {
        let path = home.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, DATA).expect("file");
    }

    fn records(bytes: &[u8]) -> Vec<(&str, &[u8])> {
        let mut bytes = bytes;
        let mut files = Vec::new();
        while !bytes.is_empty() {
            let path = u32::from_le_bytes(bytes[..4].try_into().expect("path length")) as usize;
            let size = u32::from_le_bytes(bytes[4..8].try_into().expect("file length")) as usize;
            let (name, rest) = bytes[8..].split_at(path);
            let (data, rest) = rest.split_at(size);
            files.push((std::str::from_utf8(name).expect("path"), data));
            bytes = rest;
        }
        files.sort_unstable();
        files
    }

    #[test]
    fn discovers_only_fixed_installations_with_a_recognized_source() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        for path in [
            "SOUL.md",
            "Documents/OpenManus/app/prompt/manus.py",
            ".hermes/config/SOUL.md",
            ".hermes/sessions/credentials.json",
            ".openclaw/state.db",
            ".openclaw/agents/main/sessions/auth-profiles.jsonl",
            "OpenManus/app/prompt/other.py",
            ".openmanus/.env",
        ] {
            put(home, path);
        }
        assert_eq!(discover(home), Ok(vec![]));
        assert!(serde_json::from_str::<Bot>(r#""../.hermes""#).is_err());
        for path in [
            ".openclaw/workspace/IDENTITY.md",
            ".openclaw/agents/main/sessions/chat.jsonl",
            ".hermes/state.db",
            "OpenManus/app/prompt/manus.py",
            ".openmanus/messages.json",
        ] {
            put(home, path);
        }
        assert_eq!(
            json!(discover(home).expect("discover")),
            json!(["openclaw", "hermes", "openmanus", "openmanus-hidden"])
        );
        let project = load(home, Bot::OpenManus, true).expect("project");
        let hidden = load(home, Bot::OpenManusHidden, true).expect("hidden");
        assert_eq!(records(&project), [("app/prompt/manus.py", DATA)]);
        assert_eq!(records(&hidden), [("messages.json", DATA)]);
    }

    #[test]
    fn sends_only_relative_sources_from_one_bot_with_history_by_request() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        for path in [
            ".hermes/memories/MEMORY.md",
            ".openclaw/workspace/skills/猫/SKILL.md",
            ".openclaw/workspace/SOUL.md",
            ".openclaw/agents/main/sessions/chat.jsonl",
            ".openclaw/agents/main/sessions/sessions.json",
            ".openclaw/agents/main/sessions/auth-profiles.jsonl",
            ".openclaw/workspace/USER.md",
            ".openclaw/skills/secrets/SKILL.md",
            ".openclaw/skills/tool/scripts/SKILL.md",
            ".openclaw/sessions/token.jsonl",
            ".openclaw/.env",
        ] {
            put(home, path);
        }
        let soul = ("workspace/SOUL.md", DATA);
        let skill = ("workspace/skills/猫/SKILL.md", DATA);
        let chat = ("agents/main/sessions/chat.jsonl", DATA);
        let docs = load(home, Bot::OpenClaw, false).expect("profile");
        let both = load(home, Bot::OpenClaw, true).expect("profile and chats");
        assert_eq!(records(&docs), [soul, skill]);
        assert_eq!(records(&both), [chat, soul, skill]);
    }

    #[test]
    fn rejects_links_special_files_and_nonportable_names() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        put(home, "outside/SOUL.md");
        fs::create_dir(home.join(".hermes")).expect("bot");
        fs::hard_link(home.join("outside/SOUL.md"), home.join(".hermes/SOUL.md"))
            .expect("hard link");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            use std::os::unix::net::UnixListener;

            let outside = home.join("outside");
            symlink(&outside, home.join(".openclaw")).expect("root link");
            symlink(&outside, home.join(".hermes/workspace")).expect("directory link");
            symlink(outside.join("SOUL.md"), home.join(".hermes/MEMORY.md")).expect("file link");
            let _socket = UnixListener::bind(home.join(".hermes/state.db")).expect("socket");
            for name in ["bad:name", "dir\\name", "AUX.txt", "lpt¹", "name."] {
                put(home, &format!(".hermes/skills/{name}/SKILL.md"));
            }
            assert_eq!(load(home, Bot::OpenClaw, false), Err("unavailable"));
        }
        assert_eq!(discover(home), Ok(vec![]));
        assert_eq!(load(home, Bot::Hermes, true), Ok(vec![]));
    }

    fn write(home: &Path, path: &str, text: &str) {
        put(home, path);
        fs::write(home.join(path), text).expect("text");
    }

    fn select(id: &str) -> Selected {
        Selected::parse(id).expect("well-formed ID")
    }

    #[test]
    fn discovers_openmausbots_with_content_in_both_installations() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        let desktop = json!([
            { "id": "bot-1", "name": "Ada\u{7}\n", "soul": "Be kind.", "tasks": [] },
            { "id": "bot-2", "name": "Empty", "soul": " \n" },
            { "id": "bot-3", "name": "Notes" },
            { "id": "bot-4", "name": "Chats only" },
            { "id": "../bot-1", "name": "Outside", "soul": "Text" },
        ]);
        write(home, ".openmausbot/bots.json", &desktop.to_string());
        put(home, ".openmausbot/workspaces/bot-3/memory/travel.md");
        put(home, ".openmausbot/workspaces/bot-4/memory/threads/1.md");
        put(home, ".openmausbot/workspaces/bot-4/USER.md");
        let server = json!([{ "id": "bot-1", "name": "Grace", "soul": "Be brief." }]);
        write(
            home,
            ".openmausbot-server/data/bots.json",
            &server.to_string(),
        );

        let grace = json!({ "id": ".openmausbot-server/bot-1", "name": "Grace" });
        assert_eq!(
            json!(discover_openmausbots(home).expect("both")),
            json!([
                { "id": ".openmausbot/bot-1", "name": "Ada" },
                { "id": ".openmausbot/bot-3", "name": "Notes" },
                grace,
            ])
        );
        assert_eq!(discover(home), Ok(vec![]));

        write(home, ".openmausbot/bots.json", "{");
        assert_eq!(
            json!(discover_openmausbots(home).expect("one")),
            json!([grace])
        );

        let many: Vec<_> = (0..200)
            .map(|i| json!({ "id": format!("bot-{i}"), "soul": "Text" }))
            .collect();
        write(home, ".openmausbot/bots.json", &json!(many).to_string());
        assert_eq!(discover_openmausbots(home).expect("many").len(), 128);
    }

    #[test]
    fn loads_only_the_listed_sources_of_the_selected_openmausbot() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        let hash = "a".repeat(64);
        let off = "b".repeat(64);
        let index = json!([
            { "id": "bot-1", "name": "Ada", "soul": "Be kind." },
            { "id": "bot-2", "name": "Grace", "soul": "Be brief." },
        ]);
        write(home, ".openmausbot/bots.json", &index.to_string());
        write(
            home,
            ".openmausbot/skill-state/bot-1/skills.json",
            &json!({
                "brew-tea": { "enabled": true, "storageRevision": hash },
                "plain": { "enabled": true },
                "retired": { "enabled": false, "storageRevision": off },
                "stopped": { "enabled": false },
                "escape": { "enabled": true, "storageRevision": "../../../bot-2" },
            })
            .to_string(),
        );
        for path in [
            "config.json",
            "bots/bot-1/SOUL.md",
            "workspaces/bot-1/MEMORY.md",
            "workspaces/bot-1/SOUL.md",
            "workspaces/bot-1/config.json",
            "workspaces/bot-1/memory/travel plans.md",
            "workspaces/bot-1/memory/.hidden.md",
            "workspaces/bot-1/memory/data.json",
            "workspaces/bot-1/memory/log/2026-01-02.md",
            "workspaces/bot-1/memory/log/other.md",
            "workspaces/bot-1/memory/threads/1.md",
            "workspaces/bot-1/skills/plain/SKILL.md",
            "workspaces/bot-1/skills/plain/notes.md",
            "workspaces/bot-1/skills/stopped/SKILL.md",
            "workspaces/bot-1/skills/unlisted/SKILL.md",
            "workspaces/bot-2/MEMORY.md",
            "workspaces/bot-2/memory/secret.md",
        ] {
            put(home, &format!(".openmausbot/{path}"));
        }
        #[cfg(unix)]
        put(home, ".openmausbot/workspaces/bot-1/memory/bad:name.md");
        for revision in [&hash, &off] {
            put(
                home,
                &format!(".openmausbot/workspaces/bot-1/skills/.revisions/{revision}/SKILL.md"),
            );
        }

        let bot = select(".openmausbot/bot-1");
        assert!(!bot.has_history());
        for history in [false, true] {
            let bundle = bot.load(home, history).expect("bot");
            assert_eq!(
                records(&bundle),
                [
                    ("MEMORY.md", DATA),
                    ("SOUL.md", b"Be kind."),
                    ("memory/log/2026-01-02.md", DATA),
                    ("memory/travel plans.md", DATA),
                    ("skills/brew-tea/SKILL.md", DATA),
                    ("skills/plain/SKILL.md", DATA),
                ]
            );
        }

        fs::File::create(home.join(".openmausbot/workspaces/bot-1/MEMORY.md"))
            .expect("source")
            .set_len(10 * MIB as u64 + 1)
            .expect("resize");
        assert_eq!(bot.load(home, false), Err("large"));
    }

    #[test]
    fn openmausbot_ids_are_strict_and_labels_come_from_the_installation() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        for id in [
            ".openmausbot",
            ".openmausbot/",
            ".openmausbot/..",
            ".openmausbot/bot-1/",
            ".openmausbot/bot-1/memory",
            ".openmausbot/bot.1",
            ".openmausbot\\bot-1",
            ".openmausbot-server/data/bot-1",
            "openmausbot/bot-1",
            "/.openmausbot/bot-1",
            "../.openmausbot/bot-1",
        ] {
            assert_eq!(Selected::parse(id), None, "{id}");
        }
        let long = format!(".openmausbot/{}", "a".repeat(129));
        assert_eq!(Selected::parse(&long), None);
        assert_eq!(
            Selected::parse("openclaw"),
            Some(Selected::Installation(Bot::OpenClaw))
        );

        let index = json!([{ "id": "bot-1", "name": "Ada”\nServer: \u{202e}fake" }]);
        write(home, ".openmausbot/bots.json", &index.to_string());
        assert_eq!(
            select(".openmausbot/bot-1").label(home).as_deref(),
            Ok("OpenMausBot · “AdaServer: fake”")
        );
        for id in [".openmausbot/bot-2", ".openmausbot-server/bot-1"] {
            assert_eq!(select(id).label(home), Err("unavailable"));
            assert_eq!(select(id).load(home, false), Err("unavailable"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn openmausbot_links_are_never_followed() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        let index = json!([
            { "id": "bot-1", "name": "Ada" },
            { "id": "bot-2", "name": "Grace" },
        ])
        .to_string();
        write(home, "outside/bots.json", &index);
        for path in [
            "MEMORY.md",
            "memory/travel.md",
            "memory/log/2026-01-02.md",
            "skills/tea/SKILL.md",
        ] {
            put(home, &format!("outside/{path}"));
        }
        let outside = home.join("outside");
        write(home, ".openmausbot/bots.json", &index);
        let workspaces = home.join(".openmausbot/workspaces");
        let bot = workspaces.join("bot-1");
        fs::create_dir_all(bot.join("memory")).expect("memory");
        fs::create_dir(bot.join("skills")).expect("skills");
        symlink(&outside, workspaces.join("bot-2")).expect("workspace link");
        symlink(outside.join("MEMORY.md"), bot.join("MEMORY.md")).expect("file link");
        symlink(outside.join("memory/log"), bot.join("memory/log")).expect("folder link");
        symlink(outside.join("skills/tea"), bot.join("skills/tea")).expect("skill link");
        fs::hard_link(outside.join("MEMORY.md"), bot.join("memory/travel.md")).expect("hard link");
        fs::create_dir(home.join(".openmausbot-server")).expect("server");
        symlink(&outside, home.join(".openmausbot-server/data")).expect("data link");

        assert!(discover_openmausbots(home).expect("discover").is_empty());
        for id in ["bot-1", "bot-2"] {
            let bot = select(&format!(".openmausbot/{id}"));
            assert_eq!(bot.load(home, false), Ok(vec![]));
        }
        let server = select(".openmausbot-server/bot-1");
        assert_eq!(server.load(home, false), Err("unavailable"));

        // The handle check itself, for a link that appears after the listing.
        let data = descend(&open_home(home).expect("home"), ".openmausbot").expect("data");
        for path in ["workspaces/bot-1/MEMORY.md", "workspaces/bot-2/MEMORY.md"] {
            assert!(matches!(file(&data, path), Err("unavailable")), "{path}");
        }
    }

    #[test]
    fn large_hermes_history_is_projected_only_on_request() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        fs::create_dir(home.join(".hermes")).expect("bot");
        let path = home.join(".hermes/state.db");
        let source = rusqlite::Connection::open(&path).expect("test database");
        source
            .execute_batch(
                "CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT);
                 INSERT INTO sessions VALUES ('chat', 'Travel');
                 CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT,
                                       content TEXT, timestamp REAL, reasoning TEXT);
                 INSERT INTO messages VALUES (1, 'chat', 'user', 'Hello', 42, 'private');",
            )
            .expect("test conversation");
        drop(source);
        // Leave the SQLite page count intact and add a sparse tail.
        let size = 1434 * MIB as u64;
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("source")
            .set_len(size)
            .expect("resize");

        assert_eq!(discover(home), Ok(vec![Bot::Hermes]));
        assert_eq!(load(home, Bot::Hermes, false), Ok(vec![]));
        let bundle = load(home, Bot::Hermes, true).expect("preview");
        let files = records(&bundle);
        assert_eq!(files.len(), 1);
        let (name, bytes) = files[0];
        assert_eq!(name, "state.db");
        assert!(bytes.len() <= 64 * MIB);
        assert!(!bytes.windows(7).any(|part| part == b"private"));
        let mut preview = rusqlite::Connection::open_in_memory().expect("preview database");
        preview
            .deserialize_read_exact(rusqlite::MAIN_DB, bytes, bytes.len(), true)
            .expect("readable SQLite");
        let message: String = preview
            .query_row(
                "SELECT content FROM messages JOIN sessions ON sessions.id = messages.session_id
                 WHERE title = 'Travel' AND role = 'user'",
                [],
                |row| row.get(0),
            )
            .expect("reviewable conversation");
        assert_eq!(message, "Hello");
        assert_eq!(fs::metadata(path).expect("source").len(), size);
    }

    #[test]
    fn retained_wal_without_shared_memory_supplies_the_latest_history() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        let bot = home.join(".hermes");
        fs::create_dir(&bot).expect("bot");
        let source = rusqlite::Connection::open(home.join("source")).expect("source");
        source
            .execute_batch(
                "CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT);
                 CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT,
                                       content TEXT, timestamp REAL);
                 INSERT INTO sessions VALUES ('chat', 'Travel');
                 INSERT INTO messages VALUES (1, 'chat', 'user', 'old', 42);
                 PRAGMA journal_mode = WAL;
                 UPDATE messages SET content = 'latest';",
            )
            .expect("committed change in WAL");
        let db = bot.join("state.db");
        let wal = bot.join("state.db-wal");
        fs::copy(home.join("source"), &db).expect("database");
        fs::copy(home.join("source-wal"), &wal).expect("retained WAL");
        drop(source);
        let original = fs::read(&wal).expect("WAL bytes");

        for size in [
            fs::metadata(&db).expect("database").len(),
            1434 * MIB as u64,
        ] {
            fs::OpenOptions::new()
                .write(true)
                .open(&db)
                .expect("database")
                .set_len(size)
                .expect("resize");
            assert_eq!(load(home, Bot::Hermes, false), Ok(vec![]));
            let bundle = load(home, Bot::Hermes, true).expect("history");
            let files = records(&bundle);
            assert_eq!(files.len(), 1);
            let (name, bytes) = files[0];
            assert_eq!(name, "state.db");
            let mut preview = rusqlite::Connection::open_in_memory().expect("preview");
            preview
                .deserialize_read_exact(rusqlite::MAIN_DB, bytes, bytes.len(), true)
                .expect("readable SQLite");
            let content: String = preview
                .query_row("SELECT content FROM messages", [], |row| row.get(0))
                .expect("message");
            assert_eq!(content, "latest");
            assert_eq!(fs::read(&wal).expect("WAL"), original);
            assert_eq!(fs::metadata(&db).expect("database").len(), size);
            assert!(!bot.join("state.db-shm").exists());
        }

        fs::hard_link(&wal, home.join("alias")).expect("hard link");
        assert_eq!(load(home, Bot::Hermes, true), Err("journal"));
    }

    #[test]
    fn active_journals_and_oversize_sources_block_the_entire_requested_load() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let home = dir.path();
        put(home, ".hermes/SOUL.md");
        put(home, ".hermes/state.db");
        for journal in [".hermes/state.db-wal", ".hermes/state.db-journal"] {
            put(home, journal);
            assert_eq!(load(home, Bot::Hermes, true), Err("journal"));
            let docs = load(home, Bot::Hermes, false).expect("profile");
            assert_eq!(records(&docs), [("SOUL.md", DATA)]);
            fs::write(home.join(journal), []).expect("checkpoint");
        }
        let both = load(home, Bot::Hermes, true).expect("checkpointed history");
        assert_eq!(records(&both), [("SOUL.md", DATA), ("state.db", DATA)]);
        for (name, limit, history, error) in [
            ("state.db", 64, true, "database"),
            #[cfg(unix)]
            ("state.db", 8192, true, "large"),
            ("SOUL.md", 10, false, "large"),
        ] {
            fs::File::create(home.join(".hermes").join(name))
                .expect("source")
                .set_len(limit * 1024 * 1024 + 1)
                .expect("resize");
            assert_eq!(load(home, Bot::Hermes, history), Err(error));
        }
    }
}
