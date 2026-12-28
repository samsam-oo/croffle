//! Where the node keeps its state file.
//!
//! `CROFFLE_NODE_STATE`, when set and not empty, names the state file and
//! must be absolute; its directory must already exist. Otherwise the state
//! file is `node.state` in a per-user `croffle` directory:
//!
//! - Linux and other Unix: `$XDG_CONFIG_HOME/croffle` when that variable is
//!   an absolute path (a relative one is ignored, as the XDG base directory
//!   specification requires), else `$HOME/.config/croffle`;
//! - macOS: `$HOME/Library/Application Support/croffle`;
//! - Windows: `%LOCALAPPDATA%\croffle`.
//!
//! `pair` creates the missing directories below `$XDG_CONFIG_HOME`, `$HOME`,
//! or `%LOCALAPPDATA%`, which must exist. On Unix each new directory gets
//! mode 0700. On Windows the new directory gets a protected access list
//! that grants only the current user (see `acl`). An existing default
//! `croffle` directory must be a real directory, not a link or (on Windows)
//! a junction or other reparse point; the state file checks in
//! [`crate::client`] apply on top.
//!
//! What else a node keeps lies beside its state file, wherever that is; see
//! [`own_files`].

use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The override for the state file path.
pub const STATE_ENV: &str = "CROFFLE_NODE_STATE";

const FILE_NAME: &str = "node.state";
const DIR_NAME: &str = "croffle";

/// What the names of the other files add to that of the state file: the
/// background service's saved settings and its log (see [`crate::daemon`]),
/// and the lock of a running node.
pub(crate) const SETTINGS: &str = ".daemon";
pub(crate) const LOG: &str = ".log";
pub(crate) const LOCK: &str = ".lock";

/// The file beside `state` whose name adds `suffix`.
pub(crate) fn beside(state: &Path, suffix: &str) -> PathBuf {
    let mut path = state.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

/// The state file and everything beside it that is the node's own. The file
/// tools must not reach any of them.
pub(crate) fn own_files(state: PathBuf) -> [PathBuf; 4] {
    let [settings, log, lock] = [SETTINGS, LOG, LOCK].map(|suffix| beside(&state, suffix));
    [state, settings, log, lock]
}

/// The operating system family whose default location applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Unix,
    MacOs,
    Windows,
}

impl Platform {
    /// The platform this binary was built for.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Unix
    };
}

/// A resolved state file path.
#[derive(Debug, PartialEq, Eq)]
pub struct StatePath {
    file: PathBuf,
    /// For the default location, the existing directory below which `pair`
    /// may create the missing ones; `None` for an override.
    base: Option<PathBuf>,
}

