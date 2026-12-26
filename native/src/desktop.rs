//! The app in the menu bar (macOS) or tray (Windows), and the node on this
//! computer as the engine's page shows and changes it.
//!
//! Closing the main window hides it while there is an icon to bring it back.
//!
//! The page is not trusted with the node. It can stop it, but what it asks
//! to start, change, or remove happens only once the user agrees in a dialog
//! of the system that says what it is; see [`confirm`]. An agreement holds
//! for one engine and one device key; see [`consent`]. The menu only opens
//! the page's own view of the node.
//!
//! A node that the user started starts again with the app, without a
//! question, until they stop it; see [`resume`]. Whatever else ends the node,
//! such as quitting or leaving the engine, does not change that.

mod confirm;
mod consent;
mod icon;
mod menu;
#[cfg(target_os = "macos")]
pub(crate) mod screen;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use tauri::menu::{Menu, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{AppHandle, Manager as _, RunEvent, State, Webview, WebviewWindow, WindowEvent, Wry};
use tokio::sync::{Notify, oneshot};

use crate::managed::{Manager, Setup, Snapshot};
use crate::shell::{Session, Shell};
use crate::{EngineCaller, FORBIDDEN, INVALID, MAIN, UNAVAILABLE};
use confirm::{Access, Question};
use consent::Consent;
use menu::{Action, Item};

/// The permissions of the engine page for the commands here.
pub(crate) const PERMISSIONS: [&str; 4] = [
    "allow-computer-info",
    "allow-computer-start",
    "allow-computer-stop",
    "allow-computer-cancel",
];

/// Marks the page as shown in an app that has the commands here and sends the
/// events `croffle-hide`, `croffle-show`, `croffle-node`, and
/// `croffle-show-node`; see [`report`] and [`act`].
pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleDesktop = 'true';";

const HIDE_EVENT: &str = "window.dispatchEvent(new Event('croffle-hide'))";
const SHOW_EVENT: &str = "window.dispatchEvent(new Event('croffle-show'))";

/// Rejection where the node does not run.
const UNSUPPORTED: &str = "unsupported";
/// Rejection when the home folder cannot be shared now.
const FOLDER: &str = "folder";
/// Rejection when the user did not agree. Nothing has changed.
const CANCELLED: &str = "cancelled";

/// macOS leaves full screen with an animation. A window hidden before its
/// end leaves an empty screen behind.
const LEAVE_FULL_SCREEN: Duration = Duration::from_secs(1);

/// Pointing at the icon asks the engine again at most this often.
const REFRESH_EVERY: Duration = Duration::from_secs(15);

/// The node as the page got it last, and the epoch of that; see [`consent`].
struct Shown {
    epoch: u64,
    node: Snapshot,
}

/// Kept as managed state.
pub(crate) struct Desktop {
    manager: Arc<Manager>,
    consent: Consent,
    /// Whether the node runs on this version of the system.
    supported: bool,
    /// Whether the user closed the main window.
    hidden: AtomicBool,
    /// Absent when the system refused it; closing the window then quits.
    tray: OnceLock<TrayIcon>,
    shown: Mutex<Option<Shown>>,
    /// Held while the user is asked, so that questions never pile up.
    asking: tokio::sync::Mutex<()>,
    /// Asks the engine about the node again.
    refresh: Notify,
}

impl Desktop {
    pub(crate) fn new() -> Self {
        Self {
            manager: Arc::default(),
            consent: Consent::new(),
            supported: supported(),
            hidden: AtomicBool::new(false),
            tray: OnceLock::new(),
            shown: Mutex::default(),
            asking: tokio::sync::Mutex::default(),
            refresh: Notify::new(),
        }
    }

    /// A state of the node, or [`UNSUPPORTED`].
    fn state(&self) -> &'static str {
        if self.supported {
            self.manager.status()
        } else {
            UNSUPPORTED
        }
    }

    /// Whether the user can get back to a hidden window.
    fn resident(&self) -> bool {
        self.tray.get().is_some_and(|tray| {
            // Windows creates the icon even without a taskbar to show it.
            !cfg!(windows) || matches!(tray.rect(), Ok(Some(_)))
        })
    }

