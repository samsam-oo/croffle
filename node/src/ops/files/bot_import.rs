//! The import picker may discover known sources, not browse arbitrary directories.

#[path = "bot_layout.rs"]
mod bot_layout;
#[path = "openmausbot.rs"]
mod openmausbot;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use serde::Serialize;
use tokio::time::Instant;

use super::{
    FileStamp, MAX_RAW_DB, Root, check_size, chunk, directory, fault, hermes, hermes_journal,
    regular, single, validate,
};
use crate::managed::Home;
use bot_layout::{Section, excluded};
use openmausbot::Origin;

const MAX_ENTRIES: usize = 16_384;
const MAX_DIRECTORIES: usize = 512;
const MAX_FOLDERS: usize = 128;
const MAX_HERMES_DB: u64 = 8 * 1024 * 1024 * 1024;
const PREVIEW_IDLE: Duration = Duration::from_secs(300);
const EXPIRED: &str = "Hermes preview expired";

#[derive(Default, Serialize)]
struct Discovery {
    folders: BTreeSet<String>,
    truncated: bool,
}

type Check<'a> = dyn Fn(&str) -> Result<(), &'static str> + 'a;

fn checker(root: &Root) -> Result<impl Fn(&str) -> Result<(), &'static str> + '_, &'static str> {
    let home = root
        .home
        .as_deref()
        .map(Home::bot_import_check)
        .transpose()?;
    Ok(move |path: &str| {
        validate(path)?;
        if let Some(check) = &home {
            check(path)?;
        }
        Ok(())
    })
}

/// Only search for export roots two levels down. Inside an export, follow
/// the same sections as the manifest, stopping at the first usable source.
pub(in crate::ops) fn discover(root: &Root) -> Result<(Vec<u8>, u64), &'static str> {
    let dir = directory(root, "")?;
    let check = checker(root)?;
    let mut search = Search {
        root,
        check: &check,
        entries_left: MAX_ENTRIES,
        directories_left: MAX_DIRECTORIES - 1, // Already opened the root.
        result: Discovery::default(),
    };
    // Probe directly: a busy home can hit the directory enumeration
    // limit before we even see these names. Give each its own slice of
    // the budget, leaving at least half for visible exports.
    for folder in Home::BOT_FOLDERS.into_iter().chain(["OpenManus"]) {
        if dir.symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
            let reserve_entries = search.entries_left - MAX_ENTRIES / 8;
            let reserve_dirs = search.directories_left - MAX_DIRECTORIES / 8;
            search.entries_left = MAX_ENTRIES / 8;
            search.directories_left = MAX_DIRECTORIES / 8;
            search.descend(&dir, "", folder, Section::Base);
            search.entries_left += reserve_entries;
            search.directories_left += reserve_dirs;
        }
    }
    search.visit(&dir, Section::Base, "");
    encode(&search.result)
}

struct Search<'a> {
    root: &'a Root,
    check: &'a Check<'a>,
    entries_left: usize,
    directories_left: usize,
    result: Discovery,
}

impl Search<'_> {
    fn descend(&mut self, dir: &Dir, folder: &str, name: &str, section: Section) -> bool {
        if self.directories_left == 0 || self.entries_left == 0 {
            self.result.truncated = true;
            return false;
        }
        self.directories_left -= 1;
        let path = relative(folder, name);
        (self.check)(&path).is_ok()
            && dir
                .open_dir_nofollow(name)
                .is_ok_and(|child| self.visit(&child, section, &path))
    }

    fn visit(&mut self, dir: &Dir, section: Section, folder: &str) -> bool {
        let Ok(entries) = dir.entries() else {
            return false;
        };
        let candidates = matches!(section, Section::Base)
            && !folder.contains('/')
            && !Home::BOT_FOLDERS.contains(&folder);
        let mut children = Vec::new();
        let mut sections = Vec::new();
        let mut found = false;
        for (index, entry) in entries.enumerate() {
            // Don't let one large directory use the entire search budget.
            if index == 4096 || self.entries_left == 0 {
                self.result.truncated = true;
                break;
            }
            self.entries_left -= 1;
            let Ok(entry) = entry else { continue };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let next = section.child(&name, true);
            if next.is_some() && found || next.is_none() && !candidates {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            match next {
                Some(Section::File) if kind.is_file() => {
                    // A generic database name alone isn't an agent marker.
                    if name == "state.db" && !self.hermes(folder) {
                        continue;
                    }
                    found = (self.check)(&relative(folder, &name)).is_ok()
                        && matches!(source(dir, &name), Ok(Some(_)));
                    if found && !candidates {
                        break;
                    }
                }
                Some(next) if kind.is_dir() && !matches!(next, Section::File) => {
                    sections.push((name, next));
                }
                None if kind.is_dir()
                    && allowed_folder(&name)
                    && !(folder.is_empty() && name == "OpenManus")
                    && !crate::client::is_secret(&name) =>
                {
                    children.push(name);
                }
                _ => {}
            }
        }

        // Check profile sections before potentially large skill and log
        // trees, regardless of filesystem enumeration order.
        if matches!(section, Section::Base) {
            sections.sort_unstable_by_key(|(_, section)| {
                !matches!(
                    section,
                    Section::Workspace | Section::Memories | Section::App
                )
            });
        }
        // Never report workspace, skills, individual agent IDs, etc. as
        // other bots: their files belong to this export.
        let found = found
            || sections
                .into_iter()
                .any(|(name, next)| self.descend(dir, folder, &name, next));
        if !matches!(section, Section::Base) {
            return found;
        }
        if found {
            if self.result.folders.len() == MAX_FOLDERS {
                self.result.truncated = true;
                self.directories_left = 0;
                return true;
            }
            self.result.folders.insert(folder.to_owned());
        }
        children.sort_unstable_by_key(|name| priority(name));
        for name in children {
            self.descend(dir, folder, &name, Section::Base);
        }
        found
    }

    fn hermes(&self, folder: &str) -> bool {
        let name = if folder.is_empty() {
            self.root.file_name().and_then(|name| name.to_str())
        } else {
            folder.rsplit('/').next()
        };
        name.is_some_and(|name| name == ".hermes" || name.eq_ignore_ascii_case("hermes"))
    }
}

fn priority(name: &str) -> u8 {
    if ["hermes", "openclaw", "openmanus"]
        .iter()
        .any(|agent| name.eq_ignore_ascii_case(agent))
    {
        0
    } else if name.eq_ignore_ascii_case("exports") || name.eq_ignore_ascii_case("botexport") {
        1
    } else if name.eq_ignore_ascii_case("documents") || name.eq_ignore_ascii_case("downloads") {
        2
    } else {
        3
    }
}

