//! Tells the engine's page that somebody is using this computer, whatever app
//! they are in. Only that: neither which app nor what they typed is read, and
//! nothing listens for input. The page works without it, from its own input.

use std::time::Duration;

use tauri::{AppHandle, Manager as _};

use super::tell;
use crate::MAIN;

const EVENT: &str = "window.dispatchEvent(new Event('croffle-input'));";

/// How often the system is asked, and how recent its last input must be.
const EVERY: Duration = Duration::from_secs(15);

pub(super) async fn watch(app: AppHandle) {
    loop {
        tokio::time::sleep(EVERY).await;
        if recent(idle())
            && let Some(main) = app.get_webview_window(MAIN)
        {
            tell(main.as_ref(), EVENT);
        }
    }
}

fn recent(idle: Option<Duration>) -> bool {
    idle.is_some_and(|idle| idle < EVERY)
}

/// The time since the last input, unless the screen is locked or the system
/// does not say.
#[cfg(target_os = "macos")]
fn idle() -> Option<Duration> {
    crate::macos::idle()
}

#[cfg(windows)]
fn idle() -> Option<Duration> {
    use winsafe::{GetLastInputInfo, GetTickCount64, HDESK, co};

    // Refused while the lock screen or another secure desktop has the input.
    HDESK::OpenInputDesktop(None, false, co::DESKTOP_RIGHTS::READOBJECTS).ok()?;
    // Before the clock, which must not be behind it.
    let last = GetLastInputInfo().ok()?.dwTime;
    Some(elapsed(GetTickCount64(), last))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn idle() -> Option<Duration> {
    None
}

/// Windows gives the time of the last input as the low 32 bits of its clock
/// in milliseconds, which start again from zero every 49.7 days.
#[cfg(any(windows, test))]
fn elapsed(now: u64, last: u32) -> Duration {
    Duration::from_millis(u64::from((now as u32).wrapping_sub(last)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_input_since_the_last_look_counts() {
        assert!(recent(Some(Duration::ZERO)));
        assert!(recent(Some(EVERY - Duration::from_millis(1))));
        assert!(!recent(Some(EVERY)));
        assert!(!recent(None));
    }

    #[test]
    fn the_clock_of_windows_may_start_again_between_input_and_now() {
        const TURN: u64 = 1 << 32;
        assert_eq!(elapsed(5_000, 2_000), Duration::from_secs(3));
        assert_eq!(
            elapsed(TURN + 1_000, u32::MAX - 999),
            Duration::from_secs(2)
        );
        assert_eq!(elapsed(3 * TURN + 5_000, 2_000), Duration::from_secs(3));
        // Input stamped ahead of the clock is not recent.
        assert!(!recent(Some(elapsed(1_000, 1_001))));
    }
}