    /// What the page of `caller` may ask the user about: the node as it was
    /// shown there, and the epoch.
    fn proposed(&self, caller: &EngineCaller) -> Result<(u64, Snapshot), &'static str> {
        if !self.supported {
            return Err(UNSUPPORTED);
        }
        self.visible()?;
        let epoch = self.consent.epoch();
        let origin = caller.0.engine().origin.as_str();
        let node = lock(&self.shown)
            .as_ref()
            .filter(|shown| shown.epoch == epoch && shown.node.origin == origin)
            .map(|shown| shown.node.clone())
            .ok_or(FORBIDDEN)?;
        caller.answer(Ok((epoch, node)))
    }

    /// Refuses what only a click can ask for while nobody can have clicked,
    /// because the window is not there.
    fn visible(&self) -> Result<(), &'static str> {
        if self.hidden.load(Ordering::Relaxed) {
            Err(FORBIDDEN)
        } else {
            Ok(())
        }
    }

    /// Asks the user in a dialog on the main window; [`CANCELLED`] unless
    /// they agree. Also without asking while another question is open.
    async fn ask(&self, app: &AppHandle, question: Question) -> Result<(), &'static str> {
        let _asking = self.asking.try_lock().map_err(|_| CANCELLED)?;
        let window = app.get_webview_window(MAIN).ok_or(UNAVAILABLE)?;
        let (sender, receiver) = oneshot::channel();
        let Question {
            title,
            text,
            accept,
        } = question;
        app.run_on_main_thread(move || {
            if !can_attach(&window) {
                return;
            }
            // The first button is the default one, so it is the one that
            // changes nothing. Closing the dialog is no button's answer, and
            // Escape is that or, by its title on macOS, "Cancel".
            let buttons = rfd::MessageButtons::OkCancelCustom("Cancel".into(), accept.into());
            let answer = rfd::AsyncMessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title(title)
                .set_description(text)
                .set_buttons(buttons)
                .set_parent(&window)
                .show();
            let _ = sender.send(answer);
        })
        .map_err(|_| UNAVAILABLE)?;
        match receiver.await.map_err(|_| UNAVAILABLE)?.await {
            rfd::MessageDialogResult::Custom(button) if button == accept => Ok(()),
            _ => Err(CANCELLED),
        }
    }

    /// Does what the user agreed to in `epoch`, unless that has ended.
    async fn run<T>(
        &self,
        epoch: u64,
        work: impl Future<Output = Result<T, &'static str>>,
    ) -> Result<T, &'static str> {
        let result = self.consent.run(epoch, || self.manager.stop(), work).await;
        self.refresh.notify_one();
        result
    }
}

/// Whether a dialog can be attached to `window`. For one that is not, macOS
/// has another kind, where Escape could stand for the second button.
fn can_attach(window: &WebviewWindow) -> bool {
    #[cfg(target_os = "macos")]
    let handle = window.ns_window();
    #[cfg(windows)]
    let handle = window.hwnd();
    // Only tests are built here.
    #[cfg(not(any(target_os = "macos", windows)))]
    let handle = window.gtk_window();
    handle.is_ok()
}

fn lock<T>(shown: &Mutex<T>) -> MutexGuard<'_, T> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

fn session(app: &AppHandle) -> Option<Session> {
    app.state::<Arc<Shell>>().session()
}

/// Adds the icon. Without one the app is an ordinary window.
pub(crate) fn install(app: &AppHandle) {
    match tray(app) {
        Ok(tray) => {
            let _ = app.state::<Desktop>().tray.set(tray);
        }
        Err(error) => eprintln!("croffle-native: no icon: {error}"),
    }
    tauri::async_runtime::spawn(keep_state(app.clone()));
    tauri::async_runtime::spawn(keep_node(app.clone()));
}

