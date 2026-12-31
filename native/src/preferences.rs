//! What the user chose for the engine's page on this device: its theme,
//! Compact Mode, the width of the bot list, its language, and the changed
//! keyboard shortcuts. The webview is private and forgets its own storage when
//! the app ends; Android's keeps it, but may write a change down only a minute
//! later. So the shell keeps these five values, and nothing else of the page,
//! for each engine origin.
//!
//! They are in one JSON file in the app's configuration directory, an object
//! with the origins as its keys. The page never names an origin: it gets and
//! changes the values of its own. On a computer the same object has one more
//! key, which is no origin, for the size of the page; see [`zoom`](crate::zoom).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, State};
use tokio::sync::Mutex;

use crate::{
    EngineCaller, INVALID, ReadCaller, Session, UNAVAILABLE, config_dir, file, surroundings,
};

/// The permissions of the engine page for the commands here.
pub(crate) const PERMISSIONS: [&str; 2] = ["allow-load-preferences", "allow-save-preferences"];

/// Marks the page as shown in an app that has the commands here, keeps System,
/// the language and the shortcuts, and shows a page the chosen theme as the
/// system's; see [`surroundings`].
/// The class shows it from the start, also to pages from before that.
pub(crate) const MARKER: &str = r"document.documentElement.dataset.crofflePreferences = 'true';
document.documentElement.dataset.croffleSystemTheme = 'true';
document.documentElement.dataset.croffleLanguage = 'true';
document.documentElement.dataset.croffleShortcuts = 'true';
if (matchMedia('(prefers-color-scheme: dark)').matches)
  document.documentElement.classList.add('dark');";

const FILE: &str = "preferences.json";

/// The size of the page in percent, beside the origins: an app from before it
/// leaves it alone, but would take one more value of an origin for damage.
#[cfg(desktop)]
const ZOOM: &str = "zoom";

/// Far wider than any window, in CSS pixels.
const MAX_ROSTER: u32 = 1_000_000;

/// Far more than the page has shortcuts, or writes for one.
const MAX_SHORTCUTS: usize = 64;
const MAX_SHORTCUT_NAME: usize = 32;
const MAX_SHORTCUT_KEYS: usize = 4;
const MAX_SHORTCUT_KEY: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

impl Theme {
    /// `None` follows the system.
    fn pinned(self) -> Option<tauri::Theme> {
        match self {
            Self::Light => Some(tauri::Theme::Light),
            Self::Dark => Some(tauri::Theme::Dark),
            Self::System => None,
        }
    }
}

/// The language that the page shows its texts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    /// The one that the webview names as the user's.
    System,
    En,
    Ko,
}

/// The keys of each changed shortcut by its name, as the page writes them.
type Shortcuts = BTreeMap<String, Vec<String>>;

/// Every field but the language and the shortcuts is required, and no other is
/// accepted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preferences {
    theme: Theme,
    /// `None` leaves it to the page.
    #[serde(deserialize_with = "Option::deserialize")]
    compact: Option<bool>,
    /// The width of the bot list in CSS pixels; `None` for its default.
    #[serde(deserialize_with = "roster")]
    roster: Option<u32>,
    /// `None`, and then not in the file either, until one is chosen: a page or
    /// an app from before it knows only the other three.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<Language>,
    /// `None` until one is changed, for the same reason.
    #[serde(
        default,
        deserialize_with = "shortcuts",
        skip_serializing_if = "Option::is_none"
    )]
    shortcuts: Option<Shortcuts>,
}

/// What the page gets.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Answer {
    #[serde(flatten)]
    preferences: Preferences,
    /// Whether these were chosen here, and are not just the defaults.
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<bool>,
}

impl Answer {
    /// Without a `format` the page is from before 2, which added System
    /// outside Windows, an open Compact Mode, and `saved`. It refuses the
    /// values that it does not know.
    fn new(saved: Option<Preferences>, format: Option<u32>) -> Self {
        let chosen = saved.is_some();
        let preferences = saved.unwrap_or_default();
        if format.is_some_and(|format| format >= 2) {
            return Self {
                preferences,
                saved: Some(chosen),
            };
        }
        let theme = match preferences.theme {
            Theme::System if !cfg!(windows) => Theme::Light,
            theme => theme,
        };
        Self {
            preferences: Preferences {
                theme,
                compact: Some(preferences.compact.unwrap_or(cfg!(desktop))),
                ..preferences
            },
            saved: None,
        }
    }
}

