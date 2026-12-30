//! A private, session-bound quick-chat window. It can read its own engine's
//! device key and preferences, but cannot pair, switch engines, or change any
//! native setting. Its only write command controls this window or opens a chat
//! in the main window; no message text crosses that handoff.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::ipc::{CapabilityBuilder, CommandArg, CommandItem, InvokeError};
use tauri::utils::acl::ExecutionContext;
use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::{Notify, oneshot};
use url::Url;

#[cfg(not(windows))]
use crate::surroundings;
use crate::{FORBIDDEN, INVALID, MAIN, Session, Shell, UNAVAILABLE, granted_through};
use crate::{desktop, links, origin::EngineOrigin, preferences};

pub(crate) const LABEL: &str = "quick-chat";

#[cfg(target_os = "macos")]
pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleQuickChat = 'macos';";
#[cfg(windows)]
pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleQuickChat = 'windows';";
#[cfg(all(test, not(any(target_os = "macos", windows))))]
pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleQuickChat = 'windows';";

const WINDOW_MARKER: &str = "document.documentElement.dataset.croffleQuickWindow = 'true';";
const FOCUS: &str = "document.querySelector('textarea:not(:disabled)')?.focus();";
const WIDTH: f64 = 760.0;
const MAX_ID: u64 = 9_007_199_254_740_991;

/// Also guards replies that finish after this window was destroyed or the
/// pairing changed, even when the main window is still in the same session.
struct Lifetime {
    open: AtomicBool,
    closed: Notify,
}

#[derive(Clone)]
pub(crate) struct Lease(Arc<Lifetime>);

impl Lease {
    fn new() -> Self {
        Self(Arc::new(Lifetime {
            open: AtomicBool::new(true),
            closed: Notify::new(),
        }))
    }

    pub(crate) fn is_open(&self) -> bool {
        self.0.open.load(Ordering::Acquire)
    }

    fn close(&self) {
        if self.0.open.swap(false, Ordering::AcqRel) {
            self.0.closed.notify_one();
        }
    }

    async fn closed(&self) {
        self.0.closed.notified().await;
    }

    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct Active {
    session: Session,
    lease: Lease,
}

#[derive(Default)]
struct Registry {
    active: Option<Active>,
    // Window construction must be off the UI thread on WebView2. Clearing a
    // reservation cannot allow another builder to race it for the same label.
    building: bool,
}

#[derive(Default)]
pub(crate) struct QuickChat(Mutex<Registry>);

impl QuickChat {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn current(&self, lease: &Lease) -> bool {
        self.lock().active.as_ref().is_some_and(|active| {
            active.lease.same(lease) && active.lease.is_open() && active.session.is_open()
        })
    }

    fn release(&self, lease: &Lease) {
        let mut registry = self.lock();
        if registry
            .active
            .as_ref()
            .is_some_and(|active| active.lease.same(lease))
        {
            registry.active.take();
        }
        lease.close();
    }
}

pub(crate) fn capability(origin: &EngineOrigin) -> CapabilityBuilder {
    CapabilityBuilder::new("quick-chat")
        .remote(origin.ipc_pattern().to_owned())
        .local(false)
        .webview(LABEL)
        .permission("allow-load-key")
        .permission("allow-load-preferences")
        .permission("allow-quick-chat-window")
        .permission("core:window:allow-start-dragging")
        .permission("core:window:allow-internal-toggle-maximize")
}

fn root(origin: &EngineOrigin, page: &Url) -> bool {
    origin.allows(page) && page.path() == "/" && page.query().is_none() && page.fragment().is_none()
}

fn allowed<'a>(
    session: &Session,
    lease: &Lease,
    caller: crate::Caller<'_>,
    granted: impl IntoIterator<Item = &'a ExecutionContext>,
) -> bool {
    session.is_open()
        && lease.is_open()
        && caller.webview == LABEL
        && caller.window == LABEL
        && caller
            .page
            .is_some_and(|page| root(&session.engine().origin, page))
        && granted_through(&session.engine().context, granted)
}

/// Deliberately separate from EngineCaller: no existing mutating command is
/// made available to this window, even if an ACL were accidentally enlarged.
pub(crate) struct Caller {
    pub(crate) session: Session,
    pub(crate) lease: Lease,
}

impl<'de, R: Runtime> CommandArg<'de, R> for Caller {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = item.message.webview_ref();
        let state = webview.try_state::<QuickChat>().ok_or(FORBIDDEN)?;
        let (session, lease) = {
            let registry = state.lock();
            let active = registry.active.as_ref().ok_or(FORBIDDEN)?;
            (active.session.clone(), active.lease.clone())
        };
        let window = webview.window();
        let page = webview.url().ok();
        let granted = item.acl.as_deref().unwrap_or_default();
        if !allowed(
            &session,
            &lease,
            crate::Caller {
                webview: webview.label(),
                window: window.label(),
                page: page.as_ref(),
            },
            granted.iter().map(|command| &command.context),
        ) {
            return Err(InvokeError::from(FORBIDDEN));
        }
        Ok(Self { session, lease })
    }
}

