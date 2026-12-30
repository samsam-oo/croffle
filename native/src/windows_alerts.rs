//! Windows live alerts. Only the engine origin and its non-secret pairing
//! binding survive a restart. The click destination stays in this process;
//! Windows sees plain text, never a URL, key, binding or activation arguments.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use tauri::image::Image;

use crate::notifications::{Action, Target, valid_id};
use crate::{INVALID, UNAVAILABLE, file};

#[cfg(windows)]
pub(crate) use system::*;

const FILE: &str = "windows-notifications.json";

/// Sync may restore an existing opt-in but never make one, not even for a
/// new pairing with the same server. No permission check is needed to stop.
fn choice(
    dir: &Path,
    origin: &str,
    action: Action,
    binding: Option<&str>,
    allowed: impl FnOnce() -> Result<(), &'static str>,
) -> Result<bool, &'static str> {
    let mut saved: BTreeMap<String, String> = match fs::read(dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if error.kind() == ErrorKind::NotFound => BTreeMap::new(),
        Err(_) => return Err(UNAVAILABLE),
    };
    let enabled = action != Action::Disable;
    if enabled {
        let binding = binding.filter(|id| valid_id(id)).ok_or(INVALID)?;
        let matches = saved.get(origin).is_some_and(|id| id == binding);
        if !matches && action != Action::Enable {
            return Ok(false);
        }
        allowed()?;
        if matches {
            return Ok(true);
        }
        saved.insert(origin.to_owned(), binding.to_owned());
    } else if saved.remove(origin).is_none() {
        return Ok(false);
    }
    let bytes = serde_json::to_vec(&saved).map_err(|_| UNAVAILABLE)?;
    file::replace(dir, FILE, &bytes).map_err(|_| UNAVAILABLE)?;
    Ok(enabled)
}

/// Each opt-in has a distinct identity, even after disabling and re-enabling
/// on the same pairing. Like the page, retain only the latest unconsumed tap.
#[derive(Default)]
struct Live {
    binding: Option<Arc<str>>,
    tap: Option<Target>,
}

impl Live {
    fn enable(&mut self, binding: &str) {
        if self.binding.as_deref() != Some(binding) {
            self.tap = None;
            self.binding = Some(Arc::from(binding));
        }
    }

    fn activate(&mut self, issued: &Arc<str>, target: Target) -> bool {
        if self
            .binding
            .as_ref()
            .is_some_and(|now| Arc::ptr_eq(now, issued))
        {
            self.tap = Some(target);
            true
        } else {
            false
        }
    }
}

/// Tauri's numeric badge isn't available on Windows. Draw a small overlay
/// instead, with three-by-five glyphs for 0–9 and +. Cap the label at 99+.
fn overlay(count: u32) -> Option<Image<'static>> {
    const GLYPHS: [[u8; 5]; 11] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 1, 1],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
        [0, 2, 7, 2, 0],
    ];
    let (label, len) = match count as usize {
        0 => return None,
        n @ 1..=9 => ([n, 0, 0], 1),
        n @ 10..=99 => ([n / 10, n % 10, 0], 2),
        _ => ([9, 9, 10], 3),
    };
    let digits = &label[..len];
    let width = if digits.len() == 3 { 2 } else { 4 };
    let left = (32 - (4 * digits.len() - 1) * width) / 2;
    let mut rgba = vec![0; 32 * 32 * 4];
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % 32, i / 32);
        let dx = x.abs_diff(x.clamp(8, 23));
        let dy = y.abs_diff(y.clamp(8, 23));
        if dx * dx + dy * dy > 64 {
            continue;
        }
        *pixel = [206, 35, 55, 255];
        if x >= left && (6..26).contains(&y) {
            let column = (x - left) / width;
            if let Some(&digit) = digits.get(column / 4)
                && GLYPHS[digit][(y - 6) / 4] & (4 >> (column % 4)) != 0
            {
                *pixel = [255; 4];
            }
        }
    }
    Some(Image::new_owned(rgba, 32, 32))
}

