//! One global quick-chat shortcut, owned by the paired main engine session.
//!
//! Only the shell command is granted to the page; the plugin's raw IPC is not.
//! Its register/unregister calls dispatch synchronously to the main thread, so
//! they run on blocking workers. Neither the event handler nor teardown waits
//! for a worker, or takes the registration lock.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Deserialize;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{
    Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutEvent, ShortcutState,
};
use zeroize::Zeroizing;

use crate::shell::Session;
use crate::{EngineCaller, FORBIDDEN, INVALID, UNAVAILABLE};

/// Physical KeyboardEvent.code, not a layout-dependent accelerator string.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    code: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
}

impl Binding {
    fn shortcut(&self) -> Result<Shortcut, &'static str> {
        // Shift by itself still types text. A modifier key is never a code.
        if !(self.ctrl || self.alt || self.meta) || !allowed_code(&self.code) {
            return Err(INVALID);
        }
        let code = self.code.parse::<Code>().map_err(|_| INVALID)?;
        let mut modifiers = Modifiers::empty();
        modifiers.set(Modifiers::CONTROL, self.ctrl);
        modifiers.set(Modifiers::ALT, self.alt);
        modifiers.set(Modifiers::SHIFT, self.shift);
        modifiers.set(Modifiers::SUPER, self.meta);
        Ok(Shortcut::new(Some(modifiers), code))
    }
}

/// The same key set as the app's shortcut editor. Do not accept arbitrary
/// strings understood by the native accelerator parser, or media/modifier keys.
fn allowed_code(code: &str) -> bool {
    matches!(
        code,
        "Space"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "PageUp"
            | "PageDown"
            | "Home"
            | "End"
            | "Backquote"
            | "Minus"
            | "Equal"
            | "BracketLeft"
            | "BracketRight"
            | "Backslash"
            | "Semicolon"
            | "Quote"
            | "Comma"
            | "Period"
            | "Slash"
            | "F1"
            | "F2"
            | "F3"
            | "F4"
            | "F5"
            | "F6"
            | "F7"
            | "F8"
            | "F9"
            | "F10"
            | "F11"
            | "F12"
    ) || matches!(
        code.as_bytes(),
        [b'K', b'e', b'y', b'A'..=b'Z'] | [b'D', b'i', b'g', b'i', b't', b'0'..=b'9']
    )
}

#[derive(Default)]
struct Registration {
    shortcut: Option<Shortcut>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Register,
    Unregister,
}

impl Registration {
    /// Remove first: never reserve two system combinations, including while
    /// changing one. An OS refusal is an error, not an in-app-only fallback.
    fn replace(
        &mut self,
        desired: Option<Shortcut>,
        mut apply: impl FnMut(Operation, Shortcut) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if self.shortcut == desired {
            return Ok(());
        }
        if let Some(previous) = self.shortcut {
            apply(Operation::Unregister, previous)?;
            self.shortcut = None;
        }
        if let Some(shortcut) = desired {
            apply(Operation::Register, shortcut)?;
            self.shortcut = Some(shortcut);
        }
        Ok(())
    }
}

struct Active {
    shortcut: Shortcut,
    epoch: u64,
    session: Session,
}

#[derive(Default)]
struct Shortcuts {
    registration: Mutex<Registration>,
    active: Mutex<Option<Active>>,
    /// Every admitted change invalidates older key-store and OS work.
    epoch: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shortcuts {
    fn begin(&self) -> u64 {
        let mut active = lock(&self.active);
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        *active = None;
        epoch
    }

    fn admits(&self, epoch: u64) -> bool {
        self.epoch.load(Ordering::SeqCst) == epoch
    }

    fn replace(
        &self,
        epoch: u64,
        session: Session,
        desired: Option<Shortcut>,
        mut apply: impl FnMut(Operation, Shortcut) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let mut registration = lock(&self.registration);
        if !session.is_open() || !self.admits(epoch) {
            return Err(FORBIDDEN);
        }
        registration.replace(desired, &mut apply)?;
        let mut active = lock(&self.active);
        if !session.is_open() || !self.admits(epoch) {
            drop(active);
            registration.replace(None, apply)?;
            return Err(FORBIDDEN);
        }
        *active = desired.map(|shortcut| Active {
            shortcut,
            epoch,
            session,
        });
        Ok(())
    }

    fn release(
        &self,
        epoch: u64,
        apply: impl FnMut(Operation, Shortcut) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let mut registration = lock(&self.registration);
        if self.admits(epoch) {
            registration.replace(None, apply)?;
        }
        Ok(())
    }

    fn pressed(&self, event: ShortcutEvent) -> Option<(u64, Session)> {
        if event.state != ShortcutState::Pressed {
            return None;
        }
        let active = lock(&self.active);
        let active = active.as_ref()?;
        (event.id == active.shortcut.id() && active.session.is_open())
            .then(|| (active.epoch, active.session.clone()))
    }

    fn current(&self, epoch: u64) -> bool {
        lock(&self.active)
            .as_ref()
            .is_some_and(|active| active.epoch == epoch && active.session.is_open())
    }
}

fn apply(app: &AppHandle, operation: Operation, shortcut: Shortcut) -> Result<(), &'static str> {
    let plugin = app.global_shortcut();
    match operation {
        Operation::Register => plugin.register(shortcut),
        Operation::Unregister => plugin.unregister(shortcut),
    }
    .map_err(|_| UNAVAILABLE)
}

