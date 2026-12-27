//! How the engine's page looks on this computer: its theme, Compact Mode, and
//! the width of the bot list. The webview is private and forgets its own
//! storage when the app ends, so the shell keeps these three values, and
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

use crate::{EngineCaller, INVALID, UNAVAILABLE, config_dir, file};

/// The permissions of the engine page for the commands here.
pub(crate) const PERMISSIONS: [&str; 2] = ["allow-load-preferences", "allow-save-preferences"];

/// Marks the page as shown in an app that has the commands here.
pub(crate) const MARKER: &str = "document.documentElement.dataset.crofflePreferences = 'true';";

const FILE: &str = "preferences.json";

/// Far wider than any window, in CSS pixels.
const MAX_ROSTER: u32 = 1_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[cfg_attr(not(windows), default)]
    Light,
    Dark,
    #[cfg(windows)]
    #[default]
    System,
}

#[cfg(windows)]
impl Theme {
    fn window_theme(self) -> Option<tauri::Theme> {
        match self {
            Self::Light => Some(tauri::Theme::Light),
            Self::Dark => Some(tauri::Theme::Dark),
            Self::System => None,
        }
    }
}

/// Every field is required, and no other is accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preferences {
    theme: Theme,
    compact: bool,
    /// The width of the bot list in CSS pixels; `None` for its default.
    #[serde(deserialize_with = "roster")]
    roster: Option<u32>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            compact: true,
            roster: None,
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

/// The preferences for the engine of the page, or the defaults.
#[tauri::command]
pub(crate) async fn load_preferences(
    caller: EngineCaller,
    app: AppHandle,
    turns: State<'_, Turns>,
) -> Result<Preferences, &'static str> {
    turns.run(&app, &caller, load).await
}

/// Replaces the preferences for the engine of the page.
#[tauri::command]
pub(crate) async fn save_preferences(
    caller: EngineCaller,
    app: AppHandle,
    turns: State<'_, Turns>,
    preferences: Value,
) -> Result<(), &'static str> {
    let preferences: Preferences = serde_json::from_value(preferences).map_err(|_| INVALID)?;
    let save = move |dir: &Path, origin: &str| save(dir, origin, preferences);
    turns.run(&app, &caller, save).await?;
    #[cfg(windows)]
    crate::windows_window::apply(&app, preferences.theme.window_theme());
    Ok(())
}