fn relative(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

fn allowed_folder(name: &str) -> bool {
    !excluded(name) && !name.starts_with('.')
}

fn import_folder(folder: &str) -> bool {
    Home::BOT_FOLDERS.contains(&folder) || folder.split('/').all(allowed_folder)
}

#[derive(Default, Serialize)]
struct OpenMausBots {
    bots: Vec<OpenMausBot>,
    truncated: bool,
}

#[derive(Serialize)]
struct OpenMausBot {
    folder: String,
    name: String,
}

/// Kept apart from [`discover`]: older engines reject its whole answer when
/// it names a folder they don't know.
pub(in crate::ops) fn discover_openmausbot(root: &Root) -> Result<(Vec<u8>, u64), &'static str> {
    directory(root, "")?;
    let check = checker(root)?;
    let mut result = OpenMausBots::default();
    for (installation, data) in openmausbot::INSTALLATIONS {
        // A missing or broken installation or bot must not hide the others.
        let Ok(dir) = openmausbot_data(root, &check, data) else {
            continue;
        };
        for mut bot in openmausbot::bots(&dir).unwrap_or_default() {
            let folder = relative(installation, &bot.id);
            let name = std::mem::take(&mut bot.name);
            if validate(&folder).is_err()
                || !openmausbot_sources(&dir, bot).is_ok_and(|sources| {
                    sources.iter().any(|source| {
                        matches!(origin_size(root, &check, data, &source.origin), Ok(Some(_)))
                    })
                })
            {
                continue;
            }
            if result.bots.len() == MAX_FOLDERS {
                result.truncated = true;
                return encode(&result);
            }
            result.bots.push(OpenMausBot { folder, name });
        }
    }
    encode(&result)
}

fn openmausbot_data(root: &Root, check: &Check, data: &str) -> Result<Dir, &'static str> {
    check(data)?;
    directory(root, data)
}

/// A name the engine can't accept would make it reject the whole manifest.
fn openmausbot_sources(
    data: &Dir,
    bot: openmausbot::Bot,
) -> Result<Vec<openmausbot::Source>, &'static str> {
    let mut sources = openmausbot::sources(data, bot)?;
    sources.retain(|source| validate(&source.path).is_ok());
    Ok(sources)
}

fn openmausbot_bot(
    root: &Root,
    check: &Check,
    data: &str,
    id: &str,
) -> Result<Vec<openmausbot::Source>, &'static str> {
    let dir = openmausbot_data(root, check, data)?;
    let bot = openmausbot::bots(&dir)?
        .into_iter()
        .find(|bot| bot.id == id)
        .ok_or("not found")?;
    openmausbot_sources(&dir, bot)
}

/// `None` for a file with several hard links, as in [`source`].
fn origin_size(
    root: &Root,
    check: &Check,
    data: &str,
    origin: &Origin,
) -> Result<Option<u64>, &'static str> {
    match origin {
        Origin::Text(text) => {
            let size = text.len() as u64;
            check_size("SOUL.md", size)?;
            Ok(Some(size))
        }
        Origin::File(file) => {
            let path = relative(data, file);
            check(&path)?;
            let (parent, name) = path.rsplit_once('/').ok_or("invalid bot import source")?;
            Ok(source(&directory(root, parent)?, name)?.map(|(_, meta)| meta.len()))
        }
    }
}

fn list_openmausbot(root: &Root, data: &str, id: &str) -> Result<(Vec<u8>, u64), &'static str> {
    let check = checker(root)?;
    let mut manifest = Manifest::default();
    for source in openmausbot_bot(root, &check, data, id)? {
        let Some(size) = origin_size(root, &check, data, &source.origin)? else {
            continue;
        };
        if manifest.files.len() == 4096 {
            return Err("bot import exceeds 4096 files");
        }
        manifest.files.push(Source {
            path: source.path,
            size,
            snapshot: None,
        });
    }
    manifest.encode()
}

fn read_openmausbot(
    root: &Root,
    data: &str,
    id: &str,
    path: &str,
    offset: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    let check = checker(root)?;
    let source = openmausbot_bot(root, &check, data, id)?
        .into_iter()
        .find(|source| source.path == path)
        .ok_or("invalid bot import source")?;
    match source.origin {
        Origin::Text(text) => {
            let size = text.len() as u64;
            check_size("SOUL.md", size)?;
            if offset > size {
                return Err("invalid file offset");
            }
            let rest = &text.as_bytes()[offset as usize..];
            Ok((rest[..length.min(rest.len())].to_vec(), size))
        }
        Origin::File(file) => read_source(root, &check, &relative(data, &file), offset, length),
    }
}

#[derive(Serialize)]
struct Source {
    path: String,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<String>,
}

#[derive(Default, Serialize)]
struct Manifest {
    files: Vec<Source>,
}

impl Manifest {
    fn encode(&mut self) -> Result<(Vec<u8>, u64), &'static str> {
        self.files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        encode(self)
    }
}

/// `folder` has passed the file tools' portable path validation, or is empty.
pub(in crate::ops) fn list(
    root: &Root,
    folder: &str,
    history: bool,
) -> Result<(Vec<u8>, u64), &'static str> {
    if let Some((data, id)) = openmausbot::split(folder) {
        return list_openmausbot(root, data, id);
    }
    if !import_folder(folder) {
        return Err("invalid bot import folder");
    }
    let check = checker(root)?;
    if !folder.is_empty() {
        check(folder)?;
    }
    let dir = directory(root, folder)?;
    let mut path = folder.to_owned();
    if !path.is_empty() {
        path.push('/');
    }
    let mut scan = Scan {
        check: &check,
        history,
        prefix: path.len(),
        visited: 0,
        manifest: Manifest::default(),
        database: None,
    };
    scan.visit(&dir, Section::Base, &mut path)?;
    let mut manifest = scan.manifest;
    let Some((file, wal, stamp)) = scan.database else {
        return manifest.encode();
    };

    // Serialize projections as well as cache access: even concurrent loads
    // on the same root must not accumulate databases in memory.
    let mut slot = root.preview.blocking_lock();
    *slot = None;
    stamp.recheck(root, folder)?;
    let projected = hermes::preview(file, wal);
    stamp.recheck(root, folder)?;
    let bytes = projected?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| "file access failed")?;
    let token = format!("{:032x}", u128::from_ne_bytes(random));
    manifest.files.push(Source {
        path: "state.db".to_owned(),
        size: bytes.len() as u64,
        snapshot: Some(token.clone()),
    });
    let encoded = manifest.encode()?;
    *slot = Some(Preview::new(root, folder, token, stamp, bytes));
    Ok(encoded)
}

struct Stamp {
    database: FileStamp,
    journals: hermes_journal::Stamp,
}