fn roster<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    let width = Option::<u32>::deserialize(deserializer)?;
    if width.is_none_or(|width| (1..=MAX_ROSTER).contains(&width)) {
        Ok(width)
    } else {
        Err(D::Error::custom("roster out of range"))
    }
}

fn shortcuts<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Shortcuts>, D::Error> {
    let shortcuts = Option::<Shortcuts>::deserialize(deserializer)?;
    if shortcuts.as_ref().is_none_or(|shortcuts| {
        shortcuts.len() <= MAX_SHORTCUTS
            && shortcuts.iter().all(|(name, keys)| {
                name.len() <= MAX_SHORTCUT_NAME
                    && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    && keys.len() <= MAX_SHORTCUT_KEYS
                    && keys.iter().all(|key| {
                        key.len() <= MAX_SHORTCUT_KEY
                            && key.bytes().all(|byte| matches!(byte, b' '..=b'~'))
                    })
            })
    }) {
        Ok(shortcuts)
    } else {
        Err(D::Error::custom("shortcuts out of range"))
    }
}

/// Access to the file, one call at a time and in the order of the calls.
/// Kept as managed state.
#[derive(Default)]
pub(crate) struct Turns(Mutex<()>);

impl Turns {
    /// Runs `work` with the configuration directory, off the async workers.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        app: &AppHandle,
        work: impl FnOnce(&Path) -> io::Result<T> + Send + 'static,
    ) -> Result<T, &'static str> {
        let dir = config_dir(app).map_err(|_| UNAVAILABLE)?;
        let _turn = self.0.lock().await;
        let done = tauri::async_runtime::spawn_blocking(move || work(&dir)).await;
        // The system's own error can contain the path.
        done.ok().and_then(Result::ok).ok_or(UNAVAILABLE)
    }

    /// The same with the origin of the engine of `session`, while the window
    /// is still there.
    async fn run_at<T: Send + 'static>(
        &self,
        app: &AppHandle,
        session: &Session,
        work: impl FnOnce(&Path, &str) -> io::Result<T> + Send + 'static,
    ) -> Result<T, &'static str> {
        let engine = Arc::clone(session.engine());
        let done = self
            .run(app, move |dir| work(dir, engine.origin.as_str()))
            .await;
        if session.is_open() {
            done
        } else {
            Err(crate::FORBIDDEN)
        }
    }
}

/// The preferences for the engine of the page, or the defaults, in the
/// `format` that the page asks for; see [`Answer`].
#[tauri::command]
pub(crate) async fn load_preferences(
    caller: ReadCaller,
    app: AppHandle,
    turns: State<'_, Turns>,
    format: Option<u32>,
) -> Result<Answer, &'static str> {
    let saved = caller.answer(turns.run_at(&app, &caller.session, load).await)?;
    Ok(Answer::new(saved, format))
}

/// Replaces the preferences for the engine of the page. What is around the
/// page follows, also when they cannot be saved: the page shows them anyway.
#[tauri::command]
pub(crate) async fn save_preferences(
    caller: EngineCaller,
    app: AppHandle,
    turns: State<'_, Turns>,
    preferences: Value,
) -> Result<(), &'static str> {
    let preferences: Preferences = serde_json::from_value(preferences).map_err(|_| INVALID)?;
    let theme = preferences.theme.pinned();
    let save = move |dir: &Path, origin: &str| save(dir, origin, &preferences);
    let saved = turns.run_at(&app, &caller.0, save).await;
    if caller.0.is_open() {
        surroundings::apply(&app, theme).await;
    }
    saved
}

/// What `dir` holds for `origin`. Damaged values count as missing.
fn load(dir: &Path, origin: &str) -> io::Result<Option<Preferences>> {
    let saved = read(dir)?.remove(origin);
    Ok(saved.and_then(|value| serde_json::from_value(value).ok()))
}