fn main_at_engine(app: &AppHandle, session: &Session) -> bool {
    session.is_open()
        && app.get_webview_window(MAIN).is_some_and(|main| {
            main.url()
                .is_ok_and(|page| session.engine().origin.allows(&page))
        })
}

/// Called on the main thread by the registered global shortcut. Repeated
/// presses reuse the same document, including a draft kept by Open in app.
pub(crate) fn show(app: &AppHandle) {
    let Some(session) = app.state::<Arc<Shell>>().session() else {
        clear(app);
        return;
    };
    if !main_at_engine(app, &session) {
        clear(app);
        return;
    }
    let state = app.state::<QuickChat>();
    let existing = {
        let registry = state.lock();
        registry.active.as_ref().and_then(|active| {
            (active.session.is_open() && active.lease.is_open()).then(|| active.lease.clone())
        })
    };
    if let Some(lease) = existing {
        if let Some(window) = app.get_webview_window(LABEL)
            && state.current(&lease)
        {
            focus(&window);
        }
        return;
    }
    clear(app);
    let lease = {
        let mut registry = state.lock();
        if registry.building {
            return;
        }
        let lease = Lease::new();
        registry.active = Some(Active {
            session: session.clone(),
            lease: lease.clone(),
        });
        registry.building = true;
        lease
    };
    let (app, watching, watched) = (app.clone(), app.clone(), lease.clone());
    let closed = session.clone();
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            () = closed.closed() => {}
            () = watched.closed() => return,
        }
        // A previous session's watcher must not clear a later quick window.
        if !watched.is_open() {
            return;
        }
        let handle = watching.clone();
        let _ = watching.run_on_main_thread(move || {
            let state = handle.state::<QuickChat>();
            let same = state
                .lock()
                .active
                .as_ref()
                .is_some_and(|active| active.lease.same(&watched));
            if same {
                clear(&handle);
            }
        });
    });
    tauri::async_runtime::spawn_blocking(move || {
        let built = build(&app, &session, &lease);
        match built {
            Ok(window) => {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if handle.state::<QuickChat>().current(&lease)
                        && main_at_engine(&handle, &session)
                    {
                        focus(&window);
                    } else {
                        handle.state::<QuickChat>().release(&lease);
                        let _ = window.destroy();
                    }
                    handle.state::<QuickChat>().lock().building = false;
                });
            }
            Err(_) => {
                let state = app.state::<QuickChat>();
                state.release(&lease);
                state.lock().building = false;
            }
        }
    });
}

fn focus(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.eval(FOCUS);
}

fn build(app: &AppHandle, session: &Session, lease: &Lease) -> tauri::Result<WebviewWindow> {
    let (navigation, valid) = (session.clone(), lease.clone());
    let (navigating, opening) = (app.clone(), app.clone());
    let (new_window_session, new_window_lease) = (session.clone(), lease.clone());
    let loaded = lease.clone();
    let theme = preferences::pinned(app, session.engine().origin.as_str());
    let window = WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::External(session.engine().origin.url().clone()),
    )
    .title("Croffle")
    .incognito(true)
    .devtools(false)
    .disable_drag_drop_handler()
    .inner_size(WIDTH, 122.0)
    .min_inner_size(360.0, 122.0)
    .resizable(true)
    .center()
    .visible(false)
    .focused(false)
    .skip_taskbar(true)
    .theme(theme)
    .on_navigation(move |url| {
        let stays =
            navigation.is_open() && valid.is_open() && root(&navigation.engine().origin, url);
        if !stays && navigation.is_open() && valid.is_open() && links::ASKED_AS_NAVIGATION {
            links::follow(&navigating, url);
        }
        stays
    })
    .on_new_window(move |url, _| {
        if new_window_session.is_open() && new_window_lease.is_open() {
            links::follow(&opening, &url);
        }
        NewWindowResponse::Deny
    })
    .on_download(|_, _| false)
    .on_permission_request(|_, _| PermissionResponse::Deny)
    .on_page_load(move |window, page| {
        if page.event() == tauri::webview::PageLoadEvent::Finished
            && loaded.is_open()
            && window.is_visible().unwrap_or(false)
        {
            let _ = window.eval(FOCUS);
        }
    });
    #[cfg(windows)]
    let window = window
        .decorations(false)
        .background_color(crate::windows_window::background(theme))
        .initialization_script(crate::at_root(&[
            MARKER,
            WINDOW_MARKER,
            preferences::MARKER,
        ]));
    #[cfg(not(windows))]
    let window = window
        .initialization_script(MARKER)
        .initialization_script(WINDOW_MARKER)
        .initialization_script(preferences::MARKER);
    #[cfg(target_os = "macos")]
    let window = window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .initialization_script(crate::MACOS_MARKER);
    #[cfg(all(test, not(any(target_os = "macos", windows))))]
    let window = window.decorations(false);
    #[cfg(not(windows))]
    let window = match theme {
        Some(theme) => window.background_color(surroundings::background(theme)),
        None => window,
    };
    let window = window.build()?;
    #[cfg(not(windows))]
    surroundings::fill(&window);
    let (handle, closed) = (app.clone(), lease.clone());
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            handle.state::<QuickChat>().release(&closed);
        }
    });
    Ok(window)
}

