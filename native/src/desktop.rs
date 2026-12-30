//! The app in the menu bar (macOS) or tray (Windows), and the node on this
//! computer as the engine's page shows and changes it.
//!
//! Closing the main window hides it while there is an icon to bring it back.
//!
//! The page is not trusted with the node. It can stop it, but what it asks
//! to start, change, or remove happens only once the user agrees in the
//! app's own window; see [`confirm`] and [`prompt`]. An agreement holds
//! for one engine and one device key; see [`consent`]. On Windows the
//! tray can also request a reviewed start or stop the node directly.
//!
//! A node that the user started starts again with the app, without a
//! question, until they stop it; see [`resume`]. Whatever else ends the node,
//! such as quitting or leaving the engine, does not change that.

mod bot_files;
mod confirm;
mod consent;
mod icon;
mod idle;
pub(crate) mod import;
pub(crate) mod link;
#[cfg(any(windows, test))]
mod login;
mod menu;
pub(crate) mod prompt;
mod question;
#[cfg(target_os = "macos")]
pub(crate) mod screen;
#[cfg(any(windows, test))]
mod tray_node;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use tauri::menu::{Menu, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::{AppHandle, Manager as _, RunEvent, State, Webview, WindowEvent, Wry};
use tokio::sync::Notify;

use crate::language::text;
use crate::managed::{Apply, Manager, Setup, Snapshot};
use crate::shell::{Session, Shell};
use crate::{EngineCaller, FORBIDDEN, INVALID, MAIN};
use confirm::Access;
use consent::Consent;
use menu::{Action, Item};
use question::Question;

/// The permissions of the engine page for the commands here.
pub(crate) const PERMISSIONS: [&str; 5] = [
    "allow-computer-info",
    "allow-computer-start",
    "allow-computer-apply",
    "allow-computer-stop",
    "allow-computer-cancel",
];

/// Marks the page as shown in an app that has the commands here and sends the
/// events `croffle-hide`, `croffle-show`, `croffle-node`,
/// `croffle-show-node`, and, while somebody uses this computer,
/// `croffle-input`; see [`report`], [`act`], and [`idle`].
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
    /// Only the current window can answer. A second question is never queued.
    prompt: Mutex<Option<prompt::Pending>>,
    /// Cancel a tray start even while it is still fetching the review.
    #[cfg(any(windows, test))]
    tray_start: tokio::sync::watch::Sender<()>,
    /// Don't query the registry on every transition between Ready and Busy.
    #[cfg(windows)]
    login: Mutex<Item>,
    /// Asks the engine about the node again.
    refresh: Notify,
    /// Redraws just the menu, without sending a node event to the page.
    menu_changed: Notify,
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
            prompt: Mutex::default(),
            #[cfg(any(windows, test))]
            tray_start: tokio::sync::watch::Sender::new(()),
            #[cfg(windows)]
            login: Mutex::new(login::item()),
            refresh: Notify::new(),
            menu_changed: Notify::new(),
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn session(app: &AppHandle) -> Option<Session> {
    app.state::<Arc<Shell>>().session()
}

/// Adds the icon. Without one the app is an ordinary window.
pub(crate) fn install(app: &AppHandle) {
    crate::desktop_update::configure(app);
    match tray(app) {
        Ok(tray) => {
            let _ = app.state::<Desktop>().tray.set(tray);
        }
        Err(error) => eprintln!("croffle-native: no icon: {error}"),
    }
    tauri::async_runtime::spawn(keep_state(app.clone()));
    tauri::async_runtime::spawn(keep_node(app.clone()));
    tauri::async_runtime::spawn(idle::watch(app.clone()));
}

fn tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let entered = Mutex::new(None::<Instant>);
    let state = app.state::<Desktop>().state();
    TrayIconBuilder::with_id("croffle")
        .icon(icon::image(menu::badge(state)))
        .tooltip("Croffle")
        .menu(&native_menu(app, state)?)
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
                #[cfg(windows)]
                login::refresh(tray.app_handle());
            }
        })
        .build(app)
}

