//! Local import has four fixed entry points. Never enumerate the home directory
//! or resolve a path supplied by the webview.

#[path = "../../../node/src/ops/files/bot_layout.rs"]
mod bot_layout;
#[path = "../../../node/src/ops/files/hermes.rs"]
mod hermes;
#[path = "../../../node/src/ops/files/hermes_journal.rs"]
mod hermes_journal;
#[path = "../../../node/src/ops/files/hermes_vfs.rs"]
mod hermes_vfs;

use std::io::{self, Read};
use std::path::Path;

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use serde::{Deserialize, Serialize};

use bot_layout::Section;

const MIB: usize = 1024 * 1024;
const MAX_DATABASE: u64 = 64 * MIB as u64;
const MAX_DATABASE_SOURCE: u64 = 8 * 1024 * MIB as u64;
const MAX_ENTRIES: usize = 16_384;
const MAX_DISCOVERY_DIRS: usize = 512;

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
            Self::OpenManusHidden => "OpenManus (hidden installation)",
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
