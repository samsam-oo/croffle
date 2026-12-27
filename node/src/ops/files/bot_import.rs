//! The import picker may discover known sources, not browse arbitrary directories.

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt, OpenOptionsSyncExt};
use cap_std::fs::{Dir, OpenOptions};
use serde::Serialize;

use super::{Root, check_binary, directory, fault, single, validate};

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
        if folder.split('/').any(|name| {
            excluded(name) || name.starts_with('.') && !matches!(name, ".hermes" | ".openclaw")
        }) {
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
    let bytes = serde_json::to_vec(&scan.manifest).map_err(|_| "cannot encode bot import")?;
    if bytes.len() > 512 * 1024 {
        return Err("bot import manifest exceeds 512 KiB");
    }
    let size = bytes.len() as u64;
    Ok((bytes, size))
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
            if self.visited > 16_384 {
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
                let mut options = OpenOptions::new();
                options.read(true).follow(FollowSymlinks::No).nonblock(true);
                let file = dir.open_with(name, &options).map_err(fault)?;
                let meta = file.metadata().map_err(fault)?;
                if single(&meta).is_err() {
                    continue;
                }
                check_binary(dir, name, meta.len())?;
                if self.manifest.files.len() == 4096 {
                    return Err("bot import exceeds 4096 files");
                }
                self.manifest.files.push(Source {
                    path: path[self.prefix..].to_owned(),
                    size: meta.len(),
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
    use crate::ops::{Root, list_bot_import, read_bytes};
    use serde_json::{Value, json};
    use std::fs;

    fn put(root: &Root, path: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, "one").expect("file");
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
            assert!(list_bot_import(&root, "workspace", false).await.is_err());
        }
        for invalid in ["..", "profiles/..", "/root", "C:/", "sub\\folder", "NUL"] {
            assert!(list_bot_import(&root, invalid, true).await.is_err());
        }
        assert_eq!(manifest(&root, "", true).await, json!({"files": []}));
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