fn tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let entered = Mutex::new(None::<Instant>);
    let state = app.state::<Desktop>().state();
    TrayIconBuilder::with_id("croffle")
        .icon_templated(icon::image(menu::badge(state)))
        .tooltip("croffle")
        .menu(&native_menu(app, &menu::items(state))?)
        .on_menu_event(|app, event| {
            if let Some(action) = Action::from_id(event.id().as_ref()) {
                act(app, action);
            }
        })
        .on_tray_icon_event(move |tray, event| {
            if !matches!(event, TrayIconEvent::Enter { .. }) {
                return;
            }
            let mut entered = lock(&entered);
            if entered.is_none_or(|last| last.elapsed() >= REFRESH_EVERY) {
                *entered = Some(Instant::now());
                tray.app_handle().state::<Desktop>().refresh.notify_one();
            }
        })
        .build(app)
}

fn native_menu(app: &AppHandle, items: &[Item]) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    for item in items {
        match item {
            Item::Text(text) => {
                menu.append(&MenuItemBuilder::new(*text).enabled(false).build(app)?)?;
            }
            Item::Action(action, text) => {
                menu.append(&MenuItemBuilder::with_id(action.id(), text).build(app)?)?;
            }
            Item::Separator => menu.append(&PredefinedMenuItem::separator(app)?)?,
        }
    }
    Ok(menu)
}

/// Shows every change of the node in the menu, the icon, and the engine's
/// page.
async fn keep_state(app: AppHandle) {
    let desktop = app.state::<Desktop>();
    let mut states = desktop.manager.phases();
    let mut before = *states.borrow_and_update();
    loop {
        draw(&app, &desktop);
        if let Some(main) = app.get_webview_window(MAIN) {
            report(main.as_ref());
        }
        if states.changed().await.is_err() {
            return;
        }
        let state = *states.borrow_and_update();
        // The engine's side may be news as well, but not after a task.
        if before != "busy" && matches!(state, "ready" | "waiting" | "denied" | "removed") {
            desktop.refresh.notify_one();
        }
        before = state;
    }
}

fn draw(app: &AppHandle, desktop: &Desktop) {
    let Some(tray) = desktop.tray.get() else {
        return;
    };
    let state = desktop.state();
    if let Ok(menu) = native_menu(app, &menu::items(state)) {
        let _ = tray.set_menu(Some(menu));
    }
    let _ = tray.set_icon_templated(Some(icon::image(menu::badge(state))));
    let _ = tray.set_tooltip(Some(format!("croffle\n{}", menu::status(state))));
}

/// Tells the engine's page in `main` the state of the node, in one word.
fn report(main: &Webview) {
    let state = main.state::<Desktop>().state();
    tell(
        main,
        &format!(
            "document.documentElement.dataset.croffleNode = '{state}'; \
             window.dispatchEvent(new Event('croffle-node'));"
        ),
    );
}

/// Runs `script` in the page of the open engine, and in no page that the
/// window shows by then instead.
fn tell(main: &Webview, script: &str) {
    if let Some(session) = session(main.app_handle()) {
        let origin = session.engine().origin.as_str();
        let _ = main.eval(format!(
            "if (location.origin === '{origin}' && document.documentElement) {{ {script} }}"
        ));
    }
}

/// Resumes the node once, and then asks the engine about it when something
/// calls for that.
async fn keep_node(app: AppHandle) {
    let desktop = app.state::<Desktop>();
    if !desktop.supported {
        return;
    }
    resume(&app, &desktop).await;
    loop {
        desktop.refresh.notified().await;
        if let Some(session) = session(&app) {
            // An error leaves the last state.
            let _ = desktop.manager.snapshot(&session).await;
        }
    }
}

/// Starts the node again at the engine that the app started with, if it is to
/// start with the app there. Tried once: not at an engine chosen later, nor
/// when the page loads again or the device key changes.
async fn resume(app: &AppHandle, desktop: &Desktop) {
    let Some(session) = app.state::<Arc<Shell>>().launched().await else {
        return;
    };
    let work = desktop.manager.resume_on_launch(&session);
    // Nobody waits for an answer. The state says how it went.
    let _ = desktop.run(desktop.consent.epoch(), work).await;
}

fn act(app: &AppHandle, action: Action) {
    match action {
        Action::Open => show(app),
        Action::Node => {
            show(app);
            if let Some(main) = app.get_webview_window(MAIN) {
                tell(
                    main.as_ref(),
                    "window.dispatchEvent(new Event('croffle-show-node'));",
                );
            }
        }
        Action::Quit => quit(app),
    }
}