impl StatePath {
    /// Resolves the state file path on `platform`, reading variables with
    /// `var`. An empty variable counts as unset.
    pub fn resolve(
        platform: Platform,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, String> {
        let var = |name: &str| {
            var(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        if let Some(file) = var(STATE_ENV) {
            if !file.is_absolute() || file.file_name().is_none() {
                return Err(format!("{STATE_ENV} must be an absolute file path"));
            }
            return Ok(Self { file, base: None });
        }
        let absolute = |name: &str| var(name).filter(|path| path.is_absolute());
        let (base, below): (PathBuf, &[&str]) = match platform {
            Platform::Unix => match absolute("XDG_CONFIG_HOME") {
                Some(config) => (config, &[][..]),
                None => (home(absolute("HOME"), "HOME")?, &[".config"][..]),
            },
            Platform::MacOs => (
                home(absolute("HOME"), "HOME")?,
                &["Library", "Application Support"][..],
            ),
            Platform::Windows => (home(absolute("LOCALAPPDATA"), "LOCALAPPDATA")?, &[][..]),
        };
        let mut file = base.clone();
        file.extend(below);
        file.push(DIR_NAME);
        file.push(FILE_NAME);
        Ok(Self {
            file,
            base: Some(base),
        })
    }

    /// The state file path from this process's environment.
    pub fn from_env() -> Result<Self, String> {
        Self::resolve(Platform::CURRENT, |name| std::env::var_os(name))
    }

    /// The state file path.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Whether this is the default location rather than an override.
    pub fn is_default(&self) -> bool {
        self.base.is_some()
    }

    /// Checks the default directory and, with `create`, makes the missing
    /// directories. An override is left to the state file checks.
    pub fn prepare(&self, create: bool) -> Result<(), String> {
        let Some(base) = &self.base else {
            return Ok(());
        };
        let Some(dir) = self.file.parent() else {
            return Err(format!("{STATE_ENV} must be an absolute file path"));
        };
        match fs::symlink_metadata(dir) {
            Ok(metadata) if metadata.is_dir() && !is_reparse(&metadata) => Ok(()),
            Ok(_) => Err(format!(
                "{} must be a directory, not a link or a file; move it away or set {STATE_ENV} \
                 to another absolute file path",
                dir.display()
            )),
            Err(error) if error.kind() == ErrorKind::NotFound && !create => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => create_private(base, dir),
            Err(_) => Err(format!("could not inspect {}", dir.display())),
        }
    }
}

/// The base directory, or what to do when its variable is unusable.
fn home(path: Option<PathBuf>, name: &str) -> Result<PathBuf, String> {
    path.ok_or_else(|| {
        format!(
            "{name} is not set to an absolute path, so there is no default state file; set \
             {STATE_ENV} to an absolute file path"
        )
    })
}

#[cfg(windows)]
fn is_reparse(metadata: &fs::Metadata) -> bool {
    crate::acl::is_reparse(metadata)
}

/// Symbolic links are already not directories in `symlink_metadata`.
#[cfg(not(windows))]
fn is_reparse(_: &fs::Metadata) -> bool {
    false
}

/// Creates `dir` and its missing parents below the existing `base`.
fn create_private(base: &Path, dir: &Path) -> Result<(), String> {
    if !fs::metadata(base).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(format!(
            "{} does not exist; create it or set {STATE_ENV} to an absolute file path",
            base.display()
        ));
    }
    make_private_dir(dir)
}

/// Windows: created with an owner-only access list from the start, so no
/// inherited entry ever applies to it.
#[cfg(windows)]
fn make_private_dir(dir: &Path) -> Result<(), String> {
    crate::acl::check(dir, crate::acl::Mode::CreateDir)
        .map_err(|message| format!("{message} ({})", dir.display()))
}

#[cfg(not(windows))]
fn make_private_dir(dir: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    let failed = || format!("could not create {}", dir.display());
    builder.create(dir).map_err(|_| failed())?;
    let metadata = fs::symlink_metadata(dir).map_err(|_| failed())?;
    if !metadata.is_dir() {
        return Err(failed());
    }
    // The umask may have removed owner bits; never adds any for others.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|_| failed())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Platform, StatePath};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    fn resolve(platform: Platform, vars: &[(&str, &str)]) -> Result<StatePath, String> {
        StatePath::resolve(platform, |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        })
    }

    fn file(platform: Platform, vars: &[(&str, &str)]) -> PathBuf {
        resolve(platform, vars).expect("resolved").file().to_owned()
    }

    /// An absolute path on every platform the tests run on.
    fn abs(name: &str) -> String {
        std::env::temp_dir()
            .join(name)
            .into_os_string()
            .into_string()
            .expect("UTF-8 temp dir")
    }

    #[test]
    fn override_wins_and_must_be_absolute() {
        let (state, home, xdg, local) = (abs("state.json"), abs("home"), abs("xdg"), abs("local"));
        for platform in [Platform::Unix, Platform::MacOs, Platform::Windows] {
            assert_eq!(
                file(
                    platform,
                    &[
                        ("CROFFLE_NODE_STATE", state.as_str()),
                        ("HOME", home.as_str()),
                        ("XDG_CONFIG_HOME", xdg.as_str()),
                        ("LOCALAPPDATA", local.as_str()),
                    ]
                ),
                Path::new(&state)
            );
        }
        for bad in ["node.state", "./node.state", "/"] {
            assert_eq!(
                resolve(
                    Platform::Unix,
                    &[("CROFFLE_NODE_STATE", bad), ("HOME", home.as_str())]
                ),
                Err("CROFFLE_NODE_STATE must be an absolute file path".to_owned()),
                "{bad}"
            );
        }
    }

