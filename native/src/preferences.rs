//! How the engine's page looks on this device: its theme, Compact Mode, the
//! width of the bot list, and its language. The webview is private and forgets
//! its own storage when the app ends; Android's keeps it, but may write a
//! change down only a minute later. So the shell keeps these four values, and
//! nothing else, for each engine origin.
//!
//! They are in one JSON file in the app's configuration directory, an object
//! with the origins as its keys. The page never names an origin: it gets and
//! changes the values of its own.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, State};
use tokio::sync::Mutex;

use crate::{EngineCaller, INVALID, UNAVAILABLE, config_dir, file, surroundings};

/// The permissions of the engine page for the commands here.
pub(crate) const PERMISSIONS: [&str; 2] = ["allow-load-preferences", "allow-save-preferences"];

/// Marks the page as shown in an app that has the commands here, keeps System
/// and the language, and shows a page the chosen theme as the system's; see
/// [`surroundings`].
/// The class shows it from the start, also to pages from before that.
pub(crate) const MARKER: &str = r"document.documentElement.dataset.crofflePreferences = 'true';
document.documentElement.dataset.croffleSystemTheme = 'true';
document.documentElement.dataset.croffleLanguage = 'true';
if (matchMedia('(prefers-color-scheme: dark)').matches)
  document.documentElement.classList.add('dark');";

const FILE: &str = "preferences.json";

/// Far wider than any window, in CSS pixels.
const MAX_ROSTER: u32 = 1_000_000;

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

/// Every field but the language is required, and no other is accepted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        let preferences = saved.unwrap_or_default();
        if format.is_some_and(|format| format >= 2) {
            return Self {
                preferences,
                saved: Some(saved.is_some()),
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

/// Access to the file, one call at a time and in the order of the calls.
/// Kept as managed state.
#[derive(Default)]
pub(crate) struct Turns(Mutex<()>);

impl Turns {
    /// Runs `work` with the configuration directory and the origin of the
    /// engine that `caller` shows, off the async workers.
    async fn run<T: Send + 'static>(
        &self,
        app: &AppHandle,
        caller: &EngineCaller,
        work: impl FnOnce(&Path, &str) -> io::Result<T> + Send + 'static,
    ) -> Result<T, &'static str> {
        let dir = config_dir(app).map_err(|_| UNAVAILABLE)?;
        let engine = Arc::clone(caller.0.engine());
        let _turn = self.0.lock().await;
        let done =
            tauri::async_runtime::spawn_blocking(move || work(&dir, engine.origin.as_str())).await;
        // The system's own error can contain the path.
        caller.answer(done.ok().and_then(Result::ok).ok_or(UNAVAILABLE))
    }
}

/// The preferences for the engine of the page, or the defaults, in the
/// `format` that the page asks for; see [`Answer`].
#[tauri::command]
pub(crate) async fn load_preferences(
    caller: EngineCaller,
    app: AppHandle,
    turns: State<'_, Turns>,
    format: Option<u32>,
) -> Result<Answer, &'static str> {
    let saved = turns.run(&app, &caller, load).await?;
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
    let save = move |dir: &Path, origin: &str| save(dir, origin, preferences);
    let saved = turns.run(&app, &caller, save).await;
    if caller.0.is_open() {
        surroundings::apply(&app, preferences.theme.pinned()).await;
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
fn save(dir: &Path, origin: &str, preferences: Preferences) -> io::Result<()> {
    let mut all = read(dir)?;
    all.insert(origin.to_owned(), serde_json::to_value(preferences)?);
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
        save(dir, HERE, CHOSEN).expect("save dark");
        assert_eq!(pinned_in(dir, other), None);
        save(
            dir,
            other,
            Preferences {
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
            Preferences {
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
        save(&dir, HERE, CHOSEN).expect("save");
        assert_eq!(loaded(&dir, HERE), Some(CHOSEN));
        save(&dir, HERE, Preferences::default()).expect("save");
        assert_eq!(loaded(&dir, HERE), Some(Preferences::default()));
    }

    #[test]
    fn every_origin_has_its_own_values() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        let other = "https://engine.example.com:8443";
        save(dir, HERE, CHOSEN).expect("save");
        assert_eq!(loaded(dir, other), None);
        let wide = Preferences {
            roster: Some(MAX_ROSTER),
            ..Preferences::default()
        };
        save(dir, other, wide).expect("save");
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
        save(dir, HERE, korean).expect("save");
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
            save(dir, HERE, CHOSEN).expect("save");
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
    fn a_file_that_cannot_be_read_is_an_error_and_stays() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        fs::create_dir(dir.join(FILE)).expect("directory");
        assert!(load(dir, HERE).is_err());
        assert_eq!(pinned_in(dir, HERE), None);
        assert!(save(dir, HERE, CHOSEN).is_err());
        assert!(dir.join(FILE).is_dir());
    }
}