#[cfg(windows)]
mod system {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use tauri::{AppHandle, Manager};
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier,
        ToastTemplateType,
    };
    use windows::core::{HSTRING, IInspectable, h};
    use zeroize::Zeroizing;

    use super::*;
    use crate::notifications::{Alert, Failure};
    use crate::{EngineCaller, FORBIDDEN, LiveAlert, MAIN, Session, config_dir, desktop, language};

    #[derive(Default)]
    pub(crate) struct Alerts(Mutex<Live>);

    impl Alerts {
        fn lock(&self) -> MutexGuard<'_, Live> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    // The installed Start menu shortcut uses Tauri's bundle identifier as
    // its AppUserModelID. Never borrow another app's notification identity.
    fn app_id(app: &AppHandle) -> HSTRING {
        HSTRING::from(app.config().identifier.as_str())
    }

    fn notifier(app: &AppHandle) -> Result<ToastNotifier, &'static str> {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id(app))
            .map_err(|_| UNAVAILABLE)?;
        if notifier.Setting().map_err(|_| UNAVAILABLE)? != NotificationSetting::Enabled {
            return Err(Failure::Denied.code());
        }
        Ok(notifier)
    }

    fn badge(app: &AppHandle, count: u32) -> Result<(), &'static str> {
        app.get_webview_window(MAIN)
            .ok_or(UNAVAILABLE)?
            .set_overlay_icon(overlay(count))
            .map_err(|_| UNAVAILABLE)
    }

    fn clear(app: &AppHandle, live: &mut Live) {
        *live = Live::default();
        let _ = badge(app, 0);
        let _ = ToastNotificationManager::History()
            .and_then(|history| history.ClearWithId(&app_id(app)));
    }

    /// Leave this session without withdrawing its saved choice.
    pub(crate) fn reset(app: &AppHandle) {
        clear(app, &mut app.state::<Alerts>().lock());
    }

    /// A new key at the same origin must opt in for itself. As with disconnect,
    /// failure to clear saved preferences must not prevent a key change.
    pub(crate) fn forget(app: &AppHandle, session: &Session) {
        let alerts = app.state::<Alerts>();
        let mut live = alerts.lock();
        if session.is_open() {
            clear(app, &mut live);
        }
        if let Ok(dir) = config_dir(app) {
            let _ = choice(
                &dir,
                session.engine().origin.as_str(),
                Action::Disable,
                None,
                || Ok(()),
            );
        }
    }

    #[tauri::command]
    pub(crate) async fn windows_notifications(
        caller: EngineCaller,
        app: AppHandle,
        action: Action,
        binding: Option<String>,
    ) -> Result<bool, &'static str> {
        if !caller.0.settled().await {
            return Err(FORBIDDEN);
        }
        let session = caller.0.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let alerts = app.state::<Alerts>();
            let mut live = alerts.lock();
            if !session.is_open() {
                return Err(FORBIDDEN);
            }
            let engine = session.engine();
            let allowed = || {
                if engine
                    .keys
                    .load()
                    .map_err(|_| UNAVAILABLE)?
                    .map(Zeroizing::new)
                    .is_none()
                {
                    return Err(FORBIDDEN);
                }
                notifier(&app)?;
                Ok(())
            };
            let result = choice(
                &config_dir(&app).map_err(|_| UNAVAILABLE)?,
                engine.origin.as_str(),
                action,
                binding.as_deref(),
                allowed,
            );
            if let (Ok(true), Some(binding)) = (result, binding) {
                live.enable(&binding);
            } else if live.binding.is_some() || action == Action::Disable {
                clear(&app, &mut live);
            }
            result
        })
        .await
        .map_err(|_| UNAVAILABLE)?;
        caller.answer(result)
    }

    /// Only WinRT can supply the click. The event wakes a possibly already
    /// focused page, which takes the destination separately and rechecks it.
    fn clicked(app: &AppHandle, session: &Session, issued: &Arc<str>, target: Target) {
        let alerts = app.state::<Alerts>();
        let mut live = alerts.lock();
        if !session.is_open() || !live.activate(issued, target) {
            return;
        }
        drop(live);
        desktop::show(app);
        if let Some(window) = app.get_webview_window(MAIN) {
            let _ = window.eval("window.dispatchEvent(new Event('croffle-notification-open'))");
        }
    }

    fn show(
        notifier: &ToastNotifier,
        app: AppHandle,
        session: Session,
        issued: Arc<str>,
        alert: Alert,
    ) -> windows::core::Result<()> {
        let xml = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
        let lines = xml.GetElementsByTagName(h!("text"))?;
        // Text nodes, not markup or command-line arguments.
        lines
            .Item(0)?
            .SetInnerText(&HSTRING::from(alert.title.as_deref().unwrap_or("Croffle")))?;
        lines.Item(1)?.SetInnerText(&HSTRING::from(
            alert
                .body
                .as_deref()
                .unwrap_or_else(|| language::text("New activity", "새 활동")),
        ))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        let destination = Mutex::new(Some(alert.target));
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
            move |_, _| {
                if let Some(target) = destination
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
                {
                    let (handle, session, issued) =
                        (app.clone(), session.clone(), Arc::clone(&issued));
                    let _ =
                        app.run_on_main_thread(move || clicked(&handle, &session, &issued, target));
                }
                Ok(())
            },
        ))?;
        notifier.Show(&toast)
    }

    #[tauri::command]
    pub(crate) fn windows_notify(
        caller: EngineCaller,
        app: AppHandle,
        alert: LiveAlert,
    ) -> Result<(), &'static str> {
        let alert = alert.0;
        if !alert.valid() {
            return Err(INVALID);
        }
        let alerts = app.state::<Alerts>();
        let live = alerts.lock();
        if !caller.0.is_open() {
            return Err(FORBIDDEN);
        }
        let issued = live
            .binding
            .as_ref()
            .filter(|id| id.as_ref() == alert.target.binding.as_str())
            .ok_or(FORBIDDEN)?;
        show(
            &notifier(&app)?,
            app.clone(),
            caller.0,
            Arc::clone(issued),
            alert,
        )
        .map_err(|_| UNAVAILABLE)
    }

    #[tauri::command]
    pub(crate) fn notification_open(
        caller: EngineCaller,
        app: AppHandle,
    ) -> Result<Option<Target>, &'static str> {
        let alerts = app.state::<Alerts>();
        let mut live = alerts.lock();
        if !caller.0.is_open() {
            return Err(FORBIDDEN);
        }
        Ok(live.tap.take())
    }

    #[tauri::command]
    pub(crate) fn set_unread_count(
        caller: EngineCaller,
        app: AppHandle,
        count: u32,
    ) -> Result<(), &'static str> {
        let alerts = app.state::<Alerts>();
        let live = alerts.lock();
        if !caller.0.is_open() {
            return Err(FORBIDDEN);
        }
        if count != 0 && (live.binding.is_none() || notifier(&app).is_err()) {
            return badge(&app, 0);
        }
        badge(&app, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "https://engine.example.com";
    const OTHER: &str = "https://other.example.com";
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn sync_cannot_enable_a_different_server_or_replacement_pairing() {
        let dir = tempfile::tempdir().expect("directory");
        let set = |origin, action, binding| choice(dir.path(), origin, action, binding, || Ok(()));
        assert_eq!(set(HERE, Action::Enable, Some(A)), Ok(true));
        assert_eq!(set(OTHER, Action::Sync, Some(A)), Ok(false));
        assert_eq!(set(HERE, Action::Sync, Some(B)), Ok(false));
        assert_eq!(set(OTHER, Action::Enable, Some(B)), Ok(true));
        assert_eq!(set(HERE, Action::Disable, None), Ok(false));
        assert_eq!(set(HERE, Action::Sync, Some(A)), Ok(false));
        assert_eq!(set(OTHER, Action::Sync, Some(B)), Ok(true));
    }

    #[test]
    fn disabled_or_denied_never_creates_an_opt_in() {
        let dir = tempfile::tempdir().expect("directory");
        let set = |action, binding| choice(dir.path(), HERE, action, binding, || Err("denied"));
        assert_eq!(set(Action::Enable, Some("invalid")), Err(INVALID));
        assert_eq!(set(Action::Enable, Some(A)), Err("denied"));
        assert_eq!(set(Action::Sync, Some(A)), Ok(false));
        assert_eq!(set(Action::Disable, None), Ok(false));
    }

    #[test]
    fn an_old_click_cannot_follow_a_new_opt_in_even_on_the_same_pairing() {
        let target = || Target {
            binding: A.to_owned(),
            session_id: "inbox".to_owned(),
        };
        let mut live = Live::default();
        live.enable(A);
        let previous = Arc::clone(live.binding.as_ref().expect("enabled"));
        live.enable(A);
        assert!(live.activate(&previous, target()));
        assert!(live.tap.take() == Some(target()));
        live = Live::default();
        live.enable(A);
        assert!(!live.activate(&previous, target()));
        assert!(live.tap.is_none());
    }

    #[test]
    fn badge_clears_at_zero_and_caps_only_the_visible_number() {
        let icon = |n| overlay(n).expect("visible badge");
        assert!(overlay(0).is_none());
        assert_ne!(icon(9).rgba(), icon(10).rgba());
        assert_ne!(icon(99).rgba(), icon(100).rgba());
        assert_eq!(icon(100).rgba(), icon(u32::MAX).rgba());
    }
}