impl Stamp {
    // Reopen from the root, not just from the original parent: a whole
    // installation can be moved, replaced or newly protected.
    fn recheck(&self, root: &Root, folder: &str) -> Result<(), &'static str> {
        let check = checker(root)?;
        if !folder.is_empty() {
            check(folder)?;
        }
        check(&relative(folder, "state.db"))?;
        let dir = directory(root, folder)?;
        regular(&dir.symlink_metadata("state.db").map_err(fault)?)?;
        let (_, meta) = source(&dir, "state.db")?.ok_or(EXPIRED)?;
        if self.database != FileStamp::new(&meta)? {
            return Err(EXPIRED);
        }
        let (_, journals) = hermes_journal::inspect(&dir, |name| check(&relative(folder, name)))?;
        if self.journals != journals {
            return Err("state.db has an active journal");
        }
        Ok(())
    }
}

pub(in crate::ops) struct Preview {
    folder: String,
    token: String,
    stamp: Stamp,
    bytes: Vec<u8>,
    expires: Instant,
    timer: tokio::task::JoinHandle<()>,
}

impl Preview {
    fn new(root: &Root, folder: &str, token: String, stamp: Stamp, bytes: Vec<u8>) -> Self {
        let expires = Instant::now() + PREVIEW_IDLE;
        // Don't retain the root (or bytes) while sleeping. One timer per
        // preview, rescheduled only if a chunk extended the idle deadline.
        let weak = Arc::downgrade(&root.preview);
        let timer = tokio::spawn(async move {
            let mut deadline = expires;
            loop {
                tokio::time::sleep_until(deadline).await;
                let Some(cache) = weak.upgrade() else { return };
                let mut slot = cache.lock().await;
                let Some(current) = slot.as_ref() else { return };
                deadline = current.expires;
                if deadline <= Instant::now() {
                    *slot = None;
                    return;
                }
            }
        });
        Self {
            folder: folder.to_owned(),
            token,
            stamp,
            bytes,
            expires,
            timer,
        }
    }

    fn read(
        root: &Root,
        folder: &str,
        token: &str,
        offset: u64,
        length: usize,
    ) -> Result<(Vec<u8>, u64), &'static str> {
        let mut slot = root.preview.blocking_lock();
        let preview = slot
            .as_mut()
            .filter(|p| p.folder == folder && p.token == token)
            .ok_or(EXPIRED)?;
        if preview.expires <= Instant::now() {
            *slot = None;
            return Err(EXPIRED);
        }
        if let Err(error) = preview.stamp.recheck(root, folder) {
            *slot = None;
            return Err(error);
        }
        let size = preview.bytes.len() as u64;
        if offset >= size {
            return Err("invalid file offset");
        }
        let start = offset as usize;
        let end = (start + length).min(preview.bytes.len());
        let bytes = if start == 0 && end == preview.bytes.len() {
            std::mem::take(&mut preview.bytes)
        } else {
            preview.bytes[start..end].to_vec()
        };
        if end as u64 == size {
            *slot = None;
        } else {
            preview.expires = Instant::now() + PREVIEW_IDLE;
        }
        Ok((bytes, size))
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.timer.abort();
    }
}

/// A manifest isn't an authorization token: recheck the complete layout,
/// home policy and file handle on every chunk.
pub(in crate::ops) async fn read_chunk(
    root: &Root,
    folder: &str,
    path: &str,
    history: bool,
    snapshot: Option<&str>,
    offset: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    if let Some(token) = snapshot {
        if !history || path != "state.db" || !import_folder(folder) {
            return Err("invalid bot import snapshot");
        }
        validate(&relative(folder, path))?;
        let root = root.clone();
        let folder = folder.to_owned();
        let token = token.to_owned();
        return crate::ops::blocking_bytes(move || {
            Preview::read(&root, &folder, &token, offset, length)
        })
        .await;
    }
    if let Some((data, id)) = openmausbot::split(folder) {
        let root = root.clone();
        let id = id.to_owned();
        let path = path.to_owned();
        return crate::ops::blocking_bytes(move || {
            read_openmausbot(&root, data, &id, &path, offset, length)
        })
        .await;
    }
    if !Home::BOT_FOLDERS.contains(&folder) {
        return Err("invalid bot import folder");
    }
    let section = path
        .split('/')
        .try_fold(Section::Base, |section, name| section.child(name, history));
    if !matches!(section, Some(Section::File)) {
        return Err("invalid bot import source");
    }
    let full = relative(folder, path);
    let root = root.clone();
    crate::ops::blocking_bytes(move || read_source(&root, &checker(&root)?, &full, offset, length))
        .await
}

fn read_source(
    root: &Root,
    check: &Check,
    path: &str,
    offset: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), &'static str> {
    check(path)?;
    let (parent, name) = path.rsplit_once('/').ok_or("invalid bot import source")?;
    chunk(&directory(root, parent)?, name, offset, length, |journal| {
        check(&relative(parent, journal))
    })
}

fn encode(result: &impl Serialize) -> Result<(Vec<u8>, u64), &'static str> {
    let bytes = serde_json::to_vec(result).map_err(|_| "cannot encode bot import")?;
    if bytes.len() > 512 * 1024 {
        return Err("bot import manifest exceeds 512 KiB");
    }
    let size = bytes.len() as u64;
    Ok((bytes, size))
}

/// Discovery checks only the handle. Inspect journals and enforce database
/// size limits only when the user explicitly requests history.
fn source(dir: &Dir, name: &str) -> Result<Option<(File, Metadata)>, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let file = dir.open_with(name, &options).map_err(fault)?;
    let meta = file.metadata().map_err(fault)?;
    if single(&meta).is_err() {
        return Ok(None);
    }
    if name != "state.db" {
        check_size(name, meta.len())?;
    }
    Ok(Some((file, meta)))
}

struct Scan<'a> {
    check: &'a Check<'a>,
    history: bool,
    prefix: usize,
    visited: usize,
    manifest: Manifest,
    database: Option<(File, Option<File>, Stamp)>,
}

