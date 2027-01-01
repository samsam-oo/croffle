//! The page zoom of the live view.
//!
//! A zoom is a real resolution, not a bigger picture: at 50 % the page gets
//! twice the viewport width and height, at 200 % half of them. agent-browser's
//! `set viewport` does it. It stays through navigations and is repeated for
//! tabs that agent-browser opens, but an already open tab with a viewport of
//! its own keeps that one, so the tab shown gets the current zoom once an
//! action switched to it. Every other tab follows the size of the window,
//! which the command changes too.
//!
//! Only a person in control zooms. The bot must look at the page before it
//! acts again, and that look first brings the browser back to 100 %: its
//! pictures, coordinates, and page layouts never depend on what a person
//! chose. No message at the end of control is needed for it, which a lost
//! connection or a locked Vault could keep from arriving.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Action, Browser, State, turn};

/// The zooms in percent, the same closed list as in the engine and the app.
pub(super) const ZOOMS: [u64; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
const FULL: u64 = 100;
/// Chrome's window, as in [`super::CHROME_ARGS`]. Its page is as wide, but
/// where Chrome counts its own controls as part of the window it is less high.
pub(super) const WINDOW: (u64, u64) = (1_536, 864);

/// What is known of the viewports of a bot's Chrome. A new Chrome starts at
/// 100 %; what is left here from the one before then costs one command.
#[derive(Default)]
pub(super) struct Zoom {
    /// The zoom applied last, `None` before the first.
    percent: Option<u64>,
    /// The page may be at another zoom than 100 %, also after a command whose
    /// outcome is not known.
    changed: bool,
    /// The height of the page at 100 %, once a picture showed it.
    height: Option<u64>,
    /// The zoom of each tab, by its ID, that has a viewport of its own.
    tabs: BTreeMap<String, u64>,
}

impl Zoom {
    /// The current length of what is `length` pixels long at 100 %.
    pub(super) fn scaled(&self, length: u64) -> u64 {
        scale(length, self.percent.unwrap_or(FULL))
    }

    /// Remembers the height of a page that has never been zoomed.
    fn measure(&mut self, picture: Option<(u64, u64)>) {
        if self.height.is_none()
            && let Some((width, height)) = picture
            && width == WINDOW.0
        {
            self.height = Some(height);
        }
    }

    /// Width and height of the page at `percent`.
    fn size(&self, percent: u64) -> (u64, u64) {
        let height = self.height.unwrap_or(WINDOW.1);
        (scale(WINDOW.0, percent), scale(height, percent))
    }

    /// Whether the tab `shown` has the viewport of another zoom.
    fn outdated(&self, shown: &str) -> bool {
        self.tabs
            .get(shown)
            .is_some_and(|zoom| Some(*zoom) != self.percent)
    }
}

/// `length` in the pixels of a page at `percent`, rounded.
fn scale(length: u64, percent: u64) -> u64 {
    (length * FULL + percent / 2) / percent
}

/// Width and height in the frame header of a JPEG.
pub(super) fn jpeg_size(jpeg: &[u8]) -> Option<(u64, u64)> {
    let mut rest = jpeg.strip_prefix(&[0xff, 0xd8])?;
    loop {
        match *rest {
            [0xff, 0xc0..=0xc3, _, _, _, h0, h1, w0, w1, ..] => {
                let pixels = |high, low| u64::from(u16::from_be_bytes([high, low]));
                return Some((pixels(w0, w1), pixels(h0, h1)));
            }
            [0xff, _, high, low, ..] => {
                let length = usize::from(u16::from_be_bytes([high, low]));
                rest = rest.get(2 + length..)?;
            }
            _ => return None,
        }
    }
}

impl Browser {
    /// Shows the page at `percent`. Answers where the browser is.
    pub(super) async fn zoom(
        &self,
        bot: i64,
        percent: u64,
        state: &mut State,
    ) -> Result<Value, &'static str> {
        let frame = state.frame.as_ref();
        let frame = frame.and_then(|(_, picture)| jpeg_size(picture));
        state.zoom.measure(frame);
        state
            .zoom
            .measure(turn(bot).cast.picture(jpeg_size).flatten());
        state.zoom.changed = true;
        let size = state.zoom.size(percent);
        let command = json!(["set", "viewport", size.0.to_string(), size.1.to_string()]);
        let (_, answer) = self.act(bot, vec![command], &state.guard).await?;
        turn(bot).cast.resized(size);
        // The pointer may rest outside the page now.
        state.pointed = false;
        state.zoom.percent = Some(percent);
        state.zoom.changed = percent != FULL;
        if let Some(shown) = answer["tab"].as_str() {
            state.zoom.tabs.insert(shown.to_owned(), percent);
        }
        Ok(answer)
    }

    /// Before an action that only the bot takes, see the module. Should it
    /// fail, as while a dialog is open, the next one tries again.
    pub(super) async fn unzoom(&self, bot: i64, action: &Action<'_>, state: &mut State) {
        if !matches!(
            action,
            Action::Snapshot { .. }
                | Action::Screenshot
                | Action::Read { .. }
                | Action::Tabs
                | Action::Observe { .. }
                | Action::Resume(_)
        ) || (!state.zoom.changed && state.zoom.tabs.values().all(|zoom| *zoom == FULL))
        {
            return;
        }
        let Ok(tabs) = self.tabs(bot).await else {
            return;
        };
        let open = |id: &String| tabs.iter().any(|tab| tab.id == *id);
        state.zoom.tabs.retain(|id, _| open(id));
        let shown = tabs.iter().find(|tab| tab.active);
        if state.zoom.changed || shown.is_some_and(|tab| state.zoom.outdated(&tab.id)) {
            let _retried_later = self.zoom(bot, FULL, state).await;
        }
    }

    /// After an action that left the tab `shown` active: gives it the current
    /// zoom if it still has another one.
    pub(super) async fn keep_zoom(&self, bot: i64, shown: &Value, state: &mut State) {
        if let Some(percent) = state.zoom.percent
            && shown.as_str().is_some_and(|tab| state.zoom.outdated(tab))
        {
            // The action itself worked; the next one tries again.
            let _retried_later = self.zoom(bot, percent, state).await;
        }
    }

    /// After `new_tab`, whatever became of its page: agent-browser gave the
    /// tab the viewport it was told last.
    pub(super) async fn note_new_tab(&self, bot: i64, state: &mut State) {
        if let Some(percent) = state.zoom.percent
            && let Ok(tabs) = self.tabs(bot).await
            && let Some(tab) = tabs.into_iter().find(|tab| tab.active)
        {
            state.zoom.tabs.entry(tab.id).or_insert(percent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_the_one_chrome_starts_with_and_fits_at_every_zoom() {
        let size = format!("--window-size={},{}", WINDOW.0, WINDOW.1);
        assert!(super::super::CHROME_ARGS.split('\n').any(|arg| arg == size));
        for percent in ZOOMS {
            let (width, height) = Zoom::default().size(percent);
            assert!(width.max(height) <= super::super::MAX_PIXELS, "{percent}");
        }
    }

    #[test]
    fn a_jpeg_names_its_size_behind_other_segments() {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2];
        jpeg.extend([0xff, 0xc0, 0, 17, 8, 3, 9, 6, 0, 3]);
        assert_eq!(jpeg_size(&jpeg), Some((1_536, 777)));
        for end in 0..jpeg.len() - 1 {
            assert_eq!(jpeg_size(&jpeg[..end]), None);
        }
        assert_eq!(jpeg_size(&[0xff, 0xd8, 0xff, 0xe0, 0xff, 0xff, 0]), None);
    }
}