/// What `dir` holds for `origin`. Missing or damaged values count as the
/// defaults.
fn load(dir: &Path, origin: &str) -> io::Result<Preferences> {
    let saved = read(dir)?.remove(origin);
    Ok(saved
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

/// The Windows window follows the system unless this origin pins a theme.
#[cfg(windows)]
pub(crate) fn windows_theme(dir: &Path, origin: &str) -> Option<tauri::Theme> {
    load(dir, origin).unwrap_or_default().theme.window_theme()
}

/// Called before the first webview exists, so no command can be saving yet.
#[cfg(any(not(windows), test))]
pub(crate) fn starts_dark(dir: &Path, origin: &str) -> bool {
    load(dir, origin).is_ok_and(|preferences| preferences.theme == Theme::Dark)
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
        compact: false,
        roster: Some(320),
    };

    fn loaded(dir: &Path, origin: &str) -> Preferences {
        load(dir, origin).expect("load")
    }

    #[test]
    fn without_a_file_the_page_gets_the_defaults() {
        let root = tempfile::tempdir().expect("directory");
        let preferences = loaded(&root.path().join("new"), HERE);
        let theme = if cfg!(windows) { "system" } else { "light" };
        assert_eq!(
            serde_json::to_value(preferences).expect("value"),
            json!({"theme": theme, "compact": true, "roster": null})
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_starts_with_each_servers_choice_including_explicit_light() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        let other = "https://other.example.com";
        save(dir, HERE, CHOSEN).expect("save dark");
        assert_eq!(windows_theme(dir, other), None);
        save(
            dir,
            other,
            Preferences {
                theme: Theme::Light,
                ..CHOSEN
            },
        )
        .expect("save light");
        assert_eq!(windows_theme(dir, HERE), Some(tauri::Theme::Dark));
        assert_eq!(windows_theme(dir, other), Some(tauri::Theme::Light));
        save(
            dir,
            HERE,
            Preferences {
                theme: Theme::System,
                ..CHOSEN
            },
        )
        .expect("save system");
        assert_eq!(windows_theme(dir, HERE), None);
        assert_eq!(loaded(dir, HERE).roster, CHOSEN.roster);
        assert_eq!(windows_theme(dir, other), Some(tauri::Theme::Light));
    }

    #[test]
    fn saved_values_are_there_after_a_restart() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path().join("new");
        save(&dir, HERE, CHOSEN).expect("save");
        assert_eq!(loaded(&dir, HERE), CHOSEN);
        save(&dir, HERE, Preferences::default()).expect("save");
        assert_eq!(loaded(&dir, HERE), Preferences::default());
    }

    #[test]
    fn every_origin_has_its_own_values() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        let other = "https://engine.example.com:8443";
        save(dir, HERE, CHOSEN).expect("save");
        assert!(starts_dark(dir, HERE));
        assert!(!starts_dark(dir, other));
        assert_eq!(loaded(dir, other), Preferences::default());
        let wide = Preferences {
            roster: Some(MAX_ROSTER),
            ..Preferences::default()
        };
        save(dir, other, wide).expect("save");
        assert_eq!(loaded(dir, other), wide);
        assert_eq!(loaded(dir, HERE), CHOSEN);
    }

    #[test]
    fn only_the_three_known_values_are_accepted() {
        let parsed = |value: Value| serde_json::from_value::<Preferences>(value).ok();
        assert_eq!(
            parsed(json!({"theme": "dark", "compact": false, "roster": 320})),
            Some(CHOSEN)
        );
        for refused in [
            json!(null),
            json!({}),
            json!({"compact": true, "roster": null}),
            json!({"theme": "dark", "roster": null}),
            json!({"theme": "dark", "compact": true}),
            json!({"theme": "Dark", "compact": true, "roster": null}),
            #[cfg(not(windows))]
            json!({"theme": "system", "compact": true, "roster": null}),
            json!({"theme": "blue", "compact": true, "roster": null}),
            json!({"theme": "dark", "compact": "true", "roster": null}),
            json!({"theme": "dark", "compact": true, "roster": 0}),
            json!({"theme": "dark", "compact": true, "roster": -1}),
            json!({"theme": "dark", "compact": true, "roster": 320.5}),
            json!({"theme": "dark", "compact": true, "roster": "320"}),
            json!({"theme": "dark", "compact": true, "roster": MAX_ROSTER + 1}),
            json!({"theme": "dark", "compact": true, "roster": null, "origin": HERE}),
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
            assert_eq!(loaded(dir, HERE), Preferences::default(), "{damaged:?}");
            save(dir, HERE, CHOSEN).expect("save");
            assert_eq!(loaded(dir, HERE), CHOSEN, "{damaged:?}");
        }
        // The damage of one origin is not the damage of another.
        let other = "https://other.example.com";
        let mixed = json!({HERE: CHOSEN, other: {"theme": 1}}).to_string();
        fs::write(dir.join(FILE), mixed).expect("write");
        assert_eq!(loaded(dir, HERE), CHOSEN);
        assert_eq!(loaded(dir, other), Preferences::default());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_stays() {
        let root = tempfile::tempdir().expect("directory");
        let dir = root.path();
        fs::create_dir(dir.join(FILE)).expect("directory");
        assert!(load(dir, HERE).is_err());
        assert!(!starts_dark(dir, HERE));
        assert!(save(dir, HERE, CHOSEN).is_err());
        assert!(dir.join(FILE).is_dir());
    }
}