fn native_menu(app: &AppHandle, state: &str) -> tauri::Result<Menu<Wry>> {
    let update = menu::update(crate::desktop_update::step(app));
    #[cfg(windows)]
    let shortcuts = menu::Shortcuts {
        node: Some(menu::control(
            state,
            app.state::<Desktop>().tray_start.receiver_count() != 0,
        )),
        login: Some(*lock(&app.state::<Desktop>().login)),
    };
    #[cfg(not(windows))]
    let shortcuts = menu::Shortcuts::default();
    let menu = Menu::new(app)?;
    for item in menu::items(state, update, shortcuts) {
        match item {
            Item::Text(text) => {
                menu.append(&MenuItemBuilder::new(text).enabled(false).build(app)?)?;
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
        loop {
            tokio::select! {
                changed = states.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                () = desktop.menu_changed.notified() => {
                    if let Some(tray) = desktop.tray.get() {
                        set_menu(&app, tray, desktop.state());
                    }
                }
            }
        }
        let state = *states.borrow_and_update();
        // The engine's side may be news as well, but not after a task.
        if before != "busy" && matches!(state, "ready" | "waiting" | "denied" | "removed") {
            desktop.refresh.notify_one();
        }
        before = state;
    }
}

pub(crate) fn refresh_menu(app: &AppHandle) {
    app.state::<Desktop>().menu_changed.notify_one();
}

fn set_menu(app: &AppHandle, tray: &TrayIcon, state: &str) {
    if let Ok(menu) = native_menu(app, state) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn draw(app: &AppHandle, desktop: &Desktop) {
    let Some(tray) = desktop.tray.get() else {
        return;
    };
    let state = desktop.state();
    set_menu(app, tray, state);
    let _ = tray.set_icon(Some(icon::image(menu::badge(state))));
    let _ = tray.set_tooltip(Some(format!("Croffle\n{}", menu::status(state))));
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
        Action::Node => show_node(app),
        #[cfg(any(windows, test))]
        Action::Start => tray_node::start(app),
        #[cfg(any(windows, test))]
        Action::Stop => tray_node::stop(app),
        #[cfg(windows)]
        Action::LoginOn => login::change(app, true),
        #[cfg(windows)]
        Action::LoginOff => login::change(app, false),
        Action::Update => crate::desktop_update::check(app),
        Action::Quit => quit(app),
    }
}

fn show_node(app: &AppHandle) {
    show(app);
    if let Some(main) = app.get_webview_window(MAIN) {
        tell(
            main.as_ref(),
            "window.dispatchEvent(new Event('croffle-show-node'));",
        );
    }
}

fn quit(app: &AppHandle) {
    if !crate::desktop_update::can_quit(app) {
        return;
    }
    shutdown(app);
    #[cfg(windows)]
    {
        // A quick Stop followed by Quit must not leave auto-resume enabled.
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            saved_stops(&app).await;
            app.exit(0);
        });
    }
    #[cfg(not(windows))]
    app.exit(0);
}

/// Wait for explicit stops to reach the credential store before exiting
/// via Quit or a Windows update. Quitting itself does not change the choice.
#[cfg(windows)]
pub(crate) async fn saved_stops(app: &AppHandle) {
    app.state::<Desktop>().manager.saved_stops().await;
}

pub(crate) fn shutdown(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    desktop.consent.revoke();
    lock(&desktop.prompt).take();
    desktop.manager.stop();
}

/// Stops the node and ends everything allowed so far, because the window
/// left the engine or the device key changes.
pub(crate) fn revoke(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    desktop.consent.revoke();
    desktop.cancel_question();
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
    let desktop = app.state::<Desktop>();
    let hidden = desktop.hidden.swap(false, Ordering::Relaxed);
    if hidden {
        desktop.dismiss_notice();
    }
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
    if page.event() == PageLoadEvent::Started {
        main.state::<Desktop>().cancel_question();
    }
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
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed,
            ..
        } => prompt::dismiss(app, label),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows,
            ..
        } => {
            if !has_visible_windows || app.state::<Desktop>().hidden.load(Ordering::Relaxed) {
                show(app);
            }
        }
        RunEvent::ExitRequested { api, code, .. }
            if *code != Some(tauri::RESTART_EXIT_CODE) && !crate::desktop_update::can_quit(app) =>
        {
            api.prevent_exit();
        }
        // Also for Command-Q and the end of the login session. The node ends
        // with the pipe to it at the latest.
        RunEvent::Exit => shutdown(app),
        _ => {}
    }
}