/// The theme that the user pinned for `origin`. `None` follows the system,
/// as when the file cannot be read.
pub(crate) fn pinned(app: &AppHandle, origin: &str) -> Option<tauri::Theme> {
    pinned_in(&config_dir(app).ok()?, origin)
}

fn pinned_in(dir: &Path, origin: &str) -> Option<tauri::Theme> {
    load(dir, origin).ok()??.theme.pinned()
}

/// Saves `preferences` for `origin` and leaves those of other origins alone.
/// On failure everything stays as it was.
fn save(dir: &Path, origin: &str, preferences: &Preferences) -> io::Result<()> {
    let mut all = read(dir)?;
    all.insert(origin.to_owned(), serde_json::to_value(preferences)?);
    file::replace(dir, FILE, &serde_json::to_vec(&all)?)
}

/// The size of the page in percent that `dir` holds, whether or not there is
/// such a size. A damaged one counts as missing.
#[cfg(desktop)]
pub(crate) fn zoom(dir: &Path) -> Option<u32> {
    read(dir).ok()?.get(ZOOM)?.as_u64()?.try_into().ok()
}

/// Saves the size and leaves the preferences of all origins alone.
#[cfg(desktop)]
pub(crate) fn save_zoom(dir: &Path, percent: u32) -> io::Result<()> {
    let mut all = read(dir)?;
    all.insert(ZOOM.to_owned(), percent.into());
    file::replace(dir, FILE, &serde_json::to_vec(&all)?)
}

