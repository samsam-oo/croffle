//! The user's home folder as the shared folder.
//!
//! Unlike an ordinary folder, it also holds keys, settings, and programs.
//! [`Home::check`] keeps the file tools away from those. Bot import alone
//! may inspect recognized sources in a few hidden folders. Both checks
//! consider what the path really leads to: another letter
//! case, a short Windows name, or a link does not get around it. Links and
//! hard links are refused on top, as in every root (see [`crate::ops`]).
//!
//! It is a list of known places, not proof that nothing private is left, and
//! it limits only the file tools: a shell command or program reaches
//! whatever its user can.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::folder::{CREDENTIALS, Id, MISSING, UNSAFE, chain, contains, id, is_local};

const PROTECTED: &str = "hidden files, settings, keys, and programs in the home folder are off \
                         limits";

/// Entries of the home folder with settings or programs, in lower case. The
/// last ones are for Windows, where such files need no dot.
const TOP: [&str; 8] = [
    "library",
    "appdata",
    "applications",
    "bin",
    "vimfiles",
    "_netrc",
    "_vimrc",
    "_gvimrc",
];

/// The home folder and what in it is off limits.
#[derive(Debug)]
pub(crate) struct Home {
    /// Canonical.
    path: PathBuf,
    /// Known places of keys, settings, and programs. They may be missing,
    /// links, or outside the home folder.
    places: Vec<PathBuf>,
}

impl Home {
    /// The canonical home folder `path`, unless it is in one of `places` or
    /// holds one of `system`, which no one's own home does.
    pub(super) fn new(
        path: PathBuf,
        mut places: Vec<PathBuf>,
        system: impl IntoIterator<Item = PathBuf>,
    ) -> Result<Self, &'static str> {
        if path.parent().is_none() || !is_local(&path) {
            return Err(UNSAFE);
        }
        let homes = chain(&path).map_err(|_| UNSAFE)?;
        for place in system {
            match fs::canonicalize(&place).and_then(|place| chain(&place)) {
                Ok(place) if !contains(&homes, &place) => {}
                Err(error) if is_absent(&error) => {}
                _ => return Err(UNSAFE),
            }
        }
        places.extend(CREDENTIALS.iter().chain(&TOP).map(|name| path.join(name)));
        for place in &places {
            if let Some(place) = find(place).map_err(|_| UNSAFE)?
                && id(&place).is_ok_and(|id| homes.contains(&id))
            {
                return Err(UNSAFE);
            }
        }
        fs::read_dir(&path).map_err(|_| MISSING)?;
        Ok(Self { path, places })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file tools may use the file at `path`, which passed the
    /// checks every root has and need not exist.
    pub(crate) fn check(&self, path: &str) -> Result<(), &'static str> {
        let real = self.checked_path(path, false)?;
        self.protection()?.check(&real)
    }

    pub(crate) const BOT_FOLDERS: [&str; 3] = [".hermes", ".openclaw", ".openmanus"];

    /// Data folders of OpenMausBot. They hold keys and every bot, so only
    /// the exact places of a bot's sources are open, not the whole folder.
    const OPENMAUSBOT: [&str; 2] = [".openmausbot", ".openmausbot-server/data"];

    /// Snapshot protected identities and settings links once per discovery,
    /// manifest or chunk, not once per directory entry. The caller must
    /// restrict paths below the installation to the bot import layout.
    pub(crate) fn bot_import_check(
        &self,
    ) -> Result<impl Fn(&str) -> Result<(), &'static str> + '_, &'static str> {
        let protection = self.protection()?;
        Ok(move |path: &str| {
            let real = self.checked_path(path, true)?;
            protection.check(&real)
        })
    }

    fn checked_path(&self, path: &str, bot_import: bool) -> Result<PathBuf, &'static str> {
        let (folder, rest) = path.split_once('/').unwrap_or((path, ""));
        let installation = bot_import && Self::BOT_FOLDERS.contains(&folder);
        let openmausbot = bot_import
            && Self::OPENMAUSBOT.iter().any(|data| {
                path.strip_prefix(data)
                    .is_some_and(|rest| rest.is_empty() || is_openmausbot_source(rest))
            });
        // First as it was asked for, which tells nothing about the disk.
        if !openmausbot && is_private(Path::new(if installation { rest } else { path })) {
            return Err(PROTECTED);
        }
        let real = resolve(&self.path.join(path)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => "not found",
            ErrorKind::NotADirectory => "not a directory",
            ErrorKind::PermissionDenied => "permission denied",
            _ => "file access failed",
        })?;
        let inside = real.strip_prefix(&self.path).map_err(|_| PROTECTED)?;
        // A short name or link must never turn a layout match into a
        // different file in a hidden installation.
        let refused = if installation || openmausbot {
            inside != Path::new(path)
        } else {
            is_private(inside)
        };
        if refused {
            return Err(PROTECTED);
        }
        Ok(real)
    }

    fn protection(&self) -> Result<Protection, &'static str> {
        let mut places = self.linked().map_err(|_| PROTECTED)?;
        for place in &self.places {
            if let Some(place) = find(place).map_err(|_| PROTECTED)? {
                places.push(place);
            }
        }
        let ids = places.iter().filter_map(|place| id(place).ok()).collect();
        Ok(Protection { places, ids })
    }

    /// Where the links lead that stand for settings: these are often kept
    /// together in an ordinary folder.
    fn linked(&self) -> io::Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        let hidden = CREDENTIALS.iter().filter(|name| name.starts_with('.'));
        for folder in std::iter::once("").chain(hidden.copied()) {
            let directory = self.path.join(folder);
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if is_absent(&error) => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_symlink()
                    && (!folder.is_empty() || is_private(Path::new(&entry.file_name())))
                    // A link that leads nowhere has nothing to protect.
                    && let Ok(target) = fs::read_link(entry.path())
                    && let Ok(target) = resolve(&directory.join(target))
                {
                    found.push(target);
                }
            }
        }
        Ok(found)
    }
}