impl Scan<'_> {
    fn visit(
        &mut self,
        dir: &Dir,
        section: Section,
        path: &mut String,
    ) -> Result<(), &'static str> {
        let start = path.len();
        for entry in dir.entries().map_err(fault)? {
            self.visited += 1;
            if self.visited > MAX_ENTRIES {
                return Err("bot import exceeds 16384 directory entries");
            }
            let entry = entry.map_err(fault)?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(next) = section.child(name, self.history) else {
                continue;
            };
            let kind = entry.file_type().map_err(fault)?;
            let is_source = matches!(next, Section::File);
            if (is_source && !kind.is_file()) || (!is_source && !kind.is_dir()) {
                continue;
            }
            path.truncate(start);
            path.push_str(name);
            (self.check)(path)?;
            if is_source {
                let Some((file, meta)) = source(dir, name)? else {
                    continue;
                };
                if self.manifest.files.len() + usize::from(self.database.is_some()) == 4096 {
                    return Err("bot import exceeds 4096 files");
                }
                if name == "state.db" {
                    if meta.len() > MAX_HERMES_DB {
                        return Err("state.db is larger than 8 GiB");
                    }
                    let folder = path[..start].trim_end_matches('/');
                    let (wal, journals) =
                        hermes_journal::inspect(dir, |name| (self.check)(&relative(folder, name)))?;
                    if meta.len() > MAX_RAW_DB || wal.is_some() || journals.has_persist() {
                        let stamp = Stamp {
                            database: FileStamp::new(&meta)?,
                            journals,
                        };
                        self.database = Some((file, wal, stamp));
                        continue;
                    }
                }
                self.manifest.files.push(Source {
                    path: path[self.prefix..].to_owned(),
                    size: meta.len(),
                    snapshot: None,
                });
            } else {
                let child = dir.open_dir_nofollow(name).map_err(fault)?;
                path.push('/');
                self.visit(&child, next, path)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::ops::{
        Root, discover_bot_import, discover_openmausbot, list_bot_import, read_bot_import_chunk,
        read_bytes,
    };
    use rusqlite::Connection;
    use serde_json::{Value, json};
    use std::fs;

    fn put(root: &Root, path: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, "one").expect("file");
    }

    async fn discovery(root: &Root) -> Value {
        let (bytes, size) = discover_bot_import(root).await.expect("discover");
        assert_eq!(size, bytes.len() as u64);
        serde_json::from_slice(&bytes).expect("folders")
    }

    #[tokio::test]
    async fn discovers_export_roots_not_their_individual_sections() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        for path in [
            "workspace/SOUL.md",
            "workspace/skills/tool/SKILL.md",
            "skills/tool/SKILL.md",
            "memories/MEMORY.md",
            "agents/main/sessions/a.jsonl",
            "sessions/messages.json",
            ".openclaw/workspace/IDENTITY.md",
            "Bell/soul.MD",
            "Bell/memories/MEMORY.md",
            "Exports/Bird/app/prompt/manus.py",
            "Exports/Notes/workspace/memory/2026-12-01.md",
            "My bots/Seoul/skills/code/git/skill.md",
            "My bots/Extra/Too deep/SOUL.md",
            "Other/skills/scripts/SKILL.md",
            "Other/USER.md",
            "Other/config/SOUL.md",
            "Hidden/.private/SOUL.md",
            ".OPENCLAW-copy/SOUL.md",
        ] {
            put(&root, path);
        }
        assert_eq!(
            discovery(&root).await,
            json!({
                "folders": ["", ".openclaw", "Bell", "Exports/Bird", "Exports/Notes", "My bots/Seoul"],
                "truncated": false
            })
        );
    }

    #[tokio::test]
    async fn discovers_history_only_exports_but_not_arbitrary_databases_or_credentials() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        for path in [
            "state.db",
            "Other/state.db",
            "Other/sessions/auth-profiles.jsonl",
            "Other/sessions/credentials.json",
            "Other/agents/main/sessions/sessions.json",
            ".hermes/state.db",
            "Exports/Hermes/state.db",
            "Active/.hermes/state.db",
            "Active/.hermes/state.db-wal",
            "Archive/Chats/agents/main/sessions/log.jsonl",
            "Conversations/sessions/one.json",
            "Saved/history.json",
        ] {
            put(&root, path);
        }
        assert_eq!(
            discovery(&root).await,
            json!({
                "folders": [".hermes", "Archive/Chats", "Conversations", "Exports/Hermes", "Saved"],
                "truncated": false
            })
        );
        let hermes = Root::new(root.join(".hermes"));
        assert_eq!(
            discovery(&hermes).await,
            json!({"folders": [""], "truncated": false})
        );
    }

    #[tokio::test]
    async fn discovery_prioritizes_conventional_locations_and_reports_partial_results() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        for index in 0..128 {
            put(&root, &format!("Bot {index}/SOUL.md"));
        }
        assert_eq!(discovery(&root).await["truncated"], false);
        put(&root, ".openclaw/workspace/SOUL.md");
        put(&root, "Exports/One/IDENTITY.md");
        let result = discovery(&root).await;
        let folders = result["folders"].as_array().expect("folders");
        assert_eq!(folders.len(), 128);
        assert!(folders.contains(&json!(".openclaw")));
        assert!(folders.contains(&json!("Exports/One")));
        assert_eq!(result["truncated"], true);
    }

    #[tokio::test]
    async fn large_skill_trees_do_not_hide_other_installations_or_visible_exports() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        for index in 0..super::MAX_DIRECTORIES {
            fs::create_dir_all(root.join(format!(".hermes/skills/{index}"))).expect("skill");
        }
        put(&root, ".openclaw/workspace/SOUL.md");
        put(&root, ".openmanus/app/prompt/manus.py");
        put(&root, "OpenManus/app/prompt/manus.py");
        put(&root, "Documents/BotExport/MEMORY.md");
        assert_eq!(
            discovery(&root).await,
            json!({
                "folders": [".openclaw", ".openmanus", "Documents/BotExport", "OpenManus"],
                "truncated": true
            })
        );
    }

    #[tokio::test]
    async fn discovery_bounds_work_even_when_folders_do_not_match() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        for index in 0..super::MAX_DIRECTORIES {
            fs::create_dir(root.join(format!("Other {index}"))).expect("unrelated folder");
        }
        put(&root, "Documents/BotExport/MEMORY.md");
        assert_eq!(
            discovery(&root).await,
            json!({"folders": ["Documents/BotExport"], "truncated": true})
        );
    }

    async fn manifest(root: &Root, folder: &str, history: bool) -> Value {
        let (bytes, size) = list_bot_import(root, folder, history).await.expect("list");
        assert_eq!(size, bytes.len() as u64);
        serde_json::from_slice(&bytes).expect("manifest")
    }

    #[tokio::test]
    async fn only_known_paths_are_relative_to_the_selected_folder() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let docs = [
            "SOUL.md",
            "app/prompt/manus.py",
            "memories/MEMORY.md",
            "skills/code/git/SKILL.md",
            "workspace/IDENTITY.md",
            "workspace/MEMORY.md",
            "workspace/memory/2026-12-01-notes.md",
            "workspace/skills/other/skill.MD",
        ];
        let history = [
            "agents/main/sessions/abc.jsonl",
            "conversations.json",
            "history.jsonl",
            "messages.json",
            "sessions/xyz.json",
            "sessions/xyz.jsonl",
            "state.db",
        ];
        for path in docs.into_iter().chain(history).chain([
            "USER.md",
            ".env",
            "auth.json",
            "backup/SOUL.md",
            "profiles/test/SOUL.md",
            "skills/git/scripts/SKILL.md",
            "skills/.git/SKILL.md",
            "skills/config/SKILL.md",
            "app/prompt/other.py",
            "workspace/memory/today.md",
            "workspace/state.db",
            "agents/main/sessions/sessions.json",
            "agents/main/sessions/auth-profiles.jsonl",
            "agents/main/sessions/abc.json",
            "agents/main/sessions/abc.jsonl.bak",
            "sessions/credentials.json",
            "sessions/CONFIG.json",
            "sessions/.hidden.jsonl",
            "sessions/openclaw.json",
            "sessions/user.jsonl",
            "sessions/other/messages.json",
        ]) {
            put(&root, &format!(".openclaw/{path}"));
        }
        assert_eq!(manifest(&root, "", true).await, json!({"files": []}));
        for enabled in [false, true] {
            let mut expected = docs.to_vec();
            if enabled {
                expected.extend(history);
            }
            expected.sort_unstable();
            let files: Vec<_> = expected
                .iter()
                .map(|path| json!({"path": path, "size": 3}))
                .collect();
            assert_eq!(
                manifest(&root, ".openclaw", enabled).await,
                json!({"files": files})
            );
        }
    }

    #[tokio::test]
    async fn explicit_folders_cannot_cross_boundaries_or_follow_links() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path().join("root"));
        for name in ["backup", "profiles", "credentials", ".private"] {
            put(&root, &format!("{name}/SOUL.md"));
            assert!(list_bot_import(&root, name, true).await.is_err());
        }
        let outside = dir.path().join("SOUL.md");
        fs::write(&outside, "private").expect("outside");
        fs::hard_link(&outside, root.join("MEMORY.md")).expect("hard link");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&outside, root.join("SOUL.md")).expect("link");
            symlink(dir.path(), root.join("workspace")).expect("link");
            symlink(dir.path(), root.join("External")).expect("link");
            put(&root, "bad:name/SOUL.md");
            assert!(list_bot_import(&root, "workspace", false).await.is_err());
        }
        for invalid in ["..", "profiles/..", "/root", "C:/", "sub\\folder", "NUL"] {
            assert!(list_bot_import(&root, invalid, true).await.is_err());
        }
        assert_eq!(manifest(&root, "", true).await, json!({"files": []}));
        assert_eq!(
            discovery(&root).await,
            json!({"folders": [], "truncated": false})
        );
    }

    fn write(root: &Root, path: &str, content: impl AsRef<[u8]>) {
        put(root, path);
        fs::write(root.join(path), content).expect("content");
    }

    async fn openmausbots(root: &Root) -> Value {
        let (bytes, size) = discover_openmausbot(root).await.expect("discover");
        assert_eq!(size, bytes.len() as u64);
        serde_json::from_slice(&bytes).expect("bots")
    }

    #[tokio::test]
    async fn openmausbots_are_offered_by_name_without_changing_the_old_discovery() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        put(&root, ".openclaw/workspace/SOUL.md");
        put(&root, "Exports/Bird/SOUL.md");
        let before = discover_bot_import(&root).await.expect("discover");
        assert_eq!(
            openmausbots(&root).await,
            json!({"bots": [], "truncated": false})
        );
        let desktop = json!([
            {"id": "bot_a", "name": "Fake\nBird", "soul": "Sing", "threads": [{"secret": 1}]},
            {"id": "empty", "name": "Fake Empty", "soul": " \n"},
            {"id": "../escape", "name": "Fake Escape", "soul": "x"},
            {"id": "NUL", "name": "Fake Device", "soul": "x"},
            {"id": "broken", "name": "Fake Broken", "soul": "x"},
            {"id": "linked", "name": "Fake Linked"},
            {"id": "notes", "name": ""}
        ]);
        write(&root, ".openmausbot/bots.json", desktop.to_string());
        put(&root, ".openmausbot/bots/empty/SOUL.md");
        put(&root, ".openmausbot/workspaces/empty/memory/threads/x.md");
        write(
            &root,
            ".openmausbot/skill-state/broken/skills.json",
            "not JSON",
        );
        put(&root, ".openmausbot/workspaces/broken/MEMORY.md");
        put(&root, ".openmausbot/workspaces/linked/other");
        fs::hard_link(
            root.join(".openmausbot/workspaces/linked/other"),
            root.join(".openmausbot/workspaces/linked/MEMORY.md"),
        )
        .expect("hard link");
        put(
            &root,
            ".openmausbot/workspaces/notes/memory/log/2026-01-02.md",
        );
        let server = json!([{"id": "bot_a", "name": "Fake Server", "soul": "Serve"}]);
        write(
            &root,
            ".openmausbot-server/data/bots.json",
            server.to_string(),
        );
        let served = json!({"folder": ".openmausbot-server/bot_a", "name": "Fake Server"});
        assert_eq!(
            openmausbots(&root).await,
            json!({
                "bots": [
                    {"folder": ".openmausbot/bot_a", "name": "FakeBird"},
                    {"folder": ".openmausbot/notes", "name": "notes"},
                    served
                ],
                "truncated": false
            })
        );
        assert_eq!(discover_bot_import(&root).await, Ok(before));

        write(&root, ".openmausbot/bots.json", "[{");
        assert_eq!(
            openmausbots(&root).await,
            json!({"bots": [served], "truncated": false})
        );
        let many: Vec<_> = (0..128)
            .map(|index| json!({"id": format!("bot{index}"), "soul": "x"}))
            .collect();
        write(&root, ".openmausbot/bots.json", json!(many).to_string());
        let result = openmausbots(&root).await;
        assert_eq!(result["bots"].as_array().map(Vec::len), Some(128));
        assert_eq!(result["truncated"], true);
    }

    #[tokio::test]
    async fn an_openmausbot_folder_reaches_only_the_sources_of_that_bot() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let revision = "0a".repeat(32);
        let unused = "0b".repeat(32);
        for (folder, data) in [
            (".openmausbot/bot_a", ".openmausbot"),
            (".openmausbot-server/bot_a", ".openmausbot-server/data"),
        ] {
            let bots = json!([
                {"id": "bot_b", "name": "Fake Other", "soul": "Other"},
                {"id": "bot_a", "name": "Fake Bird", "soul": "Sing é"}
            ]);
            write(&root, &format!("{data}/bots.json"), bots.to_string());
            write(
                &root,
                &format!("{data}/skill-state/bot_a/skills.json"),
                json!({
                    "reviewed": {"enabled": true, "storageRevision": revision},
                    "plain": {"enabled": true},
                    "off": {"enabled": false},
                    "off-reviewed": {"enabled": false, "storageRevision": unused},
                    "config": {"enabled": true},
                    "escape": {"enabled": true, "storageRevision": "../../../bot_b"}
                })
                .to_string(),
            );
            for path in [
                "bots/bot_a/SOUL.md",
                "config.json",
                "messages.db",
                "workspaces/bot_a/MEMORY.md",
                "workspaces/bot_a/USER.md",
                "workspaces/bot_a/memory/projects.md",
                "workspaces/bot_a/memory/.draft.md",
                "workspaces/bot_a/memory/data.json",
                "workspaces/bot_a/memory/log/2026-01-02.md",
                "workspaces/bot_a/memory/log/today.md",
                "workspaces/bot_a/memory/threads/x.md",
                "workspaces/bot_a/skills/plain/SKILL.md",
                "workspaces/bot_a/skills/plain/scripts/run.md",
                "workspaces/bot_a/skills/off/SKILL.md",
                "workspaces/bot_a/skills/unlisted/SKILL.md",
                "workspaces/bot_a/skills/config/SKILL.md",
                "workspaces/bot_b/MEMORY.md",
                "workspaces/bot_b/memory/other.md",
                "workspaces/bot_b/SKILL.md",
            ] {
                put(&root, &format!("{data}/{path}"));
            }
            for (hash, text) in [(&revision, "reviewed"), (&unused, "off")] {
                write(
                    &root,
                    &format!("{data}/workspaces/bot_a/skills/.revisions/{hash}/SKILL.md"),
                    text,
                );
            }
            #[cfg(unix)]
            for name in ["not:portable.md", "aux.md"] {
                put(&root, &format!("{data}/workspaces/bot_a/memory/{name}"));
            }
            for history in [false, true] {
                assert_eq!(
                    manifest(&root, folder, history).await,
                    json!({"files": [
                        {"path": "MEMORY.md", "size": 3},
                        {"path": "SOUL.md", "size": 7},
                        {"path": "memory/log/2026-01-02.md", "size": 3},
                        {"path": "memory/projects.md", "size": 3},
                        {"path": "skills/plain/SKILL.md", "size": 3},
                        {"path": "skills/reviewed/SKILL.md", "size": 8}
                    ]})
                );
            }
            let read = async |path: &str, offset, length| {
                read_bot_import_chunk(&root, folder, path, false, None, offset, length).await
            };
            // Any byte range, also within a character and at the end.
            for (offset, length, expected) in
                [(0, 6, &b"Sing \xc3"[..]), (6, 9, b"\xa9"), (7, 1, b"")]
            {
                assert_eq!(
                    read("SOUL.md", offset, length).await,
                    Ok((expected.to_vec(), 7))
                );
            }
            assert_eq!(read("SOUL.md", 8, 1).await, Err("invalid file offset"));
            assert_eq!(
                read("skills/reviewed/SKILL.md", 2, 3).await,
                Ok((b"vie".to_vec(), 8))
            );
            assert_eq!(
                read("memory/log/2026-01-02.md", 0, 9).await,
                Ok((b"one".to_vec(), 3))
            );
            for path in [
                "",
                "bots.json",
                "config.json",
                "messages.db",
                "state.db",
                "USER.md",
                "soul.md",
                "memory",
                "memory/.draft.md",
                "memory/data.json",
                "memory/not:portable.md",
                "memory/aux.md",
                "memory/log/today.md",
                "memory/threads/x.md",
                "memory/../MEMORY.md",
                "skills/off/SKILL.md",
                "skills/off-reviewed/SKILL.md",
                "skills/unlisted/SKILL.md",
                "skills/config/SKILL.md",
                "skills/escape/SKILL.md",
                "skills/plain/scripts/run.md",
                "../bot_b/MEMORY.md",
                "../../bots.json",
                "workspaces/bot_b/MEMORY.md",
                &format!("skills/.revisions/{revision}/SKILL.md"),
            ] {
                assert_eq!(
                    read(path, 0, 1).await,
                    Err("invalid bot import source"),
                    "{path}"
                );
            }
        }
        for folder in [
            ".openmausbot",
            ".openmausbot/",
            ".openmausbot/missing",
            ".openmausbot/bot.a",
            ".openmausbot/bot_a/memory",
            ".openmausbot/workspaces/bot_a",
            ".openmausbot-server",
            ".openmausbot-server/data",
            ".openmausbot-server/data/bot_a",
            ".OpenMausBot/bot_a",
            "Exports/.openmausbot/bot_a",
        ] {
            assert!(
                list_bot_import(&root, folder, false).await.is_err(),
                "{folder}"
            );
            let read = read_bot_import_chunk(&root, folder, "MEMORY.md", false, None, 0, 1);
            assert!(read.await.is_err(), "{folder}");
        }

        let memory = root.join(".openmausbot/workspaces/bot_a/MEMORY.md");
        fs::File::create(memory)
            .expect("file")
            .set_len(10 * 1024 * 1024 + 1)
            .expect("resize");
        let large = Err("file is larger than 10 MiB");
        let folder = ".openmausbot/bot_a";
        assert_eq!(list_bot_import(&root, folder, false).await, large);
        assert_eq!(
            read_bot_import_chunk(&root, folder, "MEMORY.md", false, None, 0, 1).await,
            large
        );
    }

    #[tokio::test]
    async fn a_legacy_openmausbot_skill_index_only_says_which_skills_are_on() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let folder = ".openmausbot/bot_a";
        let skills = ".openmausbot/workspaces/bot_a/skills";
        let bots = json!([{"id": "bot_a", "name": "Fake Bird"}]);
        write(&root, ".openmausbot/bots.json", bots.to_string());
        let revision = "0a".repeat(32);
        put(&root, &format!("{skills}/on/SKILL.md"));
        put(&root, &format!("{skills}/off/SKILL.md"));
        write(
            &root,
            &format!("{skills}/.revisions/{revision}/SKILL.md"),
            "revision",
        );
        let index = |on: bool| {
            json!({
                "on": {"enabled": on, "storageRevision": revision},
                "off": {"enabled": !on}
            })
            .to_string()
        };
        let read =
            async |path: &str| read_bot_import_chunk(&root, folder, path, false, None, 0, 9).await;
        let secure = ".openmausbot/skill-state/bot_a/skills.json";
        for (path, on, listed, unlisted) in [
            (&*format!("{skills}/skills.json"), true, "on", "off"),
            // The index out of the bot's reach wins once it exists.
            (secure, false, "off", "on"),
        ] {
            write(&root, path, index(on));
            let listed = format!("skills/{listed}/SKILL.md");
            assert_eq!(
                manifest(&root, folder, false).await,
                json!({"files": [{"path": listed, "size": 3}]})
            );
            assert_eq!(read(&listed).await, Ok((b"one".to_vec(), 3)));
            assert_eq!(
                read(&format!("skills/{unlisted}/SKILL.md")).await,
                Err("invalid bot import source")
            );
        }
        // Only there does a revision count.
        write(&root, secure, index(true));
        assert_eq!(
            read("skills/on/SKILL.md").await,
            Ok((b"revision".to_vec(), 8))
        );
    }

    fn database(root: &Root, folder: &str) -> std::path::PathBuf {
        let dir = root.join(folder);
        fs::create_dir_all(&dir).expect("installation");
        let path = dir.join("state.db");
        Connection::open(&path).expect("database").execute_batch(
            "CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT);
             CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL);
             CREATE TABLE unrelated(secret TEXT);
             INSERT INTO unrelated VALUES('private data');
             INSERT INTO sessions VALUES('a', 'Sample');
             INSERT INTO messages VALUES (1, 'a', 'user', 'Hello', 1700000000),
                                         (2, 'a', 'tool', 'not for review', 1700000001),
                                         (3, 'a', 'assistant', 'Hi', 1700000002);"
        ).expect("chat");
        path
    }

    fn large_database(root: &Root, folder: &str, bytes: u64) -> std::path::PathBuf {
        let path = database(root, folder);
        // SQLite records its page count in the header; add only sparse
        // padding beyond those pages, without altering the database.
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_len(bytes)
            .expect("sparse padding");
        path
    }

    async fn preview(root: &Root, folder: &str) -> (String, u64) {
        let result = manifest(root, folder, true).await;
        let db = &result["files"][0];
        let token = db["snapshot"].as_str().expect("token");
        let size = db["size"].as_u64().expect("preview size");
        assert_eq!(token.len(), 32);
        assert!(
            token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert!((1..=super::MAX_RAW_DB).contains(&size));
        assert_eq!(
            result,
            json!({"files": [{"path":"state.db", "size":size, "snapshot":token}]})
        );
        (token.to_owned(), size)
    }

    /// Capture an idle installation before SQLite checkpoints on final close.
    /// The test imports the retained pair without a writer or shared memory.
    fn retained_wal(root: &Root, folder: &str) {
        let fixture = tempfile::tempdir().expect("fixture");
        let source = Root::new(fixture.path());
        let db = Connection::open(database(&source, "")).expect("writer");
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
              INSERT INTO messages VALUES(4, 'a', 'user', 'Only in WAL', 1700000003);",
        )
        .expect("commit");
        let target = root.join(folder);
        fs::create_dir_all(&target).expect("installation");
        for name in ["state.db", "state.db-wal"] {
            fs::copy(source.join(name), target.join(name)).expect("retain");
        }
    }

    #[tokio::test]
    async fn retained_wal_is_projected_only_with_history_and_never_transferred_raw() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let folder = ".hermes";
        retained_wal(&root, folder);
        let installation = root.join(folder);
        let wal = installation.join("state.db-wal");
        let original = fs::read(&wal).expect("WAL");
        assert_eq!(discovery(&root).await["folders"], json!([folder]));
        assert_eq!(manifest(&root, folder, false).await, json!({"files": []}));
        for name in ["state.db", "state.db-wal"] {
            assert!(
                read_bot_import_chunk(&root, folder, name, true, None, 0, 1)
                    .await
                    .is_err()
            );
            assert!(
                read_bytes(&root, &format!("{folder}/{name}"), 0, 1)
                    .await
                    .is_err()
            );
        }
        for large in [false, true] {
            if large {
                fs::File::options()
                    .write(true)
                    .open(installation.join("state.db"))
                    .expect("open")
                    .set_len(1434 * 1024 * 1024)
                    .expect("sparse padding");
            }
            let (token, size) = preview(&root, folder).await;
            let (bytes, _) = read_bot_import_chunk(
                &root,
                folder,
                "state.db",
                true,
                Some(&token),
                0,
                size as usize,
            )
            .await
            .expect("projected history");
            let path = root.join("result.db");
            fs::write(&path, bytes).expect("transferred bytes");
            let db = Connection::open(path).expect("preview");
            let last: String = db
                .query_row(
                    "SELECT content FROM messages ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .expect("last message");
            assert_eq!(last, "Only in WAL");
            assert_eq!(fs::read(&wal).expect("unchanged WAL"), original);
            assert!(!installation.join("state.db-shm").exists());
        }
    }

    #[tokio::test]
    async fn replacing_only_the_wal_invalidates_an_in_progress_snapshot() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let folder = "Exports/Hermes";
        retained_wal(&root, folder);
        let (token, _) = preview(&root, folder).await;
        let read = |offset| {
            read_bot_import_chunk(&root, folder, "state.db", true, Some(&token), offset, 6)
        };
        assert_eq!(read(0).await.expect("first chunk").0, b"SQLite");
        let wal = root.join(folder).join("state.db-wal");
        let previous = root.join("previous");
        fs::rename(&wal, &previous).expect("move WAL");
        fs::copy(&previous, &wal).expect("replace WAL");
        assert_eq!(read(6).await, Err("state.db has an active journal"));
        assert_eq!(read(6).await, Err(super::EXPIRED));
    }

    #[tokio::test]
    async fn small_databases_are_discoverable_even_when_sidecars_are_unsafe() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let folder = ".hermes";
        database(&root, folder);
        for name in ["state.db-wal", "state.db-journal"] {
            let path = root.join(folder).join(name);
            fs::create_dir(&path).expect("directory in place of journal");
            assert_eq!(discovery(&root).await["folders"], json!([folder]));
            assert_eq!(manifest(&root, folder, false).await, json!({"files": []}));
            assert_eq!(
                list_bot_import(&root, folder, true).await,
                Err("state.db has an active journal")
            );
            fs::remove_dir(&path).expect("remove directory");
            fs::write(&path, [1; 512]).expect("malformed journal");
            assert_eq!(
                list_bot_import(&root, folder, true).await,
                Err("state.db has an active journal")
            );
            fs::remove_file(&path).expect("remove journal");
        }
        fs::write(root.join(folder).join("state.db-journal"), [0; 512]).expect("inactive PERSIST");
        let (token, _) = preview(&root, folder).await;
        assert_eq!(
            read_bot_import_chunk(&root, folder, "state.db", true, Some(&token), 0, 6)
                .await
                .expect("inactive rollback")
                .0,
            b"SQLite"
        );
    }

    #[tokio::test]
    async fn database_only_installation_transfers_a_clean_preview_and_discards_it_at_eof() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let folder = ".hermes";
        large_database(&root, folder, 1434 * 1024 * 1024);
        assert_eq!(
            discovery(&root).await,
            json!({"folders": [".hermes"], "truncated": false})
        );
        assert_eq!(manifest(&root, folder, false).await, json!({"files": []}));
        assert_eq!(
            read_bot_import_chunk(&root, folder, "state.db", true, None, 0, 1).await,
            Err("state.db is larger than 64 MiB")
        );
        let (token, size) = preview(&root, folder).await;
        let reader = root.clone();
        let read = |offset, length| {
            read_bot_import_chunk(
                &reader,
                folder,
                "state.db",
                true,
                Some(&token),
                offset,
                length,
            )
        };
        assert_eq!(read(size + 1, 1).await, Err("invalid file offset"));
        assert_eq!(read(0, 512 * 1024 + 1).await, Err("invalid file range"));
        let mut data = Vec::new();
        while (data.len() as u64) < size {
            let (bytes, total) = read(data.len() as u64, 4093).await.expect("chunk");
            assert_eq!(total, size);
            assert!(!bytes.is_empty() && bytes.len() <= 4093);
            data.extend(bytes);
        }
        assert_eq!(data.len() as u64, size);
        assert_eq!(read(0, 1).await, Err(super::EXPIRED));

        let path = dir.path().join("result.db");
        fs::write(&path, data).expect("transferred bytes");
        let db = Connection::open(path).expect("preview");
        let chat: (String, String) = db
            .query_row(
                "SELECT s.title, group_concat(m.role || ':' || m.content, ',' ORDER BY m.id)
             FROM messages m JOIN sessions s ON s.id = m.session_id GROUP BY s.id",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("chat");
        assert_eq!(
            chat,
            ("Sample".to_owned(), "user:Hello,assistant:Hi".to_owned())
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name='unrelated'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .expect("table count"),
            0
        );
    }

    #[tokio::test]
    async fn snapshot_is_bound_to_one_root_folder_history_and_listing() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let folder = "Exports/Hermes";
        large_database(&root, folder, super::MAX_HERMES_DB);
        let (old, _) = preview(&root, folder).await;
        let (token, _) = preview(&root, folder).await;
        assert_ne!(old, token);
        let independent = Root::new(dir.path());
        for (target, name, path, history, key) in [
            (&root, folder, "state.db", true, &old),
            (&independent, folder, "state.db", true, &token),
            (&root, ".hermes", "state.db", true, &token),
            (&root, "Exports/.hermes", "state.db", true, &token),
            (&root, folder, "state.db", false, &token),
            (&root, folder, "SOUL.md", true, &token),
        ] {
            assert!(
                read_bot_import_chunk(target, name, path, history, Some(key), 0, 1)
                    .await
                    .is_err()
            );
        }
        let read = || read_bot_import_chunk(&root, folder, "state.db", true, Some(&token), 0, 6);
        assert_eq!(read().await.expect("visible preview").0, b"SQLite");
        root.preview
            .lock()
            .await
            .as_mut()
            .expect("active preview")
            .expires = tokio::time::Instant::now();
        assert_eq!(read().await, Err(super::EXPIRED));
    }

    #[tokio::test]
    async fn preview_rechecks_journals_links_and_database_identity_on_every_chunk() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let path = large_database(&root, "", super::MAX_RAW_DB + 4096);
        let read = async |token: &str| {
            read_bot_import_chunk(&root, "", "state.db", true, Some(token), 0, 1).await
        };
        for journal in ["state.db-wal", "state.db-journal"] {
            let (token, _) = preview(&root, "").await;
            put(&root, journal);
            assert_eq!(read(&token).await, Err("state.db has an active journal"));
            assert_eq!(
                list_bot_import(&root, "", true).await,
                Err("state.db has an active journal")
            );
            fs::remove_file(root.join(journal)).expect("remove journal");
            assert_eq!(read(&token).await, Err(super::EXPIRED));
        }
        let (token, _) = preview(&root, "").await;
        fs::hard_link(&path, root.join("linked")).expect("hard link");
        assert!(read(&token).await.is_err());
        fs::remove_file(root.join("linked")).expect("remove link");
        let (token, _) = preview(&root, "").await;
        let file = fs::File::options().write(true).open(&path).expect("open");
        file.set_modified(std::time::SystemTime::UNIX_EPOCH)
            .expect("change timestamp");
        assert_eq!(read(&token).await, Err(super::EXPIRED));
        let (token, _) = preview(&root, "").await;
        file.set_len(super::MAX_RAW_DB + 8192).expect("change size");
        assert_eq!(read(&token).await, Err(super::EXPIRED));
        drop(file);
        let (token, _) = preview(&root, "").await;
        let meta = fs::metadata(&path).expect("original metadata");
        fs::rename(&path, root.join("original")).expect("move database");
        let replacement = fs::File::create(&path).expect("replace database");
        replacement.set_len(meta.len()).expect("same size");
        replacement
            .set_modified(meta.modified().expect("mtime"))
            .expect("same timestamp");
        drop(replacement);
        assert_eq!(read(&token).await, Err(super::EXPIRED));
    }

    #[tokio::test]
    async fn only_state_db_gets_the_larger_limit_and_requires_a_checkpoint() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = Root::new(dir.path());
        let limit = 64 * 1024 * 1024;
        let db = fs::File::create(root.join("state.db")).expect("database");
        db.set_len(limit).expect("resize");
        assert_eq!(
            read_bytes(&root, "state.db", limit - 1, 1).await,
            Ok((vec![0], limit))
        );
        put(&root, "state.db-wal");
        assert_eq!(manifest(&root, "", false).await, json!({"files": []}));
        assert_eq!(
            list_bot_import(&root, "", true).await,
            Err("state.db has an active journal")
        );
        assert_eq!(
            read_bytes(&root, "state.db", 0, 1).await,
            Err("state.db has an active journal")
        );
        fs::write(root.join("state.db-wal"), "").expect("checkpoint");
        assert_eq!(
            manifest(&root, "", true).await,
            json!({"files": [{"path":"state.db", "size":limit}]})
        );
        db.set_len(limit + 1).expect("resize");
        assert_eq!(
            list_bot_import(&root, "", true).await,
            Err("invalid Hermes database")
        );
        db.set_len(super::MAX_HERMES_DB + 1).expect("resize");
        assert_eq!(
            list_bot_import(&root, "", true).await,
            Err("state.db is larger than 8 GiB")
        );
        assert_eq!(
            read_bytes(&root, "state.db", 0, 1).await,
            Err("state.db is larger than 64 MiB")
        );
        fs::File::create(root.join("SOUL.md"))
            .expect("file")
            .set_len(10 * 1024 * 1024 + 1)
            .expect("resize");
        assert_eq!(
            list_bot_import(&root, "", false).await,
            Err("file is larger than 10 MiB")
        );
    }
}