/// Invalidates in-flight read replies before closing the document. Safe from
/// an async key operation as well as from the main thread.
pub(crate) fn clear(app: &AppHandle) {
    let Some(state) = app.try_state::<QuickChat>() else {
        return;
    };
    if let Some(active) = state.lock().active.take() {
        active.lease.close();
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Input,
    Picker,
    Chat,
    Open,
    Minimize,
    Maximize,
    Close,
}

impl Action {
    fn height(self) -> Option<f64> {
        match self {
            Self::Input => Some(122.0),
            Self::Picker => Some(416.0),
            Self::Chat => Some(568.0),
            _ => None,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Open {
    chat_id: Option<u64>,
    bot_ids: Vec<u64>,
}

impl Open {
    fn new(chat_id: Option<u64>, bot_ids: Vec<u64>) -> Result<Self, &'static str> {
        if chat_id.is_some_and(|id| id == 0 || id > MAX_ID)
            || bot_ids.iter().any(|id| *id == 0 || *id > MAX_ID)
        {
            return Err(INVALID);
        }
        Ok(Self { chat_id, bot_ids })
    }

    fn script(&self, origin: &EngineOrigin) -> Result<String, &'static str> {
        let origin = serde_json::to_string(origin.as_str()).map_err(|_| INVALID)?;
        let detail = serde_json::to_string(self).map_err(|_| INVALID)?;
        Ok(format!(
            "if (location.origin === {origin}) window.dispatchEvent(new CustomEvent('croffle-open-quick-chat', {{ detail: {detail} }}));"
        ))
    }
}

#[tauri::command]
pub(crate) async fn quick_chat_window(
    caller: Caller,
    app: AppHandle,
    action: Action,
    chat_id: Option<u64>,
    bot_ids: Option<Vec<u64>>,
    keep_draft: Option<bool>,
) -> Result<(), &'static str> {
    if !matches!(action, Action::Open)
        && (chat_id.is_some() || bot_ids.is_some() || keep_draft.is_some())
    {
        return Err(INVALID);
    }
    let open = if matches!(action, Action::Open) {
        Some(Open::new(chat_id, bot_ids.unwrap_or_default())?)
    } else {
        None
    };
    let (send, receive) = oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = control(&handle, &caller, action, open, keep_draft.unwrap_or(false));
        let _ = send.send(result);
    })
    .map_err(|_| UNAVAILABLE)?;
    receive.await.map_err(|_| UNAVAILABLE)?
}