struct Protection {
    places: Vec<PathBuf>,
    ids: HashSet<Id>,
}

impl Protection {
    fn check(&self, real: &Path) -> Result<(), &'static str> {
        for path in real.ancestors() {
            match id(path) {
                Ok(id) if !self.ids.contains(&id) => {}
                Err(error) if error.kind() == ErrorKind::NotFound && path == real => {}
                _ => return Err(PROTECTED),
            }
        }
        if self.places.iter().any(|place| is_named_after(real, place)) {
            return Err(PROTECTED);
        }
        Ok(())
    }
}

/// The canonical `path`. Of one that does not exist, only its folder has to.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    match (fs::canonicalize(path), path.parent(), path.file_name()) {
        (Err(error), Some(folder), Some(name)) if error.kind() == ErrorKind::NotFound => {
            Ok(fs::canonicalize(folder)?.join(name))
        }
        (resolved, ..) => resolved,
    }
}

/// Whether `path` is `place`, which may still have to be created, or a copy
/// or lock beside that file, such as `node.state.1.tmp`.
fn is_named_after(path: &Path, place: &Path) -> bool {
    let name = place.as_os_str().as_encoded_bytes();
    path.as_os_str()
        .as_encoded_bytes()
        .split_at_checked(name.len())
        .is_some_and(|(start, rest)| {
            start.eq_ignore_ascii_case(name)
                && (rest.is_empty() || rest[0] == b'.' && place.is_file())
        })
}