fn quit(app: &AppHandle) {
    app.state::<Desktop>().manager.stop();
    app.exit(0);
}

/// Stops the node and ends everything allowed so far, because the window
/// left the engine or the device key changes.
pub(crate) fn revoke(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    desktop.consent.revoke();
    desktop.manager.reset();
    desktop.refresh.notify_one();
}

/// Runs `change` of the device key with the node stopped.
pub(crate) async fn change_key<T>(app: &AppHandle, change: impl Future<Output = T>) -> T {
    let desktop = app.state::<Desktop>();
    desktop.consent.change(|| revoke(app), change).await
}

/// Forgets the node of `session` on this computer, not on the engine.
pub(crate) async fn forget(app: &AppHandle, session: &Session) -> Result<(), &'static str> {
    app.state::<Desktop>().manager.forget(session).await
}

/// Brings the main window to the front.
pub(crate) fn show(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let hidden = app.state::<Desktop>().hidden.swap(false, Ordering::Relaxed);
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    if hidden {
        let _ = window.eval(SHOW_EVENT);
    }
}

/// Tells a page that loads in the main webview what it missed. The state of
/// the node goes there early as well, for the page's first view.
pub(crate) fn loaded(main: &Webview, page: &PageLoadPayload<'_>) {
    report(main);
    if page.event() == PageLoadEvent::Finished
        && main.state::<Desktop>().hidden.load(Ordering::Relaxed)
    {
        let _ = main.eval(HIDE_EVENT);
    }
}

pub(crate) fn on_event(app: &AppHandle, event: &RunEvent) {
    match event {
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } if label == MAIN => {
            api.prevent_close();
            if app.state::<Desktop>().resident() {
                hide(app);
            } else {
                quit(app);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows,
            ..
        } => {
            if !has_visible_windows || app.state::<Desktop>().hidden.load(Ordering::Relaxed) {
                show(app);
            }
        }
        // Also for Command-Q and the end of the login session. The node ends
        // with the pipe to it at the latest.
        RunEvent::Exit => app.state::<Desktop>().manager.stop(),
        _ => {}
    }
}

fn hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let desktop = app.state::<Desktop>();
    desktop.hidden.store(true, Ordering::Relaxed);
    // First, so that the page can still end what is open in it.
    let _ = window.eval(HIDE_EVENT);
    if cfg!(target_os = "macos") && window.is_fullscreen().unwrap_or(false) {
        let _ = window.set_fullscreen(false);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(LEAVE_FULL_SCREEN).await;
            // Unless the user is back already.
            if app.state::<Desktop>().hidden.load(Ordering::Relaxed) {
                let _ = window.hide();
                explain(&app);
            }
        });
    } else {
        let _ = window.hide();
        explain(app);
    }
}

/// Says once where the app went.
fn explain(app: &AppHandle) {
    const PLACE: &str = if cfg!(target_os = "macos") {
        "You find it in the menu bar at the top of the screen."
    } else {
        "You find it in the notification area of the taskbar, perhaps under the arrow."
    };
    static EXPLAINED: AtomicBool = AtomicBool::new(false);
    if EXPLAINED.swap(true, Ordering::Relaxed)
        || app
            .path()
            .app_config_dir()
            .is_ok_and(|dir| already_noted(&dir))
    {
        return;
    }
    let _ = app.run_on_main_thread(|| {
        let notice = rfd::AsyncMessageDialog::new()
            .set_title("croffle is still open")
            .set_description(format!("{PLACE} To end it, choose “Quit croffle” there."))
            .show();
        tauri::async_runtime::spawn(notice);
    });
}

/// Whether the notice was shown before; notes that it is shown now. Shown
/// again after a restart if that cannot be saved.
fn already_noted(dir: &Path) -> bool {
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::File::create_new(dir.join("still-open-explained")))
        .is_err_and(|error| error.kind() == std::io::ErrorKind::AlreadyExists)
}