fn hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let desktop = app.state::<Desktop>();
    desktop.hidden.store(true, Ordering::Relaxed);
    desktop.cancel_question();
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
    static EXPLAINED: AtomicBool = AtomicBool::new(false);
    if EXPLAINED.swap(true, Ordering::Relaxed)
        || app
            .path()
            .app_config_dir()
            .is_ok_and(|dir| already_noted(&dir))
    {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let place = if cfg!(target_os = "macos") {
            text(
                "You find it in the menu bar at the top of the screen.",
                "화면 맨 위의 메뉴 막대에 있어요.",
            )
        } else {
            text(
                "You find it in the notification area of the taskbar, perhaps under the arrow.",
                "작업 표시줄의 알림 영역에 있어요. 화살표를 눌러야 보일 수도 있어요.",
            )
        };
        let notice = Question {
            title: text("Croffle is still open", "Croffle이 아직 열려 있어요"),
            accept: None,
            details: Vec::new(),
            paragraphs: vec![
                place.into(),
                text(
                    "To end it, choose “Quit Croffle” there.",
                    "끝내려면 거기서 “Croffle 종료”를 선택해 주세요.",
                )
                .into(),
            ],
        };
        app.state::<Desktop>().notice(&app, notice).await;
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

/// Take the server and bot names from the app's own snapshot.
fn access<'a>(shown: &'a Snapshot, scopes: u32, bot_ids: Option<&'a [i64]>) -> Access<'a> {
    Access {
        origin: &shown.origin,
        scopes,
        bot_ids,
        bots: &shown.bots,
    }
}

fn start_question(shown: &Snapshot) -> Question {
    confirm::start(&access(shown, shown.scopes, shown.bot_ids.as_deref()))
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
    let question = match &setup {
        Some(setup) => {
            if setup
                .bot_ids
                .iter()
                .flatten()
                .any(|id| !shown.bots.iter().any(|bot| bot.id == *id))
            {
                return Err(INVALID);
            }
            let access = access(&shown, setup.scopes, setup.bot_ids.as_deref());
            confirm::allow(&access, menu::running(desktop.state()))
        }
        None => start_question(&shown),
    };
    desktop.ask(&app, &caller, epoch, question).await?;
    let start = desktop.manager.start(&caller.0, &shown, setup);
    desktop.run(epoch, start).await
}

/// Changes an existing node's access without turning it on or off.
#[tauri::command]
pub(crate) async fn computer_apply(
    caller: EngineCaller,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    setup: serde_json::Value,
) -> Result<(), &'static str> {
    let setup: Setup = serde_json::from_value(setup).map_err(|_| INVALID)?;
    let setup = setup.checked()?;
    let (epoch, shown) = desktop.proposed(&caller)?;
    let action = shown.application(&setup)?;
    // A bot-only edit leaves both limits intact, not just their intersection.
    let (local, granted) = match action {
        Apply::Bots => (shown.scopes, shown.granted_scopes),
        _ => (setup.scopes, setup.scopes),
    };
    let access = access(&shown, local, setup.bot_ids.as_deref());
    let question = confirm::apply(&access, granted, action, menu::running(&shown.state));
    desktop.ask(&app, &caller, epoch, question).await?;
    let apply = desktop.manager.apply(&caller.0, &shown, setup);
    desktop.run(epoch, apply).await
}

/// Works in every state, also without the engine, and asks nothing. The node
/// then no longer starts with the app. An error means that this could not be
/// saved; the node is stopped all the same.
#[tauri::command]
pub(crate) async fn computer_stop(
    caller: EngineCaller,
    desktop: State<'_, Desktop>,
) -> Result<(), &'static str> {
    desktop.cancel_question();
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
    desktop
        .ask(&app, &caller, epoch, confirm::remove(&shown.origin))
        .await?;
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
