//! The size of the engine's page in the main window on a computer: Command
//! or Ctrl with plus, minus or zero, as in a browser.
//!
//! The page hears these keys first and passes a step on only if nothing in it
//! took the key: a bot's browser under the user's control zooms its own page
//! with them. A menu's key could take them from it, and granting the page the
//! webview's own zoom would let it choose any size; here it names no size.
//!
//! There is one size for this computer, not one for each engine. It outlives a
//! restart in the file of [`preferences`]. The setup page stays at 100 %, as
//! it has no keys for it.

use std::sync::atomic::{AtomicU32, Ordering};

use tauri::webview::PageLoadPayload;
use tauri::{AppHandle, Manager as _, State, Webview};

use crate::{EngineCaller, INVALID, MAIN, UNAVAILABLE, preferences, shell};

/// The permission of the engine page for the command here.
pub(crate) const PERMISSION: &str = "allow-zoom-page";

/// Marks the page as shown in an app that has the command here.
pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleZoom = 'true';";

/// The sizes in percent, as in the view of a bot's browser.
const SIZES: [u32; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
const FULL: u32 = 100;

/// One size smaller or larger, or back to 100 %.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Out,
    Reset,
    In,
}

impl Step {
    fn new(step: i8) -> Option<Self> {
        match step {
            -1 => Some(Self::Out),
            0 => Some(Self::Reset),
            1 => Some(Self::In),
            _ => None,
        }
    }

    /// The size after this step from `percent`, or `percent` at either end.
    fn from(self, percent: u32) -> u32 {
        match self {
            Self::Out => SIZES.into_iter().rev().find(|size| *size < percent),
            Self::Reset => Some(FULL),
            Self::In => SIZES.into_iter().find(|size| *size > percent),
        }
        .unwrap_or(percent)
    }
}

/// The size now, in percent. Kept as managed state.
pub(crate) struct Zoom(AtomicU32);

impl Zoom {
    /// The size kept from the last time. Anything but one of [`SIZES`] counts
    /// as none, as when the file cannot be read.
    pub(crate) fn load(app: &AppHandle) -> Self {
        let dir = crate::config_dir(app).ok();
        Self::kept(dir.and_then(|dir| preferences::zoom(&dir)))
    }

    fn kept(percent: Option<u32>) -> Self {
        Self(AtomicU32::new(
            percent.filter(|size| SIZES.contains(size)).unwrap_or(FULL),
        ))
    }

    fn percent(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }

    /// Whether `step` changed the size.
    fn step(&self, step: Step) -> bool {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |percent| {
                let next = step.from(percent);
                (next != percent).then_some(next)
            })
            .is_ok()
    }
}

/// Makes the engine's page one step smaller or larger, or 100 % again. It
/// keeps the size also when that cannot be saved.
#[tauri::command]
pub(crate) async fn zoom_page(
    caller: EngineCaller,
    app: AppHandle,
    turns: State<'_, preferences::Turns>,
    zoom: State<'_, Zoom>,
    step: i8,
) -> Result<(), &'static str> {
    let step = Step::new(step).ok_or(INVALID)?;
    if !zoom.step(step) {
        return Ok(());
    }
    // There and in the file the latest size counts, so that the presses of a
    // held key cannot overtake each other.
    let (handle, session) = (app.clone(), caller.0.clone());
    app.run_on_main_thread(move || {
        if session.is_open()
            && let Some(main) = handle.get_webview_window(MAIN)
        {
            show(main.as_ref(), handle.state::<Zoom>().percent());
        }
    })
    .map_err(|_| UNAVAILABLE)?;
    let handle = app.clone();
    turns
        .run(&app, move |dir| {
            preferences::save_zoom(dir, handle.state::<Zoom>().percent())
        })
        .await
}

/// Gives a page that loads in the main webview its size, whatever led there.
pub(crate) fn loaded(main: &Webview, page: &PageLoadPayload<'_>) {
    let percent = if shell::is_launcher(page.url()) {
        FULL
    } else {
        main.state::<Zoom>().percent()
    };
    show(main, percent);
}

fn show(main: &Webview, percent: u32) {
    let factor = f64::from(percent) / f64::from(FULL);
    let _ = main.set_zoom(factor);
    // The window buttons of macOS keep their size over the page, which clears
    // them by this.
    let _ = main.eval(format!(
        "document.documentElement?.style.setProperty('--app-zoom', '{factor}')"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_through_every_size_and_stop_at_both_ends() {
        let zoom = Zoom::kept(Some(50));
        let mut seen = vec![zoom.percent()];
        while zoom.step(Step::In) {
            seen.push(zoom.percent());
        }
        assert_eq!(seen, SIZES);
        assert!(!zoom.step(Step::In));
        assert_eq!(zoom.percent(), 200);
        while zoom.step(Step::Out) {
            assert_eq!(Some(zoom.percent()), {
                seen.pop();
                seen.last().copied()
            });
        }
        assert_eq!(zoom.percent(), 50);
        assert!(zoom.step(Step::Reset));
        assert_eq!(zoom.percent(), FULL);
        assert!(!zoom.step(Step::Reset));
    }

    #[test]
    fn only_a_single_step_is_taken_from_the_page() {
        assert_eq!(Step::new(-1), Some(Step::Out));
        assert_eq!(Step::new(0), Some(Step::Reset));
        assert_eq!(Step::new(1), Some(Step::In));
        for refused in [2, -2, i8::MIN, i8::MAX] {
            assert_eq!(Step::new(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_kept_size_that_is_none_of_the_steps_counts_as_100_percent() {
        for size in SIZES {
            assert_eq!(Zoom::kept(Some(size)).percent(), size);
        }
        for damaged in [None, Some(0), Some(1), Some(120), Some(u32::MAX)] {
            assert_eq!(Zoom::kept(damaged).percent(), FULL, "{damaged:?}");
        }
    }
}