/// All origins with their values as they are stored. A file that is missing
/// or not a JSON object has none; one that cannot be read is an error, so
/// that [`save`] does not replace it.
fn read(dir: &Path) -> io::Result<Map<String, Value>> {
    match fs::read(dir.join(FILE)) {
        Ok(text) => Ok(serde_json::from_slice(&text).unwrap_or_default()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const HERE: &str = "https://engine.example.com";
    const CHOSEN: Preferences = Preferences {
        theme: Theme::Dark,
        compact: Some(false),
        roster: Some(320),
        language: None,
        shortcuts: None,
    };

    fn loaded(dir: &Path, origin: &str) -> Option<Preferences> {
        load(dir, origin).expect("load")
    }

    fn answer(saved: Option<Preferences>, format: Option<u32>) -> Value {
        serde_json::to_value(Answer::new(saved, format)).expect("value")
    }

    #[test]
    fn without_a_file_the_page_gets_the_defaults() {
        let root = tempfile::tempdir().expect("directory");
        let saved = loaded(&root.path().join("new"), HERE);
        assert_eq!(
            answer(saved, Some(2)),
            json!({"theme": "system", "compact": null, "roster": null, "saved": false})
        );
        assert_eq!(
            answer(Some(CHOSEN), Some(2)),
            json!({"theme": "dark", "compact": false, "roster": 320, "saved": true})
        );
    }

    #[test]
    fn an_older_page_gets_only_values_that_it_knows() {
        let theme = if cfg!(windows) { "system" } else { "light" };
        assert_eq!(
            answer(None, None),
            json!({"theme": theme, "compact": true, "roster": null})
        );
        assert_eq!(
            answer(Some(CHOSEN), None),
            json!({"theme": "dark", "compact": false, "roster": 320})
        );
    }

    #[test]
    fn the_app_starts_with_each_servers_choice_including_explicit_light() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        let other = "https://other.example.com";
        save(dir, HERE, &CHOSEN).expect("save dark");
        assert_eq!(pinned_in(dir, other), None);
        save(
            dir,
            other,
            &Preferences {
                theme: Theme::Light,
                ..CHOSEN
            },
        )
        .expect("save light");
        assert_eq!(pinned_in(dir, HERE), Some(tauri::Theme::Dark));
        assert_eq!(pinned_in(dir, other), Some(tauri::Theme::Light));
        save(
            dir,
            HERE,
            &Preferences {
                theme: Theme::System,
                ..CHOSEN
            },
        )
        .expect("save system");
        assert_eq!(pinned_in(dir, HERE), None);
        assert_eq!(loaded(dir, HERE).expect("saved").roster, CHOSEN.roster);
        assert_eq!(pinned_in(dir, other), Some(tauri::Theme::Light));
    }

    #[test]
    fn saved_values_are_there_after_a_restart() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path().join("new");
        save(&dir, HERE, &CHOSEN).expect("save");
        assert_eq!(loaded(&dir, HERE), Some(CHOSEN));
        save(&dir, HERE, &Preferences::default()).expect("save");
        assert_eq!(loaded(&dir, HERE), Some(Preferences::default()));
    }

    #[test]
    fn every_origin_has_its_own_values() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        let other = "https://engine.example.com:8443";
        save(dir, HERE, &CHOSEN).expect("save");
        assert_eq!(loaded(dir, other), None);
        let wide = Preferences {
            roster: Some(MAX_ROSTER),
            ..Preferences::default()
        };
        save(dir, other, &wide).expect("save");
        assert_eq!(loaded(dir, other), Some(wide));
        assert_eq!(loaded(dir, HERE), Some(CHOSEN));
    }

    #[test]
    fn a_language_is_kept_and_may_be_missing() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        let korean = Preferences {
            language: Some(Language::Ko),
            ..CHOSEN
        };
        save(dir, HERE, &korean).expect("save");
        assert_eq!(
            answer(loaded(dir, HERE), Some(2)),
            json!({"theme": "dark", "compact": false, "roster": 320, "language": "ko", "saved": true})
        );
        // An app from before it reads the file as long as none is chosen.
        assert_eq!(
            serde_json::to_value(CHOSEN).expect("value"),
            json!({"theme": "dark", "compact": false, "roster": 320})
        );
    }

    #[test]
    fn shortcuts_are_kept_and_may_be_missing() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        // One with other keys, one without any, and one for a sign.
        let changed = json!({
            "inbox": ["Mod+KeyJ", "Alt+Shift+F2"],
            "quote": ["Mod+Shift+Digit7 /"],
            "stop": [],
        });
        let page = json!({"theme": "dark", "compact": false, "roster": 320, "shortcuts": changed});
        let preferences: Preferences = serde_json::from_value(page).expect("accepted");
        save(dir, HERE, &preferences).expect("save");
        assert_eq!(
            answer(loaded(dir, HERE), Some(2)),
            json!({"theme": "dark", "compact": false, "roster": 320, "shortcuts": changed, "saved": true})
        );
        // An app from before them reads the file as long as none is changed.
        save(dir, HERE, &CHOSEN).expect("save");
        assert_eq!(
            Value::Object(read(dir).expect("read")),
            json!({HERE: {"theme": "dark", "compact": false, "roster": 320}})
        );
    }

    #[test]
    fn shortcuts_are_accepted_only_within_their_bounds() {
        let accepts = |shortcuts: Value| {
            serde_json::from_value::<Preferences>(
                json!({"theme": "dark", "compact": null, "roster": null, "shortcuts": shortcuts}),
            )
            .is_ok()
        };
        let named = |count: usize| {
            let names = (0..count).map(|index| (format!("name{index}"), json!([])));
            Value::Object(names.collect())
        };
        let name = |length: usize| json!({"n".repeat(length): []});
        let keys = |count: usize, length: usize| json!({"inbox": vec!["~".repeat(length); count]});
        for accepted in [
            named(MAX_SHORTCUTS),
            name(MAX_SHORTCUT_NAME),
            keys(MAX_SHORTCUT_KEYS, MAX_SHORTCUT_KEY),
        ] {
            assert!(accepts(accepted.clone()), "{accepted}");
        }
        for refused in [
            named(MAX_SHORTCUTS + 1),
            name(MAX_SHORTCUT_NAME + 1),
            keys(MAX_SHORTCUT_KEYS + 1, 1),
            keys(1, MAX_SHORTCUT_KEY + 1),
            json!([]),
            json!({"inbox": "Mod+KeyJ"}),
            json!({"inbox": [1]}),
            json!({"in box": []}),
            json!({"받은편지함": []}),
            json!({"inbox": ["Mod+KeyJ é"]}),
            json!({"inbox": ["Mod+KeyJ\n"]}),
        ] {
            assert!(!accepts(refused.clone()), "{refused}");
        }
    }

    #[test]
    fn only_the_known_values_are_accepted() {
        let parsed = |value: Value| serde_json::from_value::<Preferences>(value).ok();
        assert_eq!(
            parsed(json!({"theme": "dark", "compact": false, "roster": 320})),
            Some(CHOSEN)
        );
        assert_eq!(
            parsed(json!({"theme": "system", "compact": null, "roster": null})),
            Some(Preferences::default())
        );
        for refused in [
            json!(null),
            json!({}),
            json!({"compact": true, "roster": null}),
            json!({"theme": "dark", "roster": null}),
            json!({"theme": "dark", "compact": true}),
            json!({"theme": "Dark", "compact": true, "roster": null}),
            json!({"theme": "blue", "compact": true, "roster": null}),
            json!({"theme": "dark", "compact": "true", "roster": null}),
            json!({"theme": "dark", "compact": true, "roster": 0}),
            json!({"theme": "dark", "compact": true, "roster": -1}),
            json!({"theme": "dark", "compact": true, "roster": 320.5}),
            json!({"theme": "dark", "compact": true, "roster": "320"}),
            json!({"theme": "dark", "compact": true, "roster": MAX_ROSTER + 1}),
            json!({"theme": "dark", "compact": true, "roster": null, "origin": HERE}),
            json!({"theme": "dark", "compact": true, "roster": null, "language": "fr"}),
        ] {
            assert_eq!(parsed(refused.clone()), None, "{refused}");
        }
    }

    #[test]
    fn damaged_values_count_as_the_defaults_and_can_be_replaced() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        for damaged in ["", "{", "[]"] {
            fs::write(dir.join(FILE), damaged).expect("write");
            assert_eq!(loaded(dir, HERE), None, "{damaged:?}");
            save(dir, HERE, &CHOSEN).expect("save");
            assert_eq!(loaded(dir, HERE), Some(CHOSEN), "{damaged:?}");
        }
        // The damage of one origin is not the damage of another.
        let other = "https://other.example.com";
        let mixed = json!({HERE: CHOSEN, other: {"theme": 1}}).to_string();
        fs::write(dir.join(FILE), mixed).expect("write");
        assert_eq!(loaded(dir, HERE), Some(CHOSEN));
        assert_eq!(loaded(dir, other), None);
    }

    #[test]
    fn the_size_of_the_page_and_the_preferences_leave_each_other_alone() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path().join("new");
        assert_eq!(zoom(&dir), None);
        save_zoom(&dir, 125).expect("save size");
        assert_eq!(zoom(&dir), Some(125));
        assert_eq!(loaded(&dir, HERE), None);
        save(&dir, HERE, &CHOSEN).expect("save");
        assert_eq!(zoom(&dir), Some(125));
        save_zoom(&dir, 100).expect("save size");
        assert_eq!(zoom(&dir), Some(100));
        assert_eq!(loaded(&dir, HERE), Some(CHOSEN));
    }

    #[test]
    fn a_damaged_size_counts_as_missing_and_can_be_replaced() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        for damaged in [
            json!(null),
            json!("125"),
            json!(1.25),
            json!(-100),
            json!(4_294_967_396_u64),
            json!({}),
        ] {
            let file = json!({HERE: CHOSEN, ZOOM: damaged}).to_string();
            fs::write(dir.join(FILE), file).expect("write");
            assert_eq!(zoom(dir), None, "{damaged}");
            assert_eq!(loaded(dir, HERE), Some(CHOSEN), "{damaged}");
            save_zoom(dir, 90).expect("save size");
            assert_eq!(zoom(dir), Some(90), "{damaged}");
        }
        fs::write(dir.join(FILE), "{").expect("write");
        assert_eq!(zoom(dir), None);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_stays() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        fs::create_dir(dir.join(FILE)).expect("directory");
        assert!(load(dir, HERE).is_err());
        assert_eq!(pinned_in(dir, HERE), None);
        assert!(save(dir, HERE, &CHOSEN).is_err());
        assert_eq!(zoom(dir), None);
        assert!(save_zoom(dir, 125).is_err());
        assert!(dir.join(FILE).is_dir());
    }
}