fn control(
    app: &AppHandle,
    caller: &Caller,
    action: Action,
    open: Option<Open>,
    keep_draft: bool,
) -> Result<(), &'static str> {
    if !app.state::<QuickChat>().current(&caller.lease) || !main_at_engine(app, &caller.session) {
        return Err(FORBIDDEN);
    }
    let window = app.get_webview_window(LABEL).ok_or(FORBIDDEN)?;
    if !window
        .url()
        .is_ok_and(|page| root(&caller.session.engine().origin, &page))
    {
        return Err(FORBIDDEN);
    }
    if let Some(height) = action.height() {
        if window.is_maximized().map_err(|_| UNAVAILABLE)? {
            window.unmaximize().map_err(|_| UNAVAILABLE)?;
        }
        window
            .set_size(tauri::LogicalSize::new(WIDTH, height))
            .map_err(|_| UNAVAILABLE)?;
        return window.center().map_err(|_| UNAVAILABLE);
    }
    match action {
        Action::Open => {
            let main = app.get_webview_window(MAIN).ok_or(FORBIDDEN)?;
            let script = open
                .ok_or(INVALID)?
                .script(&caller.session.engine().origin)?;
            desktop::show(app);
            main.eval(script).map_err(|_| UNAVAILABLE)?;
            if keep_draft {
                window.hide().map_err(|_| UNAVAILABLE)
            } else {
                clear(app);
                Ok(())
            }
        }
        Action::Minimize => window.minimize().map_err(|_| UNAVAILABLE),
        Action::Maximize => {
            if window.is_maximized().map_err(|_| UNAVAILABLE)? {
                window.unmaximize().map_err(|_| UNAVAILABLE)
            } else {
                window.maximize().map_err(|_| UNAVAILABLE)
            }
        }
        Action::Close => {
            clear(app);
            Ok(())
        }
        Action::Input | Action::Picker | Action::Chat => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> (Shell, Session) {
        let shell =
            Shell::fixed(EngineOrigin::parse("https://engine.example.com").expect("origin"))
                .expect("shell");
        let session = shell.session().expect("session");
        (shell, session)
    }

    fn caller<'a>(webview: &'a str, window: &'a str, page: &'a Url) -> crate::Caller<'a> {
        crate::Caller {
            webview,
            window,
            page: Some(page),
        }
    }

    #[test]
    fn secondary_reads_require_its_window_remote_context_and_bare_root() {
        let (_shell, session) = session();
        let lease = Lease::new();
        let context = &session.engine().context;
        let home = session.engine().origin.url();
        assert!(allowed(
            &session,
            &lease,
            caller(LABEL, LABEL, home),
            [context]
        ));
        assert!(!allowed(
            &session,
            &lease,
            caller(MAIN, LABEL, home),
            [context]
        ));
        assert!(!allowed(
            &session,
            &lease,
            caller(LABEL, MAIN, home),
            [context]
        ));
        assert!(!crate::caller_allowed(
            &session.engine().origin,
            context,
            caller(LABEL, LABEL, home),
            [context],
        ));
        assert!(!allowed(
            &session,
            &lease,
            caller(LABEL, LABEL, home),
            [&ExecutionContext::Local]
        ));
        assert!(!allowed(
            &session,
            &lease,
            caller(LABEL, LABEL, home),
            [context, &ExecutionContext::Local]
        ));
        for text in [
            "https://engine.example.com/#pair=example",
            "https://engine.example.com/?bots=1",
            "https://engine.example.com/chats/1",
            "https://other.example.com/",
            "http://engine.example.com/",
            "https://engine.example.com:8443/",
        ] {
            let page = Url::parse(text).expect("page");
            assert!(
                !allowed(&session, &lease, caller(LABEL, LABEL, &page), [context]),
                "{text}"
            );
        }
    }

    #[test]
    fn cleared_window_cannot_receive_a_pending_key_or_preferences_reply() {
        let (_shell, session) = session();
        let lease = Lease::new();
        let pending = lease.clone();
        let reply = crate::ReadCaller {
            session: session.clone(),
            quick: Some(pending.clone()),
        };
        lease.close();
        assert_eq!(reply.answer::<_, &str>(Ok("stored-key")), Err(FORBIDDEN));
        assert!(!pending.is_open());
        assert!(!allowed(
            &session,
            &pending,
            crate::Caller {
                webview: LABEL,
                window: LABEL,
                page: Some(session.engine().origin.url())
            },
            [&session.engine().context],
        ));
    }

    #[test]
    fn leaving_engine_invalidates_secondary_even_before_window_cleanup() {
        let (shell, session) = session();
        let lease = Lease::new();
        assert!(shell.leave(&session, None));
        assert!(!allowed(
            &session,
            &lease,
            crate::Caller {
                webview: LABEL,
                window: LABEL,
                page: Some(session.engine().origin.url())
            },
            [&session.engine().context],
        ));
    }

    #[test]
    fn late_destruction_of_old_window_does_not_invalidate_reopened_draft() {
        let (_shell, session) = session();
        let state = QuickChat::default();
        let old = Lease::new();
        let reopened = Lease::new();
        state.lock().active = Some(Active {
            session,
            lease: reopened.clone(),
        });
        state.release(&old);
        assert!(!old.is_open());
        assert!(state.current(&reopened));
    }

    #[test]
    fn open_handoff_uses_only_exact_safe_integer_identifiers() {
        for id in [0, MAX_ID + 1, u64::MAX] {
            assert!(Open::new(Some(id), vec![]).is_err());
            assert!(Open::new(None, vec![id]).is_err());
        }
        let open = Open::new(Some(17), vec![2, 4]).expect("handoff");
        assert_eq!(
            serde_json::to_value(open).expect("JSON"),
            serde_json::json!({"chatId":17,"botIds":[2,4]})
        );
        assert!(Open::new(None, vec![]).is_ok());
        assert!(Open::new(Some(MAX_ID), vec![MAX_ID]).is_ok());
    }
}
