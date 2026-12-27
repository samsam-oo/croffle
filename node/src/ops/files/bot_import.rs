//! The import picker may discover known sources, not browse arbitrary directories.

use std::collections::BTreeSet;

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, OpenOptions};
use serde::Serialize;

use super::{Root, check_binary, directory, fault, single, validate};

const MAX_ENTRIES: usize = 16_384;
const MAX_DIRECTORIES: usize = 512;
const MAX_FOLDERS: usize = 128;

#[derive(Default, Serialize)]
struct Discovery {
    folders: BTreeSet<String>,
    truncated: bool,
}

/// Only search for export roots two levels down. Inside an export, follow
/// the same sections as the manifest, stopping at the first usable source.
pub(in crate::ops) fn discover(root: &Root) -> Result<(Vec<u8>, u64), &'static str> {
    let dir = directory(root, "")?;
    let mut search = Search {
        root,
        entries_left: MAX_ENTRIES,
        directories_left: MAX_DIRECTORIES - 1, // Already opened the root.
        result: Discovery::default(),
    };
    search.visit(&dir, Section::Base, "");
    encode(&search.result)
}

struct Search<'a> {
    root: &'a Root,
    entries_left: usize,
    directories_left: usize,
    result: Discovery,
}

impl Search<'_> {
    fn permitted(&self, path: &str) -> bool {
        validate(path).is_ok()
            && self
                .root
                .home
                .as_ref()
                .is_none_or(|home| home.check(path).is_ok())
    }

    fn descend(&mut self, dir: &Dir, folder: &str, name: &str, section: Section) -> bool {
        if self.directories_left == 0 || self.entries_left == 0 {
            self.result.truncated = true;
            return false;
        }
        self.directories_left -= 1;
        let path = relative(folder, name);
        self.permitted(&path)
            && dir
                .open_dir_nofollow(name)
                .is_ok_and(|child| self.visit(&child, section, &path))
    }

    fn visit(&mut self, dir: &Dir, section: Section, folder: &str) -> bool {
        let Ok(entries) = dir.entries() else {
            return false;
        };
        let candidates = matches!(section, Section::Base) && !folder.contains('/');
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
                    found = self.permitted(&relative(folder, &name))
                        && matches!(source_size(dir, &name), Ok(Some(_)));
                    if found && !candidates {
                        break;
                    }
                }
                Some(next) if kind.is_dir() && !matches!(next, Section::File) => {
                    sections.push((name, next));
                }
                None if kind.is_dir()
                    && allowed_folder(&name)
                    && !crate::client::is_secret(&name) =>
                {
                    children.push(name);
                }
                _ => {}
            }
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
    if matches!(name, ".openclaw" | ".hermes")
        || ["hermes", "openclaw", "openmanus"]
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
    !excluded(name) && (!name.starts_with('.') || matches!(name, ".hermes" | ".openclaw"))
}

#[derive(Serialize)]
struct Source {
    path: String,
    size: u64,
}

#[derive(Default, Serialize)]
struct Manifest {
    files: Vec<Source>,
}

/// `folder` has passed the file tools' portable path validation, or is empty.
pub(in crate::ops) fn list(
    root: &Root,
    folder: &str,
    history: bool,
) -> Result<(Vec<u8>, u64), &'static str> {
    if !folder.is_empty() {
        if !folder.split('/').all(allowed_folder) {
            return Err("invalid bot import folder");
        }
        if let Some(home) = &root.home {
            home.check(folder)?;
        }
    }
    let dir = directory(root, folder)?;
    let mut path = folder.to_owned();
    if !path.is_empty() {
        path.push('/');
    }
    let mut scan = Scan {
        root,
        history,
        prefix: path.len(),
        visited: 0,
        manifest: Manifest::default(),
    };
    scan.visit(&dir, Section::Base, &mut path)?;
    scan.manifest
        .files
        .sort_unstable_by(|a, b| a.path.cmp(&b.path));
    encode(&scan.manifest)
}

fn encode(result: &impl Serialize) -> Result<(Vec<u8>, u64), &'static str> {
    let bytes = serde_json::to_vec(result).map_err(|_| "cannot encode bot import")?;
    if bytes.len() > 512 * 1024 {
        return Err("bot import manifest exceeds 512 KiB");
    }
    let size = bytes.len() as u64;
    Ok((bytes, size))
}

/// Inspect an opened handle for readability, type and link count on every
/// platform. Neither discovery nor listing reads any bytes from it.
fn source_size(dir: &Dir, name: &str) -> Result<Option<u64>, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No).nonblock(true);
    let file = dir.open_with(name, &options).map_err(fault)?;
    let meta = file.metadata().map_err(fault)?;
    if single(&meta).is_err() {
        return Ok(None);
    }
    check_binary(dir, name, meta.len())?;
    Ok(Some(meta.len()))
}

struct Scan<'a> {
    root: &'a Root,
    history: bool,
    prefix: usize,
    visited: usize,
    manifest: Manifest,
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
            let source = matches!(next, Section::File);
            if (source && !kind.is_file()) || (!source && !kind.is_dir()) {
                continue;
            }
            path.truncate(start);
            path.push_str(name);
            validate(path)?;
            if let Some(home) = &self.root.home {
                home.check(path)?;
            }
            if source {
                let Some(size) = source_size(dir, name)? else {
                    continue;
                };
                if self.manifest.files.len() == 4096 {
                    return Err("bot import exceeds 4096 files");
                }
                self.manifest.files.push(Source {
                    path: path[self.prefix..].to_owned(),
                    size,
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

#[derive(Clone, Copy)]
enum Section {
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
    fn child(self, name: &str, history: bool) -> Option<Self> {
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

fn excluded(name: &str) -> bool {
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

#[cfg(test)]
mod tests {
    use crate::ops::{Root, discover_bot_import, list_bot_import, read_bytes};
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
            Err("state.db is larger than 64 MiB")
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