    #[test]
    fn unix_prefers_an_absolute_xdg_config_home() {
        let (home, xdg) = (abs("home"), abs("xdg"));
        let config = Path::new(&home)
            .join(".config")
            .join("croffle")
            .join("node.state");
        assert_eq!(file(Platform::Unix, &[("HOME", home.as_str())]), config);
        assert_eq!(
            file(
                Platform::Unix,
                &[("HOME", home.as_str()), ("XDG_CONFIG_HOME", xdg.as_str())]
            ),
            Path::new(&xdg).join("croffle").join("node.state")
        );
        for ignored in ["", "relative/conf"] {
            assert_eq!(
                file(
                    Platform::Unix,
                    &[
                        ("HOME", home.as_str()),
                        ("XDG_CONFIG_HOME", ignored),
                        ("CROFFLE_NODE_STATE", "")
                    ]
                ),
                config,
                "{ignored:?}"
            );
        }
    }

    #[test]
    fn macos_and_windows_use_their_application_data_folders() {
        let (home, xdg, local) = (abs("home"), abs("xdg"), abs("local"));
        assert_eq!(
            file(
                Platform::MacOs,
                &[("HOME", home.as_str()), ("XDG_CONFIG_HOME", xdg.as_str())]
            ),
            Path::new(&home)
                .join("Library")
                .join("Application Support")
                .join("croffle")
                .join("node.state")
        );
        assert_eq!(
            file(
                Platform::Windows,
                &[("LOCALAPPDATA", local.as_str()), ("HOME", home.as_str())]
            ),
            Path::new(&local).join("croffle").join("node.state")
        );
    }

    #[test]
    fn a_missing_base_says_what_to_set() {
        for (platform, name) in [
            (Platform::Unix, "HOME"),
            (Platform::MacOs, "HOME"),
            (Platform::Windows, "LOCALAPPDATA"),
        ] {
            for vars in [&[][..], &[(name, "")], &[(name, "relative")]] {
                assert_eq!(
                    resolve(platform, vars),
                    Err(format!(
                        "{name} is not set to an absolute path, so there is no default state \
                         file; set CROFFLE_NODE_STATE to an absolute file path"
                    )),
                    "{platform:?} {vars:?}"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn pair_creates_private_directories_below_an_existing_base() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        let home_text = home.path().to_str().expect("UTF-8");
        let path = resolve(Platform::Unix, &[("HOME", home_text)]).expect("resolved");

        path.prepare(false).expect("run creates nothing");
        assert!(!home.path().join(".config").exists());

        path.prepare(true).expect("created");
        for dir in [
            home.path().join(".config"),
            home.path().join(".config/croffle"),
        ] {
            let mode = std::fs::metadata(&dir).expect("dir").permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
        }
        path.prepare(true).expect("an existing directory is fine");

        let missing = home.path().join("missing");
        let missing_text = missing.to_str().expect("UTF-8");
        let path = resolve(Platform::Unix, &[("XDG_CONFIG_HOME", missing_text)]).expect("path");
        assert_eq!(
            path.prepare(true),
            Err(format!(
                "{missing_text} does not exist; create it or set CROFFLE_NODE_STATE to an \
                 absolute file path"
            ))
        );
        assert!(!missing.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_or_file_croffle_directory_is_refused() {
        let base = tempfile::tempdir().expect("tempdir");
        let elsewhere = tempfile::tempdir().expect("tempdir");
        let base_text = base.path().to_str().expect("UTF-8");
        let path = resolve(Platform::Unix, &[("XDG_CONFIG_HOME", base_text)]).expect("path");
        let dir = base.path().join("croffle");
        std::os::unix::fs::symlink(elsewhere.path(), &dir).expect("symlink");
        let refused = Err(format!(
            "{} must be a directory, not a link or a file; move it away or set \
             CROFFLE_NODE_STATE to another absolute file path",
            dir.display()
        ));
        assert_eq!(path.prepare(true), refused);
        assert_eq!(path.prepare(false), refused);

        std::fs::remove_file(&dir).expect("unlink");
        std::fs::write(&dir, b"").expect("file");
        assert_eq!(path.prepare(true), refused);
    }
}