/// [`resolve`] for a place that need not be there.
fn find(place: &Path) -> io::Result<Option<PathBuf>> {
    match resolve(place) {
        Ok(place) => Ok(Some(place)),
        Err(error) if is_absent(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether the user's own programs cannot find anything there either.
fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::PermissionDenied
    )
}

/// Whether `path`, relative to the home folder, has a name that stands for
/// settings, keys, or programs.
fn is_private(path: &Path) -> bool {
    let mut names = path.iter().map(OsStr::to_string_lossy);
    let mut folder = String::new();
    let mut top = true;
    names.any(|name| {
        let name = name.to_ascii_lowercase();
        let private = name.trim_start_matches(is_ignored).starts_with('.')
            || name.ends_with(".app")
            || top && (TOP.contains(&name.as_str()) || name.starts_with("ntuser."))
            // PowerShell runs the profiles there. OneDrive may move Documents.
            || folder == "documents" && matches!(name.as_str(), "powershell" | "windowspowershell");
        top = false;
        folder = name;
        private
    })
}

/// Whether `rest`, the part of a path after an OpenMausBot data folder, is a
/// place where a bot's memory, note or skill is kept. Which of them are
/// that bot's and turned on is for the bot import to decide.
fn is_openmausbot_source(rest: &str) -> bool {
    let word = |name: &str| {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    let Some((id, file)) = rest
        .strip_prefix("/workspaces/")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    if !word(id) {
        return false;
    }
    if let Some(skill) = file
        .strip_prefix("skills/")
        .and_then(|file| file.strip_suffix("/SKILL.md"))
    {
        return match skill.strip_prefix(".revisions/") {
            Some(hash) => hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            None => word(skill),
        };
    }
    if let Some(note) = file
        .strip_prefix("memory/")
        .and_then(|file| file.strip_suffix(".md"))
    {
        return match note.strip_prefix("log/") {
            Some(day) => {
                day.len() == 10
                    && day.bytes().enumerate().all(|(i, b)| match i {
                        4 | 7 => b == b'-',
                        _ => b.is_ascii_digit(),
                    })
            }
            None => !note.is_empty() && !note.starts_with('.') && !note.contains('/'),
        };
    }
    file == "MEMORY.md"
}

/// Characters that HFS+ leaves out when it compares names.
fn is_ignored(c: char) -> bool {
    matches!(
        c,
        '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}'
    )
}

#[cfg(test)]
mod tests {
    use super::{Home, PROTECTED, UNSAFE};
    use crate::ops::{
        Root, discover_bot_import, discover_openmausbot, list_bot_import, read,
        read_bot_import_chunk, read_bytes, write,
    };
    use serde_json::{Value, json};
    use std::fs;
    use std::path::{Path, PathBuf};

    /// An empty home folder `me`, by its canonical path, in a directory of
    /// its own.
    fn home() -> (tempfile::TempDir, PathBuf) {
        let around = tempfile::tempdir().expect("tempdir");
        let home = around.path().canonicalize().expect("canonical").join("me");
        fs::create_dir(&home).expect("home");
        (around, home)
    }

    fn root(home: &Path, places: &[PathBuf]) -> Root {
        Root::home(Home::new(home.to_owned(), places.to_vec(), []).expect("home folder"))
    }

    fn put(path: PathBuf) -> PathBuf {
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(&path, "secret").expect("file");
        path
    }

    /// Checks that no file operation reaches `path`, whether it is there.
    async fn refused(root: &Root, path: &str) {
        assert_eq!(read(root, path).await, Err(PROTECTED), "{path}");
        assert_eq!(read_bytes(root, path, 0, 1).await, Err(PROTECTED), "{path}");
        assert_eq!(write(root, path, "x").await, Err(PROTECTED), "{path}");
    }

    #[tokio::test]
    async fn bot_import_reads_only_recognized_home_sources() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        let sources = [
            (".hermes", "memories/MEMORY.md"),
            (".openclaw", "workspace/SOUL.md"),
            (".openmanus", "app/prompt/manus.py"),
        ];
        for (folder, path) in sources {
            put(home.join(folder).join(path));
            put(home.join(folder).join(".env"));
            put(home.join(folder).join("unrelated/SOUL.md"));
        }
        put(home.join("OpenManus/app/prompt/manus.py"));
        put(home.join("Exports/Bot/SOUL.md"));
        put(home.join("Exports/.hermes/SOUL.md"));
        put(home.join(".ssh/SOUL.md"));
        let (bytes, _) = discover_bot_import(&root).await.expect("discover");
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).expect("discovery"),
            json!({
                "folders": [".hermes", ".openclaw", ".openmanus", "Exports/Bot", "OpenManus"],
                "truncated": false
            })
        );
        for (folder, path) in sources {
            let (bytes, _) = list_bot_import(&root, folder, false).await.expect("list");
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).expect("manifest"),
                json!({"files": [{"path": path, "size": 6}]})
            );
            assert_eq!(
                read_bot_import_chunk(&root, folder, path, false, None, 1, 2).await,
                Ok((b"ec".to_vec(), 6))
            );
            refused(&root, &format!("{folder}/{path}")).await;
        }
        for folder in [".ssh", ".HERMES", "Exports/.hermes", ".openclaw/workspace"] {
            assert!(list_bot_import(&root, folder, true).await.is_err());
            assert!(
                read_bot_import_chunk(&root, folder, "SOUL.md", true, None, 0, 1)
                    .await
                    .is_err()
            );
        }
        for path in [
            ".env",
            "unrelated/SOUL.md",
            "skills/../SOUL.md",
            "skills/.hidden/SKILL.md",
            "sessions/credentials.json",
            "sessions/NUL.json",
        ] {
            assert!(
                read_bot_import_chunk(&root, ".hermes", path, true, None, 0, 1)
                    .await
                    .is_err()
            );
        }
        assert!(
            read_bot_import_chunk(&root, "Exports/Bot", "SOUL.md", false, None, 0, 1)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn bot_import_checks_history_journals_and_protected_places_on_each_chunk() {
        let (_around, home) = home();
        let state = home.join(".openclaw/workspace/SOUL.md");
        let wal = home.join(".hermes/state.db-wal");
        let root = root(&home, &[state.clone(), home.join("private"), wal.clone()]);
        for folder in ["Library", "private"] {
            put(home.join(folder).join("SOUL.md"));
            assert_eq!(list_bot_import(&root, folder, false).await, Err(PROTECTED));
        }
        put(state);
        assert_eq!(
            list_bot_import(&root, ".openclaw", false).await,
            Err(PROTECTED)
        );
        assert_eq!(
            read_bot_import_chunk(&root, ".openclaw", "workspace/SOUL.md", false, None, 0, 1).await,
            Err(PROTECTED)
        );
        put(home.join(".hermes/state.db"));
        let (bytes, _) = list_bot_import(&root, ".hermes", false)
            .await
            .expect("list");
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).expect("manifest"),
            json!({"files": []})
        );
        let read_db =
            |history| read_bot_import_chunk(&root, ".hermes", "state.db", history, None, 0, 1);
        assert!(read_db(false).await.is_err());
        assert_eq!(read_db(true).await, Ok((vec![b's'], 6)));
        // Even an empty WAL is off limits when the name holds pairing state.
        fs::write(&wal, []).expect("empty WAL");
        assert_eq!(
            list_bot_import(&root, ".hermes", true).await,
            Err("state.db has an active journal")
        );
        assert_eq!(read_db(true).await, Err("state.db has an active journal"));
        put(wal);
        assert_eq!(read_db(true).await, Err("state.db has an active journal"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_preview_does_not_bypass_new_home_protections() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        let db = home.join(".hermes/state.db");
        fs::create_dir(home.join(".hermes")).expect("installation");
        rusqlite::Connection::open(&db).expect("database").execute_batch(
            "CREATE TABLE sessions(id TEXT PRIMARY KEY);
             CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT);
             INSERT INTO sessions VALUES('a');
             INSERT INTO messages VALUES(1, 'a', 'user', 'example');"
        ).expect("chat");
        fs::File::options()
            .write(true)
            .open(&db)
            .expect("open")
            .set_len(65 * 1024 * 1024)
            .expect("sparse padding");
        let journal = home.join(".hermes/state.db-journal");
        fs::write(&journal, [0; 512]).expect("inactive PERSIST");
        refused(&root, ".hermes/state.db").await;
        for (target, error) in [
            (&journal, "state.db has an active journal"),
            (&db, PROTECTED),
        ] {
            let (bytes, _) = list_bot_import(&root, ".hermes", true)
                .await
                .expect("preview");
            let manifest: Value = serde_json::from_slice(&bytes).expect("manifest");
            let token = manifest["files"][0]["snapshot"].as_str().expect("token");
            std::os::unix::fs::symlink(target, home.join(".profile")).expect("settings link");
            assert_eq!(
                read_bot_import_chunk(&root, ".hermes", "state.db", true, Some(token), 0, 1).await,
                Err(error)
            );
            fs::remove_file(home.join(".profile")).expect("remove link");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn bot_import_refuses_links_and_newly_linked_settings() {
        use std::os::unix::fs::symlink;
        let (_around, home) = home();
        let root = root(&home, &[]);
        let file = put(home.join(".hermes/SOUL.md"));
        list_bot_import(&root, ".hermes", false)
            .await
            .expect("list");
        symlink(&file, home.join(".profile")).expect("settings link");
        fs::hard_link(put(home.join("keys")), home.join(".hermes/MEMORY.md")).expect("hard link");
        symlink("MEMORY.md", home.join(".hermes/IDENTITY.md")).expect("file link");
        symlink(".hermes", home.join(".openclaw")).expect("folder link");
        for (folder, path) in [
            (".hermes", "SOUL.md"),
            (".hermes", "MEMORY.md"),
            (".hermes", "IDENTITY.md"),
            (".openclaw", "SOUL.md"),
        ] {
            assert!(
                read_bot_import_chunk(&root, folder, path, false, None, 0, 1)
                    .await
                    .is_err()
            );
        }
        let (bytes, _) = discover_bot_import(&root).await.expect("discover");
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).expect("discovery"),
            json!({"folders": [], "truncated": false})
        );
    }

    /// A fake bot `bot_a` with a personality, two notes and a reviewed skill
    /// in both data folders.
    fn openmausbots(home: &Path) -> [(&'static str, PathBuf); 2] {
        [
            (".openmausbot/bot_a", ".openmausbot"),
            (".openmausbot-server/bot_a", ".openmausbot-server/data"),
        ]
        .map(|(folder, data)| {
            let data = home.join(data);
            for path in [
                "bots.json",
                "config.json",
                "messages.db",
                "skill-state/bot_a/skills.json",
                "workspaces/bot_a/MEMORY.md",
                "workspaces/bot_a/memory/topic.md",
                "workspaces/bot_a/memory/threads/x.md",
                REVISION,
            ] {
                put(data.join(path));
            }
            let bots = json!([{"id": "bot_a", "name": "Fake Bird", "soul": "Sing"}]);
            fs::write(data.join("bots.json"), bots.to_string()).expect("bots");
            let hash = REVISION.split('/').nth(4);
            let skills = json!({"tool": {"enabled": true, "storageRevision": hash}});
            fs::write(
                data.join("skill-state/bot_a/skills.json"),
                skills.to_string(),
            )
            .expect("skills");
            (folder, data)
        })
    }

    const REVISION: &str = "workspaces/bot_a/skills/.revisions/\
                            0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/SKILL.md";

    async fn paths(root: &Root, folder: &str) -> Result<Vec<String>, &'static str> {
        let (bytes, _) = list_bot_import(root, folder, false).await?;
        let manifest: Value = serde_json::from_slice(&bytes).expect("manifest");
        let files = manifest["files"].as_array().expect("files");
        Ok(files
            .iter()
            .map(|file| file["path"].as_str().expect("path").to_owned())
            .collect())
    }

    #[tokio::test]
    async fn only_the_bot_import_reaches_openmausbot_and_only_its_sources() {
        let (_around, home) = home();
        let policy = Home::new(home.clone(), Vec::new(), []).expect("home folder");
        let check = policy.bot_import_check().expect("check");
        let root = root(&home, &[]);
        let installations = openmausbots(&home);
        let (bytes, _) = discover_openmausbot(&root).await.expect("discover");
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).expect("bots"),
            json!({
                "bots": [
                    {"folder": ".openmausbot/bot_a", "name": "Fake Bird"},
                    {"folder": ".openmausbot-server/bot_a", "name": "Fake Bird"}
                ],
                "truncated": false
            })
        );
        for (folder, data) in installations {
            assert_eq!(
                paths(&root, folder).await.expect("list"),
                [
                    "MEMORY.md",
                    "SOUL.md",
                    "memory/topic.md",
                    "skills/tool/SKILL.md"
                ]
            );
            assert_eq!(
                read_bot_import_chunk(&root, folder, "skills/tool/SKILL.md", false, None, 1, 2)
                    .await,
                Ok((b"ec".to_vec(), 6))
            );
            let data = data.strip_prefix(&home).expect("inside").to_str();
            let data = data.expect("name");
            let files = [
                "bots.json",
                "config.json",
                "messages.db",
                "skill-state/bot_a/skills.json",
                "workspaces/bot_a/MEMORY.md",
                "workspaces/bot_a/memory/topic.md",
                REVISION,
            ];
            for path in files {
                refused(&root, &format!("{data}/{path}")).await;
            }
            for path in ["MEMORY.md", "SOUL.md"] {
                refused(&root, &format!("{folder}/{path}")).await;
            }
            for path in &files[4..] {
                assert_eq!(check(&format!("{data}/{path}")), Ok(()), "{path}");
            }
            for path in files[..4].iter().chain(&[
                "workspaces",
                "workspaces/bot_a",
                "workspaces/bot_a/memory/threads/x.md",
                "workspaces/bot_a/skills/.revisions",
                "workspaces/.hidden/MEMORY.md",
            ]) {
                assert_eq!(check(&format!("{data}/{path}")), Err(PROTECTED), "{path}");
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn openmausbot_sources_that_are_links_or_protected_are_refused() {
        use std::os::unix::fs::symlink;
        let (_around, home) = home();
        let root = root(&home, &[home.join(".openmausbot-server")]);
        let [(folder, data), (server, _)] = openmausbots(&home);
        assert_eq!(paths(&root, server).await, Err(PROTECTED));
        let workspace = data.join("workspaces/bot_a");
        let chunk =
            async |path: &str| read_bot_import_chunk(&root, folder, path, false, None, 0, 1).await;
        let secret = put(home.join("keys"));
        symlink(&secret, workspace.join("memory/link.md")).expect("file link");
        fs::hard_link(&secret, workspace.join("memory/hard.md")).expect("hard link");
        assert_eq!(
            paths(&root, folder).await.expect("list"),
            [
                "MEMORY.md",
                "SOUL.md",
                "memory/topic.md",
                "skills/tool/SKILL.md"
            ]
        );
        assert_eq!(
            chunk("memory/link.md").await,
            Err("invalid bot import source")
        );
        assert_eq!(
            chunk("memory/hard.md").await,
            Err("files with several hard links are not allowed")
        );
        // A settings link protects its target from the next chunk on.
        assert_eq!(chunk("MEMORY.md").await, Ok((b"s".to_vec(), 6)));
        symlink(workspace.join("MEMORY.md"), home.join(".profile")).expect("settings link");
        assert_eq!(chunk("MEMORY.md").await, Err(PROTECTED));
        fs::remove_file(home.join(".profile")).expect("remove link");
        // A link in any folder on the way, up to the installation itself.
        for (link, path) in [
            (workspace.join("skills/.revisions"), "skills/tool/SKILL.md"),
            (workspace.join("memory"), "memory/topic.md"),
            (workspace, "MEMORY.md"),
            (data, "SOUL.md"),
        ] {
            chunk(path).await.expect("before the link");
            let moved = home.join("moved");
            fs::rename(&link, &moved).expect("move");
            symlink(&moved, &link).expect("folder link");
            assert!(chunk(path).await.is_err(), "{path}");
            fs::remove_file(&link).expect("remove link");
            fs::rename(&moved, &link).expect("move back");
        }
    }

    #[tokio::test]
    async fn ordinary_files_are_read_and_written() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        for path in [
            "notes.txt",
            "Documents/report.md",
            "code/library/bin/tool.rs",
            "code/applications/application.txt",
        ] {
            put(home.join(path));
            assert_eq!(read(&root, path).await, Ok("secret".to_owned()), "{path}");
            assert_eq!(
                read_bytes(&root, path, 1, 2).await,
                Ok((b"ec".to_vec(), 6)),
                "{path}"
            );
            write(&root, path, "new").await.expect("overwrite");
            assert_eq!(fs::read(home.join(path)).expect("file"), b"new", "{path}");
        }
        write(&root, "Documents/new.md", "x").await.expect("create");
        assert_eq!(read(&root, "missing.txt").await, Err("not found"));
        assert_eq!(write(&root, "missing/a", "x").await, Err("not found"));
        assert_eq!(read(&root, "notes.txt/a").await, Err("not a directory"));
    }

    #[tokio::test]
    async fn settings_keys_and_programs_are_off_limits() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        for path in [
            ".zshrc",
            ".ssh/id_ed25519",
            "code/project/.env",
            "code/project/.git/hooks/pre-commit",
            "Library/LaunchAgents/a.plist",
            "Library/CloudStorage/drive/a.txt",
            "LIBRARY/a.txt",
            "AppData/Roaming/a.txt",
            "Applications/croffle.app/Contents/MacOS/croffle",
            "Desktop/croffle.app/Contents/MacOS/croffle",
            "Desktop/Other.APP/Contents/Info.plist",
            "bin/tool",
            "NTUSER.DAT",
            "_netrc",
            "Documents/PowerShell/profile.ps1",
            "OneDrive/Documents/WindowsPowerShell/profile.ps1",
            "\u{200c}.zshenv",
        ] {
            refused(&root, path).await;
            let file = put(home.join(path));
            refused(&root, path).await;
            assert_eq!(fs::read(file).expect("file"), b"secret", "{path}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn browser_programs_named_by_environment_are_off_limits() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        const CHILD: &str = "CROFFLE_TEST_BROWSER_PROGRAM_HOME";
        if let Some(home) = std::env::var_os(CHILD) {
            let home = PathBuf::from(home);
            let root = super::super::folder::standalone_home(&home.join(".croffle/node"))
                .expect("protected home");
            assert_eq!(
                write(&root, "tools/browser", "replacement").await,
                Err(PROTECTED)
            );
            assert_eq!(
                fs::read(home.join("tools/browser")).expect("unchanged program"),
                b"original"
            );
            write(&root, "tools/notes", "ordinary file")
                .await
                .expect("other files beside the program remain usable");
            return;
        }

        let (_around, home) = home();
        let program = put(home.join("tools/browser"));
        fs::write(&program, "original").expect("program");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("executable");
        for variable in ["CROFFLE_AGENT_BROWSER", "AGENT_BROWSER_EXECUTABLE_PATH"] {
            let output = Command::new(std::env::current_exe().expect("test binary"))
                .arg("--exact")
                .arg("managed::home::tests::browser_programs_named_by_environment_are_off_limits")
                .arg("--nocapture")
                .env_clear()
                .env("HOME", &home)
                .env(CHILD, &home)
                .env(variable, &program)
                .output()
                .expect("isolated home test");
            assert!(
                output.status.success(),
                "{variable}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[tokio::test]
    async fn known_places_are_off_limits_wherever_they_are() {
        let (_around, home) = home();
        let kept = put(home.join("work/keys/token"));
        let file = home.join("work/kube.yaml");
        let root = root(&home, &[home.join("work/keys"), file]);
        refused(&root, "work/keys/token").await;
        refused(&root, "work/keys/new").await;
        // Not there yet, and then it is.
        refused(&root, "work/kube.yaml").await;
        refused(&root, "work/Kube.yaml").await;
        put(home.join("work/kube.yaml"));
        refused(&root, "work/kube.yaml").await;
        refused(&root, "work/kube.yaml.1.tmp").await;
        assert_eq!(fs::read(kept).expect("file"), b"secret");
        write(&root, "work/other", "x").await.expect("beside it");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn links_reveal_and_reach_nothing() {
        use std::os::unix::fs::symlink;
        let (_around, home) = home();
        let root = root(&home, &[]);
        put(home.join(".ssh/id"));
        put(home.join("dotfiles/zshrc"));
        put(home.join("dotfiles/fish/config.fish"));
        put(home.join("dotfiles/README"));
        fs::create_dir(home.join(".config")).expect("folder");
        // Settings kept in an ordinary folder, one of them not there.
        symlink("dotfiles/zshrc", home.join(".zshrc")).expect("link");
        symlink("dotfiles/profile", home.join(".profile")).expect("link");
        symlink("../dotfiles/fish", home.join(".config/fish")).expect("link");
        symlink(".loop", home.join(".loop")).expect("link");
        refused(&root, "dotfiles/zshrc").await;
        refused(&root, "dotfiles/profile").await;
        refused(&root, "dotfiles/fish/config.fish").await;
        assert!(!home.join("dotfiles/profile").exists());
        assert_eq!(
            read(&root, "dotfiles/README").await,
            Ok("secret".to_owned())
        );
        // Harmless names that lead to a hidden folder, and out of the home.
        symlink(".ssh", home.join("keys")).expect("link");
        symlink("/", home.join("disk")).expect("link");
        refused(&root, "keys/id").await;
        refused(&root, "disk/etc/hosts").await;
        // Every other link stays refused as in any root.
        symlink("dotfiles", home.join("plain")).expect("link");
        assert_eq!(
            read(&root, "plain/README").await,
            Err("symlinks are not allowed")
        );
        fs::hard_link(home.join(".ssh/id"), home.join("id")).expect("hard link");
        assert_eq!(
            read(&root, "id").await,
            Err("files with several hard links are not allowed")
        );
        assert!(write(&root, "id", "x").await.is_err());
        assert_eq!(fs::read(home.join(".ssh/id")).expect("file"), b"secret");
    }

    /// The names alone must not decide it.
    #[cfg(windows)]
    #[tokio::test]
    async fn short_names_do_not_get_around_it() {
        let (_around, home) = home();
        let root = root(&home, &[]);
        put(home.join(".sshkeys/id"));
        // A volume may be set not to make short names.
        if home.join("SSHKEY~1").exists() {
            refused(&root, "SSHKEY~1/id").await;
            refused(&root, "SSHKEY~1/new").await;
        }
    }

    #[test]
    fn a_home_that_is_not_one_users_own_is_refused() {
        let (around, home) = home();
        let new = |path: &Path, places: &[PathBuf], system: &[PathBuf]| {
            Home::new(path.to_owned(), places.to_vec(), system.to_vec()).err()
        };
        let around = around.path().canonicalize().expect("canonical");
        let disk = home.ancestors().last().expect("root");
        assert_eq!(new(&home, &[home.join("tools")], &[]), None);
        assert_eq!(new(disk, &[], &[]), Some(UNSAFE));
        for place in [&home, &around] {
            let places = std::slice::from_ref(place);
            assert_eq!(new(&home, places, &[]), Some(UNSAFE), "{place:?}");
        }
        let inside = std::slice::from_ref(&home);
        assert_eq!(new(&around, &[], inside), Some(UNSAFE));
        assert_eq!(new(&home, &[], &[around, home.join("missing")]), None);
    }
}