#[cfg(target_os = "macos")]
fn supported() -> bool {
    std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .is_ok_and(|output| runs_node(&String::from_utf8_lossy(&output.stdout)))
}

#[cfg(not(target_os = "macos"))]
fn supported() -> bool {
    true
}

/// Whether the node runs on this version of macOS: 14 or later.
#[cfg(any(target_os = "macos", test))]
fn runs_node(version: &str) -> bool {
    version
        .trim()
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 14)
}

/// The node as the page shows it. What the page asks for later is about this
/// answer.
#[tauri::command]
pub(crate) async fn computer_info(
    caller: EngineCaller,
    desktop: State<'_, Desktop>,
) -> Result<Snapshot, &'static str> {
    if !desktop.supported {
        return Err(UNSUPPORTED);
    }
    let epoch = desktop.consent.epoch();
    let node = caller.answer(desktop.manager.snapshot(&caller.0).await)?;
    let mut shown = lock(&desktop.shown);
    if desktop.consent.epoch() != epoch {
        return Err(FORBIDDEN);
    }
    *shown = Some(Shown {
        epoch,
        node: node.clone(),
    });
    Ok(node)
}

/// Sets the node up or changes it with a `setup`; without one, starts the
/// node that is set up already. Asks the user first.
#[tauri::command]
pub(crate) async fn computer_start(
    caller: EngineCaller,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    setup: serde_json::Value,
) -> Result<(), &'static str> {
    let setup: Option<Setup> = serde_json::from_value(setup).map_err(|_| INVALID)?;
    let setup = setup.map(Setup::checked).transpose()?;
    let (epoch, shown) = desktop.proposed(&caller)?;
    if !shown.home_available {
        return Err(FOLDER);
    }
    if setup.is_none() && shown.needs_review {
        return Err(FORBIDDEN);
    }
    let name = |id: i64| {
        let bot = shown.bots.iter().find(|bot| bot.id == id)?;
        Some(bot.name.as_str())
    };
    let question = match &setup {
        Some(setup) => {
            if setup.bot_ids.iter().flatten().any(|id| name(*id).is_none()) {
                return Err(INVALID);
            }
            let access = Access {
                origin: &shown.origin,
                scopes: setup.scopes,
                bot_ids: setup.bot_ids.as_deref(),
                name,
            };
            confirm::allow(&access, menu::running(desktop.state()))
        }
        None => confirm::start(&Access {
            origin: &shown.origin,
            scopes: shown.scopes,
            bot_ids: shown.bot_ids.as_deref(),
            name,
        }),
    };
    desktop.ask(&app, question).await?;
    let start = desktop.manager.start(&caller.0, &shown, setup);
    desktop.run(epoch, start).await
}

/// Works in every state, also without the engine, and asks nothing. The node
/// then no longer starts with the app. An error means that this could not be
/// saved; the node is stopped all the same.
#[tauri::command]
pub(crate) async fn computer_stop(
    caller: EngineCaller,
    desktop: State<'_, Desktop>,
) -> Result<(), &'static str> {
    desktop.manager.stop_by_user(&caller.0).await
}

/// Removes what a setup that failed halfway left on the engine. Asks the user
/// first.
#[tauri::command]
pub(crate) async fn computer_cancel(
    caller: EngineCaller,
    app: AppHandle,
    desktop: State<'_, Desktop>,
) -> Result<(), &'static str> {
    let (epoch, shown) = desktop.proposed(&caller)?;
    desktop.ask(&app, confirm::remove(&shown.origin)).await?;
    let cancel = desktop.manager.cancel(&caller.0, &shown);
    desktop.run(epoch, cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_node_needs_macos_14() {
        for version in ["14.0\n", "14.7.1", "26.1"] {
            assert!(runs_node(version), "{version}");
        }
        for version in ["12.7.6", "13.6", "10.16", "", "beta"] {
            assert!(!runs_node(version), "{version}");
        }
    }

    #[test]
    fn the_notice_is_noted_once() {
        let dir = tempfile::tempdir().expect("directory");
        let config = dir.path().join("new");
        assert!(!already_noted(&config));
        assert!(already_noted(&config));
    }
}