/// No plugin permission is added to either webview's capability.
pub(crate) fn install(builder: tauri::Builder<Wry>) -> tauri::Builder<Wry> {
    builder.manage(Arc::new(Shortcuts::default())).plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _, event| {
                let state = app.state::<Arc<Shortcuts>>();
                let Some((epoch, session)) = state.pressed(event) else {
                    return;
                };
                let app = app.clone();
                let main = app.clone();
                let _ = app.run_on_main_thread(move || {
                    // A queued press cannot open a window after disable,
                    // replacement, disconnect, or switching away and back.
                    if session.is_open() && main.state::<Arc<Shortcuts>>().current(epoch) {
                        crate::quick_chat::show(&main);
                    }
                });
            })
            .build(),
    )
}

/// Disables immediately, then releases the OS registration without blocking
/// the UI thread (the plugin itself dispatches to that thread).
pub(crate) fn clear(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<Shortcuts>>() else {
        return;
    };
    let state = Arc::clone(&state);
    let epoch = state.begin();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // A later binding owns cleanup if it has already replaced this one.
        let _ = state.release(epoch, |operation, shortcut| {
            apply(&app, operation, shortcut)
        });
    });
}

/// A null binding disables; only a paired main engine can enable one.
#[tauri::command]
pub(crate) async fn set_quick_chat_shortcut(
    caller: EngineCaller,
    app: AppHandle,
    binding: Option<Binding>,
) -> Result<(), &'static str> {
    caller.answer(Ok::<(), &'static str>(()))?;
    let desired = binding.as_ref().map(Binding::shortcut).transpose()?;
    let state = Arc::clone(&app.state::<Arc<Shortcuts>>());
    // Admit before the first await: key-store reads may finish out of order.
    // Changing a shortcut never destroys the quick window or its draft.
    let epoch = state.begin();
    if desired.is_some() {
        let engine = Arc::clone(caller.0.engine());
        let paired = crate::blocking(move || {
            engine
                .keys
                .load()
                .map(|key| key.map(Zeroizing::new).is_some())
        })
        .await
        .map_err(|_| UNAVAILABLE)?;
        caller.answer(if paired { Ok(()) } else { Err(FORBIDDEN) })?;
    }
    let session = caller.0.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        state.replace(epoch, session, desired, |operation, shortcut| {
            apply(&app, operation, shortcut)
        })
    })
    .await
    .map_err(|_| UNAVAILABLE)?;
    caller.answer(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::origin::EngineOrigin;
    use crate::shell::Shell;

    fn binding(code: &str) -> Binding {
        Binding {
            code: code.to_owned(),
            ctrl: true,
            alt: false,
            shift: false,
            meta: false,
        }
    }

    #[test]
    fn rejects_typing_and_modifier_codes_and_malformed_payloads() {
        for code in [
            "",
            "A",
            "Keya",
            "KeyAA",
            "Digit10",
            "ShiftLeft",
            "MetaRight",
            "Enter",
            "F13",
            "Ctrl+Space",
        ] {
            assert_eq!(binding(code).shortcut(), Err(INVALID), "{code}");
        }
        for shift in [false, true] {
            let mut key = binding("KeyA");
            key.ctrl = false;
            key.shift = shift;
            assert_eq!(key.shortcut(), Err(INVALID));
        }
        for json in [
            r#"{"code":"Space","ctrl":true,"alt":false,"shift":false}"#,
            r#"{"code":"Space","ctrl":true,"alt":false,"shift":false,"meta":false,"extra":true}"#,
            r#"{"code":"Space","ctrl":"true","alt":false,"shift":false,"meta":false}"#,
        ] {
            assert!(serde_json::from_str::<Binding>(json).is_err());
        }
    }

    #[test]
    fn physical_codes_and_platform_default_modifiers_are_preserved() {
        let mac = Binding {
            code: "Space".to_owned(),
            ctrl: false,
            alt: true,
            shift: true,
            meta: false,
        };
        assert_eq!(
            mac.shortcut(),
            Ok(Shortcut::new(
                Some(Modifiers::ALT | Modifiers::SHIFT),
                Code::Space
            ))
        );
        let windows = Binding {
            code: "Space".to_owned(),
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
        };
        assert_eq!(
            windows.shortcut(),
            Ok(Shortcut::new(
                Some(Modifiers::CONTROL | Modifiers::ALT),
                Code::Space
            ))
        );
        for code in ["KeyZ", "Digit0", "BracketLeft", "ArrowUp", "F12"] {
            assert!(binding(code).shortcut().is_ok(), "{code}");
        }
    }

    #[test]
    fn replacement_and_disable_release_the_old_binding_before_registering() {
        let first = binding("Space").shortcut().expect("first");
        let second = binding("KeyQ").shortcut().expect("second");
        let mut registration = Registration::default();
        let mut reserved = None;
        let mut calls = Vec::new();
        let mut apply = |operation, shortcut| {
            calls.push(operation);
            match operation {
                Operation::Register => {
                    assert!(reserved.is_none());
                    reserved = Some(shortcut);
                }
                Operation::Unregister => {
                    assert_eq!(reserved.take(), Some(shortcut));
                }
            }
            Ok(())
        };
        assert_eq!(registration.replace(Some(first), &mut apply), Ok(()));
        assert_eq!(registration.replace(Some(first), &mut apply), Ok(()));
        assert_eq!(registration.replace(Some(second), &mut apply), Ok(()));
        assert_eq!(registration.replace(None, &mut apply), Ok(()));
        assert_eq!(reserved, None);
        assert_eq!(
            calls,
            [
                Operation::Register,
                Operation::Unregister,
                Operation::Register,
                Operation::Unregister
            ]
        );
    }

    #[test]
    fn os_refusal_is_not_reported_as_a_registered_shortcut() {
        let first = binding("Space").shortcut().expect("first");
        let second = binding("KeyQ").shortcut().expect("second");
        let mut registration = Registration::default();
        assert_eq!(
            registration.replace(Some(first), |_, _| Err(UNAVAILABLE)),
            Err(UNAVAILABLE)
        );
        assert_eq!(registration.shortcut, None);
        assert_eq!(registration.replace(Some(first), |_, _| Ok(())), Ok(()));
        // A failed release must not register a second shortcut or lose track
        // of the still-reserved first one, so a subsequent disable retries it.
        assert_eq!(
            registration.replace(Some(second), |operation, _| {
                assert_eq!(operation, Operation::Unregister);
                Err(UNAVAILABLE)
            }),
            Err(UNAVAILABLE)
        );
        assert_eq!(registration.shortcut, Some(first));
        assert_eq!(
            registration.replace(Some(second), |operation, _| {
                if operation == Operation::Register {
                    Err(UNAVAILABLE)
                } else {
                    Ok(())
                }
            }),
            Err(UNAVAILABLE)
        );
        assert_eq!(registration.shortcut, None);
    }

    #[test]
    fn delayed_teardown_releases_old_binding_but_not_a_newly_enabled_one() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        let shell = Shell::launcher(None, Some(origin), None);
        let session = shell.session().expect("session");
        let shortcut = binding("Space").shortcut().expect("shortcut");
        let state = Shortcuts::default();
        let first = state.begin();
        assert_eq!(
            state.replace(first, session.clone(), Some(shortcut), |_, _| Ok(())),
            Ok(())
        );
        let clear = state.begin();
        let mut released = None;
        assert_eq!(
            state.release(clear, |operation, shortcut| {
                assert_eq!(operation, Operation::Unregister);
                released = Some(shortcut);
                Ok(())
            }),
            Ok(())
        );
        assert_eq!(released, Some(shortcut));
        assert_eq!(lock(&state.registration).shortcut, None);

        let latest = state.begin();
        assert_eq!(
            state.replace(latest, session, Some(shortcut), |_, _| Ok(())),
            Ok(())
        );
        assert_eq!(
            state.release(clear, |_, _| panic!("removed new binding")),
            Ok(())
        );
        assert_eq!(lock(&state.registration).shortcut, Some(shortcut));
        assert!(state.current(latest));
    }

    #[test]
    fn later_binding_and_disable_win_over_an_older_key_store_read() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        let shell = Shell::launcher(None, Some(origin), None);
        let session = shell.session().expect("session");
        let state = Shortcuts::default();
        let first = binding("Space").shortcut().expect("first");
        let second = binding("KeyQ").shortcut().expect("second");
        let old = state.begin();
        let latest = state.begin();
        assert_eq!(
            state.replace(
                latest,
                session.clone(),
                Some(second),
                |operation, shortcut| {
                    assert_eq!(operation, Operation::Register);
                    assert_eq!(shortcut, second);
                    Ok(())
                }
            ),
            Ok(())
        );
        assert_eq!(
            state.replace(old, session.clone(), Some(first), |_, _| {
                panic!("stale key-store result reached the OS")
            }),
            Err(FORBIDDEN)
        );
        assert!(state.current(latest));
        let disable = state.begin();
        assert_eq!(
            state.replace(disable, session.clone(), None, |operation, shortcut| {
                assert_eq!(operation, Operation::Unregister);
                assert_eq!(shortcut, second);
                Ok(())
            }),
            Ok(())
        );
        assert_eq!(
            state.replace(old, session, Some(first), |_, _| {
                panic!("stale read re-enabled a disabled shortcut")
            }),
            Err(FORBIDDEN)
        );
        assert!(!state.current(latest));
        assert_eq!(lock(&state.registration).shortcut, None);
    }

    #[test]
    fn a_change_during_os_registration_releases_the_stale_reservation() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        let shell = Shell::launcher(None, Some(origin), None);
        let session = shell.session().expect("session");
        let state = Shortcuts::default();
        let shortcut = binding("Space").shortcut().expect("shortcut");
        let first = state.begin();
        let mut latest = 0;
        let mut calls = Vec::new();
        assert_eq!(
            state.replace(first, session.clone(), Some(shortcut), |operation, _| {
                calls.push(operation);
                if operation == Operation::Register {
                    latest = state.begin();
                }
                Ok(())
            }),
            Err(FORBIDDEN)
        );
        assert_eq!(calls, [Operation::Register, Operation::Unregister]);
        assert!(!state.current(first));
        assert_eq!(lock(&state.registration).shortcut, None);
        assert_eq!(
            state.replace(latest, session, Some(shortcut), |operation, _| {
                assert_eq!(operation, Operation::Register);
                Ok(())
            }),
            Ok(())
        );
        assert!(state.current(latest));
    }

    #[test]
    fn release_events_stale_sessions_and_queued_presses_do_not_open_quick_chat() {
        let origin = EngineOrigin::parse("https://engine.example.com").expect("origin");
        let shell = Shell::launcher(None, Some(origin), None);
        let session = shell.session().expect("session");
        let shortcut = binding("Space").shortcut().expect("shortcut");
        let state = Shortcuts::default();
        *lock(&state.active) = Some(Active {
            shortcut,
            epoch: 1,
            session: session.clone(),
        });
        assert!(
            state
                .pressed(ShortcutEvent {
                    id: shortcut.id(),
                    state: ShortcutState::Released
                })
                .is_none()
        );
        assert!(
            state
                .pressed(ShortcutEvent {
                    id: shortcut.id() + 1,
                    state: ShortcutState::Pressed
                })
                .is_none()
        );
        let press = ShortcutEvent {
            id: shortcut.id(),
            state: ShortcutState::Pressed,
        };
        assert!(state.pressed(press).is_some());
        assert!(state.current(1));
        lock(&state.active).as_mut().expect("active").epoch = 2;
        assert!(!state.current(1));
        assert!(shell.leave(&session, None));
        assert!(state.pressed(press).is_none());
        assert!(!state.current(2));
        *lock(&state.active) = None;
        assert!(state.pressed(press).is_none());
    }
}
