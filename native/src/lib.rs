//! croffle app shell: a main Tauri window showing the engine-served web UI of
//! a single trusted engine origin.
//!
//! The page never leads the window away from that origin: other navigations,
//! new windows, and downloads are refused, though a link out of the app opens
//! in the system's browser or app; see `links`. So are web permission requests
//! except notifications (not on Windows) and the camera for pairing on
//! Android. On Apple and Windows only the bundled launcher may request
//! camera access. The page gets no
//! Tauri API except three commands
//! that keep the device key in the credential store of [`keystore`], two
//! that keep how the page looks, two
//! that open Composio and AI sign-in pages in the system browser, two that start and
//! cancel signing in to an MCP server there, on macOS, iOS and Windows two
//! that ask for the launcher and report that the page has started, on macOS
//! two that drag and zoom the window, one that presents a local alert, and
//! one that shows and helps to allow what the screen needs,
//! on iOS one that plays a haptic and one that matches the window to the
//! theme of a page from before the shell kept it,
//! on Windows commands for live alerts, taps, and the taskbar badge,
//! and on Apple platforms and Android commands for registration, sharing a
//! preview key with the engine, setting the app icon's unread count, and
//! taking a notification tap or, on Mac, a response typed in a notification.
//! All require the main window showing the engine origin, except read-only
//! key and preference loads in the session-bound desktop quick-chat window.
//!
//! On macOS and Windows the app stays in the menu bar or tray, and the page
//! shows, stops, and proposes to start or change the node on this computer,
//! which the user confirms in a separate, local-only window. Everywhere the
//! shell keeps how the page looks and its changed keyboard shortcuts, and
//! shows what is around it in the same theme; see `preferences` and
//! `surroundings`. On a computer the page can ask for one step of zoom; see
//! `zoom`. On both platforms and Linux, the page can discover standard
//! bot installations and request their files with a separate confirmation for
//! each load; see `desktop`.
//!
//! On macOS, iOS and Windows the user chooses the engine on the launcher,
//! a page inside the app, by its address or a pairing link. Only that page
//! can name an engine, or on Windows paste a pairing link; see [`shell`].

mod ai_sign_in;
#[cfg(target_os = "android")]
mod android;
pub mod composio;
#[cfg(any(target_os = "macos", windows, test))]
mod desktop;
#[cfg(all(target_os = "linux", not(test)))]
#[path = "desktop/linux.rs"]
mod desktop;
#[cfg(any(target_os = "macos", windows, test))]
mod desktop_update;
mod file;
#[cfg(target_os = "ios")]
pub mod ios;
pub mod keystore;
#[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
mod language;
mod links;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", windows, test))]
mod managed;
pub mod mcp;
#[cfg(any(mobile, test))]
mod mobile_update;
pub mod notifications;
pub mod origin;
mod preferences;
#[cfg(any(target_os = "macos", windows, test))]
mod quick_chat;
#[cfg(any(target_os = "macos", windows, test))]
mod quick_shortcut;
mod rpc;
#[cfg(any(target_vendor = "apple", windows, test))]
mod server;
pub mod shell;
mod surroundings;
#[cfg(any(windows, test))]
mod windows_alerts;
#[cfg(windows)]
mod windows_window;
#[cfg(desktop)]
mod zoom;

use std::sync::Arc;

#[cfg(target_vendor = "apple")]
use tauri::Webview;
use tauri::ipc::{CapabilityBuilder, CommandArg, CommandItem, InvokeError};
use tauri::utils::acl::ExecutionContext;
use tauri::webview::{NewWindowResponse, PermissionKind, PermissionResponse};
use tauri::{AppHandle, Manager, Runtime, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;
use url::Url;
use zeroize::Zeroizing;

use keystore::KeyError;
use origin::{DEFAULT_ORIGIN, EngineOrigin, OriginError};
use shell::{Session, Shell};

#[cfg(target_os = "android")]
type NativeNotifications = notifications::Notifications<android::AndroidPlugin>;
#[cfg(target_os = "ios")]
type NativeNotifications = notifications::Notifications<ios::IosPlugin>;
#[cfg(target_os = "macos")]
type NativeNotifications = notifications::Notifications<macos::MacPlugin>;

/// Label of the main window and its webview that shows the engine.
pub const MAIN: &str = "main";

/// The variable that names the engine origin. Read at build time for the
/// default on every platform, which the launcher only suggests, and, on
/// desktop, at run time as an override.
pub const ORIGIN_VAR: &str = "CROFFLE_ENGINE_ORIGIN";

/// The build-time value of [`ORIGIN_VAR`].
const BUILT_ORIGIN: Option<&str> = option_env!("CROFFLE_ENGINE_ORIGIN");

/// Commands granted to the engine page on every platform. See
/// [`engine_capability`] for platform-specific permissions.
const COMMANDS: [&str; 7] = [
    "load_key",
    "save_key",
    "clear_key",
    "open_composio",
    "open_ai_sign_in",
    "mcp_sign_in",
    "cancel_mcp_sign_in",
];

/// The engine can ask for the launcher but cannot name a server.
#[cfg(any(target_vendor = "apple", windows))]
const SERVER_PERMISSIONS: [&str; 2] = ["allow-show-server-setup", "allow-server-ready"];

#[cfg(any(target_vendor = "apple", target_os = "android"))]
const NOTIFICATION_PERMISSIONS: [&str; 3] = [
    "allow-notification-key",
    "allow-notification-open",
    "allow-set-unread-count",
];

/// Windows has local live alerts, not registration or preview keys.
#[cfg(windows)]
const WINDOWS_PERMISSIONS: [&str; 4] = [
    "allow-windows-notifications",
    "allow-windows-notify",
    "allow-set-unread-count",
    "allow-notification-open",
];

/// The permissions of the launcher.
#[cfg(any(target_vendor = "apple", windows))]
const LAUNCHER_PERMISSIONS: [&str; 2] = ["allow-server-info", "allow-connect-server"];

/// The Tauri window permissions of every page: dragging the window by the
/// page's `data-tauri-drag-region` elements and zooming it by a double click
/// there. The page covers the title bar, which would do both.
#[cfg(target_os = "macos")]
const WINDOW_PERMISSIONS: [&str; 2] = [
    "core:window:allow-start-dragging",
    "core:window:allow-internal-toggle-maximize",
];

/// Unlike the window commands, never granted to the launcher.
#[cfg(target_os = "macos")]
const MACOS_PERMISSIONS: [&str; 3] = [
    "allow-macos-notifications",
    "allow-macos-notify",
    "allow-computer-screen-setup",
];

/// The permissions of the shell's commands that exist on iOS only.
#[cfg(target_os = "ios")]
const IOS_PERMISSIONS: [&str; 3] = [
    "allow-ios-theme",
    "allow-ios-haptic",
    "allow-ios-notifications",
];

/// Marks the page as shown in an app that has `mcp_sign_in`. Runs like the
/// macOS marker. Android sets it together with its platform marker.
#[cfg(not(target_os = "android"))]
const MCP_MARKER: &str = "document.documentElement.dataset.croffleMcp = 'true';";

/// How the sign-in page of an MCP server opens. iOS suspends an app soon
/// after another one comes to the front, and the browser could not come back
/// to it. The system's Safari view keeps this app in front.
const SIGN_IN_BROWSER: Option<&str> = if cfg!(target_os = "ios") {
    Some("inAppBrowser")
} else {
    None
};

/// Marks the page as shown in the macOS app, whose window buttons float
/// over the page's top left corner. Runs before the page's own scripts, in
/// the main frame only.
#[cfg(target_os = "macos")]
const MACOS_MARKER: &str = "document.documentElement.dataset.croffleMac = 'true';";

/// Marks the page as shown in the iOS app, which has the commands
/// `ios_theme`, `ios_haptic`, and `ios_notifications`. Runs like the macOS
/// marker.
#[cfg(target_os = "ios")]
const IOS_MARKER: &str = "document.documentElement.dataset.croffleIos = 'true';";

/// Marks the page as shown in an app that lets the user change the engine
/// with `show_server_setup` and expects `server_ready`. Runs like the macOS
/// marker.
#[cfg(any(target_vendor = "apple", windows))]
const SERVER_MARKER: &str = "document.documentElement.dataset.croffleServer = 'true';";

/// Marks the page as shown in an app whose launcher takes pairing links, so
/// that a page without a device key asks for the launcher instead of a token.
/// Runs like the macOS marker.
#[cfg(any(target_vendor = "apple", windows))]
const PAIRING_MARKER: &str = "document.documentElement.dataset.crofflePairingAddress = 'true';";

/// Runs `script` in the main frame as soon as there is a root element, before
/// the page's own scripts. WebView2 and Android's Chromium can run an
/// initialization script before that.
#[cfg(any(windows, target_os = "android"))]
fn at_root(script: &[&str]) -> String {
    [
        r"(() => {
  if (window !== window.top) return;
  const mark = () => {
",
        &script.concat(),
        r"
  };
  if (document.documentElement) return mark();
  const observer = new MutationObserver(() => {
    if (!document.documentElement) return;
    observer.disconnect();
    mark();
  });
  observer.observe(document, {childList: true});
})();",
    ]
    .concat()
}

/// Everything that marks the page as shown in the Windows app.
#[cfg(windows)]
fn windows_markers(origin: Option<&str>, theme: Option<tauri::Theme>) -> String {
    // WebView2 follows the native window's resolved theme, also on later
    // navigations. Only hint at a saved override on its own origin.
    let seed = match (origin, theme) {
        (Some(origin), Some(theme)) => {
            let name = if theme == tauri::Theme::Dark {
                "dark"
            } else {
                "light"
            };
            format!(
                "if (location.origin === '{origin}' && dark === {}) \
                 document.documentElement.dataset.croffleTheme = '{name}';",
                theme == tauri::Theme::Dark
            )
        }
        _ => String::new(),
    };
    at_root(&[
        r"document.documentElement.dataset.croffleWindows = 'true';
const dark = matchMedia('(prefers-color-scheme: dark)').matches;",
        &seed,
        MCP_MARKER,
        SERVER_MARKER,
        PAIRING_MARKER,
        desktop::MARKER,
        desktop::import::MARKER,
        preferences::MARKER,
        quick_chat::MARKER,
        zoom::MARKER,
    ])
}

/// How long an engine's page may take from its address to `server_ready`
/// before the launcher comes back.
#[cfg(any(target_vendor = "apple", windows))]
const START_SECONDS: u32 = 12;

/// Rejection of a command call from anything but the page it is meant for,
/// in the main window, or of one whose page is gone.
const FORBIDDEN: &str = "forbidden";

/// Rejection of an argument that the command does not take.
const INVALID: &str = "invalid";

/// Rejection when the system did not do what was asked.
const UNAVAILABLE: &str = "unavailable";

/// The engine origin: the run-time value of [`ORIGIN_VAR`] when given
/// (desktop only), else its build-time value, else [`DEFAULT_ORIGIN`].
pub fn configured_origin(runtime: Option<&str>) -> Result<EngineOrigin, OriginError> {
    EngineOrigin::parse(runtime.or(BUILT_ORIGIN).unwrap_or(DEFAULT_ORIGIN))
}

/// Proof that a command was invoked by the engine page in the main window,
/// with the session it was invoked in. Commands use that session's engine
/// only, never the one open later. Extracted before the command body runs; a
/// refusal rejects the call with `forbidden`.
struct EngineCaller(Session);

impl EngineCaller {
    /// Hands out `result` only while the window is still at the engine. An
    /// answer may reach the page that the window shows by then.
    fn answer<T, E: From<&'static str>>(&self, result: Result<T, E>) -> Result<T, E> {
        if self.0.is_open() {
            result
        } else {
            Err(E::from(FORBIDDEN))
        }
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for EngineCaller {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = item.message.webview_ref();
        let session = webview
            .try_state::<Arc<Shell>>()
            .and_then(|shell| shell.session())
            .ok_or_else(|| InvokeError::from(FORBIDDEN))?;
        let engine = session.engine();
        let window = webview.window();
        let page = webview.url().ok();
        let granted = item.acl.as_deref().unwrap_or_default();
        let allowed = caller_allowed(
            &engine.origin,
            &engine.context,
            Caller {
                webview: webview.label(),
                window: window.label(),
                page: page.as_ref(),
            },
            granted.iter().map(|command| &command.context),
        );
        if allowed {
            Ok(Self(session))
        } else {
            Err(InvokeError::from(FORBIDDEN))
        }
    }
}

/// Read-only key and preference access. Only these two commands accept the
/// secondary window; EngineCaller remains main-only for every other command.
struct ReadCaller {
    session: Session,
    #[cfg(any(target_os = "macos", windows, test))]
    quick: Option<quick_chat::Lease>,
}

impl ReadCaller {
    fn answer<T, E: From<&'static str>>(&self, result: Result<T, E>) -> Result<T, E> {
        #[cfg(any(target_os = "macos", windows, test))]
        if self.quick.as_ref().is_some_and(|lease| !lease.is_open()) {
            return Err(E::from(FORBIDDEN));
        }
        if self.session.is_open() {
            result
        } else {
            Err(E::from(FORBIDDEN))
        }
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for ReadCaller {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        #[cfg(any(target_os = "macos", windows, test))]
        if item.message.webview_ref().label() == quick_chat::LABEL {
            let caller = quick_chat::Caller::from_command(item)?;
            return Ok(Self {
                session: caller.session,
                quick: Some(caller.lease),
            });
        }
        let caller = EngineCaller::from_command(item)?;
        Ok(Self {
            session: caller.0,
            #[cfg(any(target_os = "macos", windows, test))]
            quick: None,
        })
    }
}

/// Proof that a command was invoked by the launcher in the main window. The
/// commands themselves also check that no engine is open.
#[cfg(any(target_vendor = "apple", windows))]
struct LauncherCaller;

#[cfg(any(target_vendor = "apple", windows))]
impl<'de, R: Runtime> CommandArg<'de, R> for LauncherCaller {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = item.message.webview_ref();
        let window = webview.window();
        let page = webview.url().ok();
        let granted = item.acl.as_deref().unwrap_or_default();
        let allowed = launcher_allowed(
            Caller {
                webview: webview.label(),
                window: window.label(),
                page: page.as_ref(),
            },
            granted.iter().map(|command| &command.context),
        );
        if allowed {
            Ok(Self)
        } else {
            Err(InvokeError::from(FORBIDDEN))
        }
    }
}

/// Where a command call came from.
struct Caller<'a> {
    webview: &'a str,
    window: &'a str,
    /// The page the webview shows now.
    page: Option<&'a Url>,
}

/// Whether a command call is allowed: the main webview in the main window,
/// currently showing a page of the engine origin, and authorized by Tauri
/// through the engine capability alone. Tauri grants that capability only
/// after matching the IPC request's own origin against the engine origin,
/// so both the requesting frame and the top-level page are checked.
fn caller_allowed<'a>(
    origin: &EngineOrigin,
    context: &ExecutionContext,
    caller: Caller<'_>,
    granted: impl IntoIterator<Item = &'a ExecutionContext>,
) -> bool {
    caller.webview == MAIN
        && caller.window == MAIN
        && caller.page.is_some_and(|page| origin.allows(page))
        && granted_through(context, granted)
}

/// Whether a command call comes from the launcher: like [`caller_allowed`],
/// but for the page inside the app, whose calls Tauri authorizes as local.
#[cfg(any(target_vendor = "apple", windows, test))]
fn launcher_allowed<'a>(
    caller: Caller<'_>,
    granted: impl IntoIterator<Item = &'a ExecutionContext>,
) -> bool {
    caller.webview == MAIN
        && caller.window == MAIN
        && caller.page.is_some_and(shell::is_launcher)
        && granted_through(&ExecutionContext::Local, granted)
}

/// Whether Tauri authorized a call through `context` and nothing else.
fn granted_through<'a>(
    context: &ExecutionContext,
    granted: impl IntoIterator<Item = &'a ExecutionContext>,
) -> bool {
    let mut granted = granted.into_iter().peekable();
    granted.peek().is_some() && granted.all(|granted| granted == context)
}

/// Runs a credential store operation off the async workers; stores may
/// block on a desktop prompt or a slow session bus.
async fn blocking<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, KeyError> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(operation).await {
        Ok(result) => result.map_err(|error| error.code().to_owned()),
        Err(_) => Err(KeyError::Unavailable.code().to_owned()),
    }
}

/// The stored device key of the engine origin, `null` when there is none.
#[tauri::command]
async fn load_key(caller: ReadCaller) -> Result<Option<String>, String> {
    let engine = Arc::clone(caller.session.engine());
    caller.answer(blocking(move || engine.keys.load()).await)
}

/// Stores the device key, 64 lowercase hexadecimal characters.
#[tauri::command]
async fn save_key(
    caller: EngineCaller,
    _app: AppHandle,
    sign_ins: State<'_, mcp::SignIns>,
    key: String,
) -> Result<(), String> {
    let key = Zeroizing::new(key);
    #[cfg(any(target_os = "macos", windows, test))]
    if caller.0.is_open() {
        quick_shortcut::clear(&_app);
        quick_chat::clear(&_app);
    }
    let engine = Arc::clone(caller.0.engine());
    let saving = blocking(move || engine.keys.save(&key));
    #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
    let saving = desktop::change_key(&_app, saving);
    let saved = saving.await;
    #[cfg(windows)]
    if saved.is_ok() {
        windows_alerts::forget(&_app, &caller.0);
    }
    #[cfg(target_os = "android")]
    if saved.is_ok() {
        // A replacement pairing must opt in for itself.
        let _ = _app
            .state::<NativeNotifications>()
            .unpair(&caller.0.engine().origin)
            .await;
    }
    #[cfg(any(target_vendor = "apple", windows))]
    if saved.is_ok() && _app.state::<Arc<Shell>>().settle(&caller.0, true) {
        // The key counts, also when the address cannot be written.
        let _ = keep(&_app, &caller.0);
    }
    sign_ins.cancel_all();
    caller.answer(saved)
}

/// Removes the device key; succeeds when there is none. Also stops and forgets
/// the node on this computer, which belongs to that device.
#[tauri::command]
async fn clear_key(
    caller: EngineCaller,
    _app: AppHandle,
    sign_ins: State<'_, mcp::SignIns>,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", windows, test))]
    if caller.0.is_open() {
        quick_shortcut::clear(&_app);
        quick_chat::clear(&_app);
    }
    let engine = Arc::clone(caller.0.engine());
    let clearing = async {
        #[cfg(target_vendor = "apple")]
        // Not from an engine that has not replaced the previous one.
        if caller.0.settled().await {
            // Do not let a failure in the shared store keep a device paired.
            let _ = _app.state::<NativeNotifications>().disconnect().await;
        }
        #[cfg(target_os = "android")]
        let _ = _app
            .state::<NativeNotifications>()
            .unpair(&engine.origin)
            .await;
        blocking(move || engine.keys.clear()).await?;
        #[cfg(windows)]
        windows_alerts::forget(&_app, &caller.0);
        #[cfg(any(target_os = "macos", windows, test))]
        desktop::forget(&_app, &caller.0).await?;
        Ok::<_, String>(())
    };
    #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
    let clearing = desktop::change_key(&_app, clearing);
    let cleared = clearing.await;
    // Only now: a sign-in that begins later finds no key.
    sign_ins.cancel_all();
    caller.answer(cleared)
}

/// Opens a Composio page in the system browser, only one that
/// [`composio::page`] allows. Rejects with a fixed code: the opener's own
/// error can contain the address.
#[tauri::command]
async fn open_composio(
    _caller: EngineCaller,
    app: AppHandle,
    url: String,
) -> Result<(), &'static str> {
    let page = composio::page(&url).ok_or(INVALID)?;
    if open_page(app, page, None).await {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

/// Opens only a Codex device page or a Claude manual sign-in page.
#[tauri::command]
async fn open_ai_sign_in(
    _caller: EngineCaller,
    app: AppHandle,
    url: String,
) -> Result<(), &'static str> {
    let page = ai_sign_in::page(&url).ok_or(INVALID)?;
    if open_page(app, page, None).await {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

/// Hands `page` to the system; whether it took it. Drops the opener's own
/// error, which can contain the address.
async fn open_page(app: AppHandle, page: Url, with: Option<&'static str>) -> bool {
    // Off the async workers: the opener waits for the system's launcher.
    tauri::async_runtime::spawn_blocking(move || app.opener().open_url(page, with))
        .await
        .is_ok_and(|opened| opened.is_ok())
}

/// Starts signing in to an MCP server and opens its page in the system
/// browser; see [`mcp`]. Returns once the browser has it. The page asks the
/// engine how the sign-in ended.
#[tauri::command]
async fn mcp_sign_in(
    caller: EngineCaller,
    app: AppHandle,
    sign_ins: State<'_, mcp::SignIns>,
    request: serde_json::Value,
) -> Result<(), &'static str> {
    let request = mcp::Request::parse(request).ok_or(INVALID)?;
    // Before the key is read, so that `clear_key` also ends this one.
    let sign_in = sign_ins.begin(request.id())?;
    let engine = Arc::clone(caller.0.engine());
    let key = blocking(move || engine.keys.load())
        .await
        .map_err(|_| UNAVAILABLE)?
        .map(Zeroizing::new)
        .ok_or(mcp::UNAUTHORIZED)?;
    let open = |page| open_page(app, page, SIGN_IN_BROWSER);
    let started = sign_in.start(caller.0.clone(), key, request, open).await;
    caller.answer(started)
}

/// Stops waiting for the browser; the page also cancels at the engine.
#[tauri::command]
async fn cancel_mcp_sign_in(
    _caller: EngineCaller,
    sign_ins: State<'_, mcp::SignIns>,
    id: String,
) -> Result<(), &'static str> {
    sign_ins.cancel(&id);
    Ok(())
}

/// What the launcher shows.
#[cfg(any(target_vendor = "apple", windows))]
#[tauri::command]
async fn server_info(
    _caller: LauncherCaller,
    shell: State<'_, Arc<Shell>>,
) -> Result<shell::ServerInfo, &'static str> {
    shell.info().ok_or(FORBIDDEN)
}

/// Called by the setup page's Paste button. A clipboard owner may take
/// time to supply the text. Never return it to a page opened in the meantime.
#[cfg(windows)]
#[tauri::command]
async fn paste_pairing_link(
    _caller: LauncherCaller,
    window: tauri::WebviewWindow,
    shell: State<'_, Arc<Shell>>,
) -> Result<String, &'static str> {
    if shell.session().is_some() || !window.is_visible().unwrap_or(false) {
        return Err(FORBIDDEN);
    }
    let text = tauri::async_runtime::spawn_blocking(|| {
        use clipboard_win::{Clipboard, formats, get, size};

        let _clipboard = Clipboard::new().map_err(|_| UNAVAILABLE)?;
        // Bound the UTF-16 allocation before decoding, under the same lock.
        if size(formats::CF_UNICODETEXT).is_none_or(|bytes| bytes.get() > 2048) {
            return Err(INVALID);
        }
        let text: String = get(formats::Unicode).map_err(|_| UNAVAILABLE)?;
        Ok(Zeroizing::new(text))
    })
    .await
    .map_err(|_| UNAVAILABLE)??;
    if !window.url().is_ok_and(|url| shell::is_launcher(&url)) || shell.session().is_some() {
        return Err(FORBIDDEN);
    }
    server::pairing_link(&text)
}

/// Checks that a croffle engine answers at `address` and opens its page, with
/// the token if `address` is a pairing link; see [`server::admit`]. A later
/// call replaces one that is still running. Only the origin is remembered,
/// once the page has started and this device is paired; see [`keep`].
#[cfg(any(target_vendor = "apple", windows))]
#[tauri::command]
async fn connect_server(
    _caller: LauncherCaller,
    app: AppHandle,
    shell: State<'_, Arc<Shell>>,
    address: String,
) -> Result<(), &'static str> {
    let address = Zeroizing::new(address);
    let attempt = shell.attempt().ok_or(FORBIDDEN)?;
    let address = server::admit(&shell, attempt, &address).await?;
    let (page, offer) = (address.page(), address.pairs());
    let grant = |origin: &EngineOrigin| grant_engine(&app, origin).is_ok();
    let session = shell
        .open(attempt, address.origin, offer, grant)
        .ok_or(UNAVAILABLE)?;
    surroundings::select(&app, &session).await;
    if !show(&app, page.as_str()) {
        expire(&app, &session);
        return Err(UNAVAILABLE);
    }
    expect_start(app, session);
    Ok(())
}

/// Shows the launcher so that the user can change the engine or, with
/// `pairing`, enter a pairing link for this one. Takes no address: an engine's
/// page cannot choose the next one.
#[cfg(any(target_vendor = "apple", windows))]
#[tauri::command]
async fn show_server_setup(
    caller: EngineCaller,
    app: AppHandle,
    shell: State<'_, Arc<Shell>>,
    pairing: Option<shell::Pairing>,
) -> Result<(), &'static str> {
    if !shell.leave(&caller.0, pairing) {
        return Ok(());
    }
    #[cfg(any(target_os = "macos", windows))]
    leave_engine(&app);
    if show(&app, shell::LAUNCHER) {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

/// The engine's page has started, so it stays. If this device is not paired
/// with a new engine yet, `save_key` settles the session instead.
#[cfg(any(target_vendor = "apple", windows))]
#[tauri::command]
async fn server_ready(
    caller: EngineCaller,
    app: AppHandle,
    shell: State<'_, Arc<Shell>>,
) -> Result<(), &'static str> {
    let session = caller.0;
    if shell.started(&session) && server::settle(&shell, &session).await {
        keep(&app, &session)?;
    }
    Ok(())
}

/// Makes the engine of `session`, which has just settled, the one that the
/// next start connects to. On Apple platforms also ends the notifications
/// of an earlier one.
#[cfg(any(target_vendor = "apple", windows))]
fn keep(app: &AppHandle, session: &Session) -> Result<(), &'static str> {
    #[cfg(target_vendor = "apple")]
    adopt(app, session);
    let dir = config_dir(app).map_err(|_| UNAVAILABLE)?;
    app.state::<Arc<Shell>>()
        .remember(session, |origin| server::save(&dir, origin))
}

/// Not awaited: retrying a pending revocation may wait for the gateway.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
fn adopt(app: &AppHandle, session: &Session) {
    let (app, session) = (app.clone(), session.clone());
    tauri::async_runtime::spawn(async move {
        let notifications = app.state::<NativeNotifications>();
        tokio::select! {
            biased;
            () = session.closed() => {}
            () = notifications.adopt(&session.engine().origin) => {}
        }
    });
}

/// Where the saved server and the page's preferences are. A Mac signed for
/// the shared iOS APNs topic has a different bundle ID, but must find what the
/// original Mac app saved.
fn config_dir(app: &AppHandle) -> tauri::Result<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    if app.config().identifier == "app.croffle.client" {
        return Ok(app.path().config_dir()?.join("dev.croffle.client"));
    }
    app.path().app_config_dir()
}

/// Loads `url` in the main webview; `false` when that is not possible.
#[cfg(any(target_vendor = "apple", windows))]
fn show(app: &AppHandle, url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    app.get_webview_window(MAIN)
        .is_some_and(|main| main.navigate(url).is_ok())
}

/// The node stops before the window can open another engine. The launcher
/// has no unread count or alerts, and stays in the theme of the engine left.
#[cfg(any(target_os = "macos", windows))]
fn leave_engine(app: &AppHandle) {
    quick_shortcut::clear(app);
    quick_chat::clear(app);
    desktop::revoke(app);
    #[cfg(windows)]
    windows_alerts::reset(app);
}

/// Ends `session` if its page has not started, and the node with it.
#[cfg(any(target_vendor = "apple", windows))]
fn expire(app: &AppHandle, session: &Session) -> bool {
    let expired = app.state::<Arc<Shell>>().expire(session);
    #[cfg(any(target_os = "macos", windows))]
    if expired {
        leave_engine(app);
    }
    expired
}

/// Brings the launcher back if the page of `session` does not start in time,
/// even when the webview never reports a load error.
#[cfg(any(target_vendor = "apple", windows))]
fn expect_start(app: AppHandle, session: Session) {
    // Even an incompatible page that never reports ready can need an update.
    #[cfg(target_os = "ios")]
    mobile_update::check(&app, &session);
    tauri::async_runtime::spawn(async move {
        // In steps, so that hardly any of the time passes while iOS has
        // suspended the app.
        for _ in 0..START_SECONDS {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        if expire(&app, &session) {
            show(&app, shell::LAUNCHER);
        }
    });
}

/// Loads the page again after the system ended its process, which iOS does to
/// save memory. Falls back to the launcher like a first load.
#[cfg(target_vendor = "apple")]
fn recover(webview: &Webview) {
    let app = webview.app_handle();
    // Losing either page ends a pending question; only main can be restored.
    #[cfg(target_os = "macos")]
    {
        desktop::prompt::dismiss(app, webview.label());
        if webview.label() == quick_chat::LABEL {
            quick_chat::clear(app);
        }
    }
    if webview.label() != MAIN {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        quick_shortcut::clear(app);
        quick_chat::clear(app);
    }
    match app.state::<Arc<Shell>>().restart() {
        shell::Restart::Launcher => {
            show(app, shell::LAUNCHER);
        }
        shell::Restart::Engine { session, started } => {
            // Reloading keeps the user's place, but needs a page. If it fails,
            // the page does not start.
            if started {
                let _ = webview.reload();
            } else {
                show(app, session.engine().origin.url().as_str());
            }
            expect_start(app.clone(), session);
        }
    }
}

/// Matches the window, its background, and the keyboard to the theme of a page
/// from before `save_preferences` did that on iOS.
#[cfg(target_os = "ios")]
#[tauri::command]
async fn ios_theme(
    _caller: EngineCaller,
    plugin: State<'_, ios::IosPlugin>,
    dark: bool,
) -> Result<(), &'static str> {
    plugin.set_theme(Some(dark)).await.map_err(|_| UNAVAILABLE)
}

/// Plays one of the haptics in [`ios::HAPTICS`].
#[cfg(target_os = "ios")]
#[tauri::command]
async fn ios_haptic(
    _caller: EngineCaller,
    plugin: State<'_, ios::IosPlugin>,
    kind: String,
) -> Result<(), &'static str> {
    if !ios::HAPTICS.contains(&kind.as_str()) {
        return Err(INVALID);
    }
    plugin.haptic(&kind).await.map_err(|_| UNAVAILABLE)
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn android_notifications(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
    action: notifications::Action,
    gateway: String,
) -> Result<notifications::Settings, &'static str> {
    native_notifications(caller, &notifications, action, &gateway).await
}

#[cfg(target_os = "ios")]
#[tauri::command]
async fn ios_notifications(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
    action: notifications::Action,
    gateway: String,
) -> Result<notifications::Settings, &'static str> {
    native_notifications(caller, &notifications, action, &gateway).await
}

#[cfg(target_os = "macos")]
#[tauri::command]
async fn macos_notifications(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
    action: notifications::Action,
    gateway: String,
) -> Result<notifications::Settings, &'static str> {
    native_notifications(caller, &notifications, action, &gateway).await
}

/// The arguments of a desktop live alert. Anything malformed rejects the
/// call with `invalid`.
#[cfg(any(target_os = "macos", windows))]
struct LiveAlert(notifications::Alert);

#[cfg(any(target_os = "macos", windows))]
impl<'de, R: Runtime> CommandArg<'de, R> for LiveAlert {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        match item.message.payload() {
            tauri::ipc::InvokeBody::Json(arguments) => notifications::Alert::from_page(arguments),
            tauri::ipc::InvokeBody::Raw(_) => None,
        }
        .map(Self)
        .ok_or_else(|| InvokeError::from(INVALID))
    }
}

/// Presents a bounded live alert; never asks for permission or registers.
#[cfg(target_os = "macos")]
#[tauri::command]
async fn macos_notify(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
    alert: LiveAlert,
) -> Result<(), &'static str> {
    let work = notifications.notify(&caller.0.engine().origin, alert.0);
    while_open(&caller, work).await
}

/// Reconciles the app icon with the Chats list, including after a wake.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
#[tauri::command]
async fn set_unread_count(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
    count: u32,
) -> Result<(), &'static str> {
    let work = notifications.set_unread_count(&caller.0.engine().origin, count);
    while_open(&caller, work).await
}

/// The preview key goes only to the active engine, never the launcher.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
#[tauri::command]
async fn notification_key(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
    binding: String,
) -> Result<Option<String>, &'static str> {
    let work = notifications.preview_key(&caller.0.engine().origin, &binding, now());
    while_open(&caller, work).await
}

/// Takes the oldest pending tap or typed response once. A warm wake signal
/// itself contains no data.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
#[tauri::command]
async fn notification_open(
    caller: EngineCaller,
    notifications: State<'_, NativeNotifications>,
) -> Result<Option<notifications::Open>, &'static str> {
    let work = notifications.take_open(&caller.0.engine().origin);
    while_open(&caller, work).await
}

#[cfg(any(target_vendor = "apple", target_os = "android"))]
fn now() -> u64 {
    // A clock before 1970 only makes a registration look old.
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |time| time.as_secs())
}

#[cfg(any(target_vendor = "apple", target_os = "android"))]
async fn while_open<T>(
    caller: &EngineCaller,
    work: impl Future<Output = Result<T, notifications::Failure>>,
) -> Result<T, &'static str> {
    if !caller.0.settled().await {
        return Err(FORBIDDEN);
    }
    tokio::select! {
        biased;
        () = caller.0.closed() => Err(FORBIDDEN),
        result = work => caller.answer(result.map_err(notifications::Failure::code)),
    }
}

/// The previous server keeps its registration until this one takes its place.
/// Never return a token to a session that was left.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
async fn native_notifications(
    caller: EngineCaller,
    notifications: &NativeNotifications,
    action: notifications::Action,
    gateway: &str,
) -> Result<notifications::Settings, &'static str> {
    let origin = &caller.0.engine().origin;
    #[cfg(mobile)]
    let work = notifications.run(origin, action, gateway, now());
    #[cfg(target_os = "macos")]
    let work = notifications.run_mac(origin, action, gateway, now());
    if action != notifications::Action::Disable {
        return while_open(&caller, work).await;
    }
    if !caller.0.settled().await {
        // This server has none to turn off; the previous one's stay.
        return caller.answer(Ok(notifications::Settings::default()));
    }
    // Once started, finish even if the user leaves: they want alerts off.
    caller.answer(work.await.map_err(notifications::Failure::code))
}

/// Starts the shell; on failure prints the reason and exits with status 1.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(message) = start() {
        eprintln!("croffle-native: {message}");
        std::process::exit(1);
    }
}

/// The capability of the page of the engine at `origin`, and of no other page.
/// Names no window: that would include every webview in it.
fn engine_capability(origin: &EngineOrigin) -> CapabilityBuilder {
    let capability = CapabilityBuilder::new("engine")
        .remote(origin.ipc_pattern().to_owned())
        .local(false)
        .webview(MAIN);
    let capability = COMMANDS
        .map(|command| format!("allow-{}", command.replace('_', "-")))
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(any(target_vendor = "apple", target_os = "android"))]
    let capability = NOTIFICATION_PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(target_os = "android")]
    let capability = capability.permission("allow-android-notifications");
    #[cfg(windows)]
    let capability = WINDOWS_PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(any(target_vendor = "apple", windows))]
    let capability = SERVER_PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(desktop)]
    let capability = capability.permission(zoom::PERMISSION);
    #[cfg(any(target_os = "macos", windows, test))]
    let capability = capability.permission("allow-set-quick-chat-shortcut");
    #[cfg(target_os = "macos")]
    let capability = WINDOW_PERMISSIONS
        .into_iter()
        .chain(MACOS_PERMISSIONS)
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
    let capability = desktop::import::PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(any(target_os = "macos", windows, test))]
    let capability = desktop::PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(target_os = "ios")]
    let capability = IOS_PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    preferences::PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission)
}

/// Added only when Shell first admits an origin, not every time a window is
/// opened: Tauri retains capabilities for engines that were left.
fn grant_engine(app: &AppHandle, origin: &EngineOrigin) -> tauri::Result<()> {
    app.add_capability(engine_capability(origin))?;
    #[cfg(any(target_os = "macos", windows, test))]
    app.add_capability(quick_chat::capability(origin))?;
    Ok(())
}

/// The capability of the launcher, and of no page from an engine. Names no
/// window, like [`engine_capability`].
#[cfg(any(target_vendor = "apple", windows))]
fn launcher_capability() -> CapabilityBuilder {
    let capability = CapabilityBuilder::new("launcher").local(true).webview(MAIN);
    let capability = LAUNCHER_PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    #[cfg(windows)]
    let capability = capability.permission("allow-paste-pairing-link");
    #[cfg(target_os = "macos")]
    let capability = WINDOW_PERMISSIONS
        .into_iter()
        .fold(capability, CapabilityBuilder::permission);
    capability
}

/// Camera prompts belong to the bundled setup page, never to a server
/// selected there. Check both the visible page and the current shell phase.
#[cfg(any(not(target_os = "android"), test))]
fn web_permission(shell: &Shell, page: &Url, kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Camera if shell::is_launcher(page) && shell.allows(page) => {
            PermissionResponse::Default
        }
        // Windows alerts require native opt-in, not a WebView2 permission.
        PermissionKind::Notifications
            if !cfg!(windows)
                && shell
                    .session()
                    .is_some_and(|session| session.engine().origin.allows(page)) =>
        {
            PermissionResponse::Default
        }
        _ => PermissionResponse::Deny,
    }
}

/// Android has no launcher. Only its fixed HTTPS engine can ask to scan.
#[cfg(any(target_os = "android", test))]
fn android_engine_page(shell: &Shell, page: &Url, event: tauri::webview::PageLoadEvent) -> bool {
    event == tauri::webview::PageLoadEvent::Finished
        && page.scheme() == "https"
        && shell.allows(page)
}

fn start() -> Result<(), String> {
    let runtime = runtime_origin()?;
    let invalid = |error: OriginError| format!("invalid {ORIGIN_VAR}: {error}");
    #[cfg(not(any(target_vendor = "apple", windows)))]
    let shell = {
        let origin = configured_origin(runtime.as_deref()).map_err(invalid)?;
        #[cfg(target_os = "android")]
        if origin.url().scheme() != "https" {
            return Err(format!("{ORIGIN_VAR} must be an HTTPS origin on Android"));
        }
        Shell::fixed(origin)
            .ok_or_else(|| format!("invalid {ORIGIN_VAR}: not usable as an IPC origin"))?
    };
    #[cfg(any(target_vendor = "apple", windows))]
    let (chosen, hint) = {
        let parse = |text: &str| EngineOrigin::parse(text).map_err(invalid);
        let chosen = runtime.as_deref().map(parse).transpose()?;
        let hint = BUILT_ORIGIN.map(parse).transpose()?;
        (chosen, hint)
    };
    #[cfg(any(target_vendor = "apple", target_os = "android"))]
    let gateway =
        notifications::gateway_origin(option_env!("CROFFLE_GATEWAY_URL").filter(|v| !v.is_empty()))
            .map_err(|error| format!("invalid CROFFLE_GATEWAY_URL: {error}"))?;
    let builder = tauri::Builder::default();
    // The first plugin: a second start shows the running app and ends here.
    #[cfg(any(target_os = "macos", windows, test))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        desktop::show(app);
    }));
    #[cfg(any(target_os = "macos", windows, test))]
    let builder = quick_shortcut::install(builder).manage(quick_chat::QuickChat::default());
    #[cfg(windows)]
    let builder = builder.manage(windows_alerts::Alerts::default());
    #[cfg(desktop)]
    let builder = builder.on_window_event(surroundings::on_event);
    #[cfg(target_vendor = "apple")]
    let builder = builder.on_web_content_process_terminate(recover);
    // Register before UIApplicationMain: a cold tap arrives with the scene
    // that creates the first webview, not necessarily after it exists.
    #[cfg(target_os = "ios")]
    let builder = builder.plugin(ios::init());
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::init());
    #[cfg(mobile)]
    let builder = builder
        .manage(std::sync::Mutex::new(mobile_update::Checks::default()))
        .on_window_event(mobile_update::on_event);
    let app = builder
        // Used from Rust only: the engine page gets none of the plugin's
        // commands, and links in the page are left alone.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            load_key,
            save_key,
            clear_key,
            open_composio,
            open_ai_sign_in,
            mcp_sign_in,
            cancel_mcp_sign_in,
            #[cfg(any(target_vendor = "apple", windows))]
            server_info,
            #[cfg(any(target_vendor = "apple", windows))]
            connect_server,
            #[cfg(windows)]
            paste_pairing_link,
            #[cfg(any(target_vendor = "apple", windows))]
            show_server_setup,
            #[cfg(any(target_vendor = "apple", windows))]
            server_ready,
            #[cfg(any(target_vendor = "apple", target_os = "android"))]
            notification_key,
            #[cfg(any(target_vendor = "apple", target_os = "android"))]
            notification_open,
            #[cfg(any(target_vendor = "apple", target_os = "android"))]
            set_unread_count,
            #[cfg(target_os = "android")]
            android_notifications,
            #[cfg(windows)]
            windows_alerts::windows_notifications,
            #[cfg(windows)]
            windows_alerts::windows_notify,
            #[cfg(windows)]
            windows_alerts::set_unread_count,
            #[cfg(windows)]
            windows_alerts::notification_open,
            #[cfg(target_os = "ios")]
            ios_theme,
            #[cfg(target_os = "ios")]
            ios_haptic,
            #[cfg(target_os = "ios")]
            ios_notifications,
            #[cfg(target_os = "macos")]
            macos_notifications,
            #[cfg(target_os = "macos")]
            macos_notify,
            #[cfg(target_os = "macos")]
            desktop::screen::computer_screen_setup,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::computer_info,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::computer_start,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::computer_apply,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::computer_stop,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::computer_cancel,
            #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
            desktop::import::discover_local_bots,
            #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
            desktop::import::discover_local_openmausbots,
            #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
            desktop::import::load_local_bot,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::prompt::node_prompt,
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::prompt::node_answer,
            preferences::load_preferences,
            preferences::save_preferences,
            #[cfg(desktop)]
            zoom::zoom_page,
            #[cfg(any(target_os = "macos", windows, test))]
            crate::quick_shortcut::set_quick_chat_shortcut,
            #[cfg(any(target_os = "macos", windows, test))]
            quick_chat::quick_chat_window
        ])
        .setup(move |app| {
            #[cfg(any(target_vendor = "apple", windows))]
            let shell = {
                app.add_capability(launcher_capability())?;
                let saved = server::load(&config_dir(app.handle())?);
                Shell::launcher(chosen.as_ref(), saved, hint.as_ref())
            };
            let shell = Arc::new(shell);
            let initial = shell.session();
            let page = match &initial {
                Some(session) => {
                    let origin = &session.engine().origin;
                    grant_engine(app.handle(), origin)?;
                    WebviewUrl::External(origin.url().clone())
                }
                None => WebviewUrl::App("index.html".into()),
            };
            // Before the window, whose webview the plugin gets on creation.
            #[cfg(target_os = "ios")]
            {
                let phone = app.state::<ios::IosPlugin>().inner().clone();
                app.manage(notifications::Notifications::new(phone, gateway));
            }
            #[cfg(target_os = "android")]
            {
                let session = initial.as_ref().ok_or("missing Android engine")?;
                let phone = app.state::<android::AndroidPlugin>().inner().clone();
                #[cfg(not(test))]
                session
                    .engine()
                    .keys
                    .plugin
                    .set(phone.clone())
                    .map_err(|_| "Android key store already initialized")?;
                app.manage(notifications::Notifications::new(phone, gateway));
                adopt(app.handle(), session);
            }
            let navigation = Arc::clone(&shell);
            let permissions = Arc::clone(&shell);
            let (navigating, opening) = (app.handle().clone(), app.handle().clone());
            app.manage(shell);
            app.manage(mcp::SignIns::default());
            #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
            app.manage(desktop::Desktop::new());
            #[cfg(any(target_os = "macos", windows, test))]
            app.add_capability(desktop::prompt::capability())?;
            app.manage(preferences::Turns::default());
            #[cfg(desktop)]
            app.manage(zoom::Zoom::load(app.handle()));
            // Without an engine the launcher follows the system.
            let origin = initial
                .as_ref()
                .map(|session| session.engine().origin.as_str());
            let theme = origin.and_then(|origin| preferences::pinned(app.handle(), origin));
            let window = WebviewWindowBuilder::new(app, MAIN, page)
                .title("Croffle")
                .incognito(true)
                .disable_drag_drop_handler()
                .on_navigation(move |url| {
                    let stays = navigation.allows(url);
                    if !stays && links::ASKED_AS_NAVIGATION {
                        links::follow(&navigating, url);
                    }
                    stays
                })
                .on_new_window(move |url, _| {
                    links::follow(&opening, &url);
                    NewWindowResponse::Deny
                })
                .on_download(|_, _| false);
            #[cfg(not(target_os = "android"))]
            let window = window.on_permission_request(move |webview, kind| {
                webview.url().map_or(PermissionResponse::Deny, |page| {
                    web_permission(&permissions, &page, kind)
                })
            });
            #[cfg(target_os = "android")]
            let window = {
                use std::sync::atomic::{AtomicBool, Ordering};

                // Wry dispatches getUrl to the same Android UI thread that
                // calls this handler. Track main-frame loads instead, clearing
                // permission at the start of every navigation.
                let loaded = Arc::new(AtomicBool::new(false));
                let at_engine = Arc::clone(&loaded);
                window
                    .on_page_load(move |_, page| {
                        loaded.store(
                            android_engine_page(&permissions, page.url(), page.event()),
                            Ordering::Relaxed,
                        );
                    })
                    .on_permission_request(move |_, kind| match kind {
                        PermissionKind::Camera | PermissionKind::Notifications
                            if at_engine.load(Ordering::Relaxed) =>
                        {
                            PermissionResponse::Default
                        }
                        _ => PermissionResponse::Deny,
                    })
            };
            #[cfg(not(any(target_os = "android", windows)))]
            let window = window.initialization_script(MCP_MARKER);
            #[cfg(target_os = "android")]
            let window =
                window.initialization_script(at_root(&[android::MARKER, preferences::MARKER]));
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            let window = window.initialization_script(desktop::import::MARKER);
            #[cfg(all(target_os = "linux", not(test)))]
            let window = window.on_page_load(|window, page| {
                zoom::loaded(window.as_ref(), &page);
                if page.event() == tauri::webview::PageLoadEvent::Started {
                    desktop::revoke(window.app_handle());
                }
            });
            // iOS would make the window exactly this large instead of filling
            // the screen, leaving most of the page outside it.
            #[cfg(desktop)]
            let window = window
                .inner_size(1280.0, 800.0)
                .min_inner_size(360.0, 560.0);
            // Before the saved engine paints. The effects are for Windows:
            // keep the native caption, resize handles, and Snap menu. Mica is
            // best effort; the content stays opaque on every OS.
            #[cfg(desktop)]
            let window = window.theme(theme);
            #[cfg(windows)]
            let window = {
                use tauri::window::{Effect, EffectsBuilder};

                window
                    .effects(EffectsBuilder::new().effect(Effect::Mica).build())
                    .background_color(windows_window::background(theme))
                    .initialization_script(windows_markers(origin, theme))
            };
            #[cfg(all(desktop, not(windows)))]
            let window = match theme {
                Some(theme) => window.background_color(surroundings::background(theme)),
                None => window,
            };
            #[cfg(not(any(windows, target_os = "android")))]
            let window = window.initialization_script(preferences::MARKER);
            #[cfg(all(desktop, not(windows)))]
            let window = window.initialization_script(zoom::MARKER);
            // The page fills the whole window; the system still draws the
            // window buttons and handles resizing and full screen.
            #[cfg(target_os = "macos")]
            let window = window
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                .initialization_script(MACOS_MARKER)
                .initialization_script(quick_chat::MARKER)
                .initialization_script(desktop::screen::MARKER);
            #[cfg(target_vendor = "apple")]
            let window = window
                .initialization_script(SERVER_MARKER)
                .initialization_script(PAIRING_MARKER);
            #[cfg(any(target_os = "macos", windows, test))]
            let window = {
                #[cfg(not(windows))]
                let window = window.initialization_script(desktop::MARKER);
                window.on_page_load(|window, page| {
                    zoom::loaded(window.as_ref(), &page);
                    desktop::loaded(window.as_ref(), &page);
                })
            };
            // No bar with arrows and a check mark above the keyboard.
            #[cfg(target_os = "ios")]
            let window = window
                .with_input_accessory_view_builder(|_| None)
                .initialization_script(IOS_MARKER);
            #[cfg(windows)]
            if tauri::webview_version().is_err() || window.build().is_err() {
                windows_window::recover(app.handle());
            }
            // Only the window knows the system's theme.
            #[cfg(all(desktop, not(windows)))]
            surroundings::fill(&window.build()?);
            #[cfg(mobile)]
            {
                window.build()?;
                // The plugin has the webview now.
                let app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    surroundings::apply(&app, theme).await;
                });
            }
            #[cfg(target_os = "android")]
            if let Some(session) = &initial {
                mobile_update::check(app.handle(), session);
            }
            #[cfg(any(target_os = "macos", windows, test))]
            desktop::install(app.handle());
            #[cfg(any(target_vendor = "apple", windows))]
            if let Some(session) = initial {
                expect_start(app.handle().clone(), session);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|error| format!("cannot start: {error}"))?;
    // Install the Mac delegate before AppKit finishes launching, including
    // when a tap on an old local alert is what launched this process.
    #[cfg(target_os = "macos")]
    app.manage(macos::MacPlugin::install(app.handle(), gateway));
    #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
    app.run(|app, event| {
        #[cfg(any(target_os = "macos", windows, test))]
        if matches!(event, tauri::RunEvent::Exit)
            || matches!(&event, tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } if label == MAIN)
        {
            quick_shortcut::clear(app);
            quick_chat::clear(app);
        }
        #[cfg(windows)]
        if matches!(event, tauri::RunEvent::Exit) {
            windows_alerts::reset(app);
        }
        desktop::on_event(app, &event);
    });
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows, test)))]
    app.run(|_, _| {});
    Ok(())
}

/// The run-time engine origin override; desktop only, since mobile apps get
/// no environment.
#[cfg(desktop)]
fn runtime_origin() -> Result<Option<String>, String> {
    use std::env::{self, VarError};
    match env::var(ORIGIN_VAR) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(format!("invalid {ORIGIN_VAR}: not UTF-8")),
    }
}

#[cfg(mobile)]
fn runtime_origin() -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use tauri::utils::url::UrlPattern;

    use super::*;

    fn engine_at(text: &str) -> (EngineOrigin, ExecutionContext) {
        let origin = EngineOrigin::parse(text).expect("origin");
        let pattern = origin.ipc_pattern().parse().expect("pattern");
        (origin, ExecutionContext::Remote { url: pattern })
    }

    fn engine() -> (EngineOrigin, ExecutionContext) {
        engine_at("http://127.0.0.1:8080")
    }

    fn pattern_of(context: ExecutionContext) -> UrlPattern {
        let ExecutionContext::Remote { url } = context else {
            panic!("remote context");
        };
        url
    }

    fn page(text: &str) -> Url {
        Url::parse(text).expect("page")
    }

    fn caller<'a>(webview: &'a str, window: &'a str, page: &'a Url) -> Caller<'a> {
        Caller {
            webview,
            window,
            page: Some(page),
        }
    }

    #[test]
    fn engine_page_in_main_window_through_engine_capability_is_allowed() {
        let (origin, context) = engine();
        let at = page("http://127.0.0.1:8080/?view=chat");
        assert!(caller_allowed(
            &origin,
            &context,
            caller(MAIN, MAIN, &at),
            [&context]
        ));
    }

    #[test]
    fn other_windows_webviews_and_pages_are_refused() {
        let (origin, context) = engine();
        let home = page("http://127.0.0.1:8080/");
        assert!(!caller_allowed(
            &origin,
            &context,
            caller("other", MAIN, &home),
            [&context]
        ));
        assert!(!caller_allowed(
            &origin,
            &context,
            caller(MAIN, "other", &home),
            [&context]
        ));
        for elsewhere in [
            "http://127.0.0.1:8081/",
            "https://127.0.0.1:8080/",
            "http://localhost:8080/",
            "about:blank",
            shell::LAUNCHER,
        ] {
            let at = page(elsewhere);
            assert!(
                !caller_allowed(&origin, &context, caller(MAIN, MAIN, &at), [&context]),
                "{elsewhere}"
            );
        }
        let unknown = Caller {
            webview: MAIN,
            window: MAIN,
            page: None,
        };
        assert!(!caller_allowed(&origin, &context, unknown, [&context]));
    }

    #[test]
    fn calls_not_granted_by_the_engine_capability_alone_are_refused() {
        let (origin, context) = engine();
        let home = page("http://127.0.0.1:8080/");
        let none: [&ExecutionContext; 0] = [];
        assert!(!caller_allowed(
            &origin,
            &context,
            caller(MAIN, MAIN, &home),
            none
        ));
        let local = ExecutionContext::Local;
        assert!(!caller_allowed(
            &origin,
            &context,
            caller(MAIN, MAIN, &home),
            [&local]
        ));
        assert!(!caller_allowed(
            &origin,
            &context,
            caller(MAIN, MAIN, &home),
            [&context, &local]
        ));
        let wildcard = ExecutionContext::Remote {
            url: "http://*".parse().expect("pattern"),
        };
        assert!(!caller_allowed(
            &origin,
            &context,
            caller(MAIN, MAIN, &home),
            [&wildcard]
        ));
        let other_port = ExecutionContext::Remote {
            url: "http://127.0.0.1:8081".parse().expect("pattern"),
        };
        assert!(!caller_allowed(
            &origin,
            &context,
            caller(MAIN, MAIN, &home),
            [&other_port]
        ));
    }

    #[test]
    fn only_the_launcher_in_the_main_window_through_the_local_capability_is_allowed() {
        let launcher = page(shell::LAUNCHER);
        let local = ExecutionContext::Local;
        let remote = engine().1;
        let main = || caller(MAIN, MAIN, &launcher);
        assert!(launcher_allowed(main(), [&local]));
        for (webview, window) in [("other", MAIN), (MAIN, "other")] {
            let elsewhere = caller(webview, window, &launcher);
            assert!(!launcher_allowed(elsewhere, [&local]));
        }
        let none: [&ExecutionContext; 0] = [];
        assert!(!launcher_allowed(main(), none));
        assert!(!launcher_allowed(main(), [&remote]));
        assert!(!launcher_allowed(main(), [&local, &remote]));
        let engine_page = page("http://127.0.0.1:8080/");
        let at_engine = caller(MAIN, MAIN, &engine_page);
        assert!(!launcher_allowed(at_engine, [&local]));
    }

    #[test]
    fn camera_prompt_requires_the_launcher_page_and_phase() {
        let shell = Shell::launcher(None, None, None);
        let launcher = page(shell::LAUNCHER);
        let camera = |url: &Url| web_permission(&shell, url, PermissionKind::Camera);
        assert_eq!(camera(&launcher), PermissionResponse::Default);
        assert_eq!(
            web_permission(&shell, &launcher, PermissionKind::Microphone),
            PermissionResponse::Deny
        );
        assert_eq!(
            camera(&launcher.join("node.html").expect("node page")),
            PermissionResponse::Deny
        );
        let attempt = shell.attempt().expect("attempt");
        let session = shell
            .open(attempt, engine().0, false, |_| true)
            .expect("session");
        assert_eq!(camera(&launcher), PermissionResponse::Deny);
        let engine_page = session.engine().origin.url();
        assert_eq!(camera(engine_page), PermissionResponse::Deny);
        assert!(shell.leave(&session, None));
        assert_eq!(camera(engine_page), PermissionResponse::Deny);
        assert_eq!(camera(&launcher), PermissionResponse::Default);
    }

    #[test]
    fn android_camera_requires_a_finished_load_at_the_fixed_https_origin() {
        use tauri::webview::PageLoadEvent::{Finished, Started};

        let engine = page("https://engine.example.com/");
        let shell = Shell::fixed(engine_at(engine.as_str()).0).expect("fixed engine");
        assert!(!android_engine_page(&shell, &engine, Started));
        assert!(android_engine_page(&shell, &engine, Finished));
        for other in [
            "https://engine.example.com:8443/",
            "https://other.example.com/",
            "http://engine.example.com/",
            shell::LAUNCHER,
        ] {
            assert!(!android_engine_page(&shell, &page(other), Finished));
        }
    }

    #[test]
    fn an_answer_for_an_engine_that_was_left_is_withheld() {
        let shell = Shell::launcher(None, None, None);
        let attempt = shell.attempt().expect("attempt");
        let session = shell
            .open(attempt, engine().0, false, |_| true)
            .expect("session");
        let caller = EngineCaller(session.clone());
        let answer = || caller.answer(Ok::<_, String>("key"));
        assert_eq!(answer(), Ok("key"));
        assert!(shell.leave(&session, None));
        assert_eq!(answer(), Err(FORBIDDEN.to_owned()));
    }

    #[test]
    fn engine_capability_pattern_matches_only_the_engine_origin() {
        let pattern = pattern_of(engine().1);
        for allowed in [
            "http://127.0.0.1:8080",
            "http://127.0.0.1:8080/",
            "http://127.0.0.1:8080/a?b#c",
        ] {
            assert!(pattern.test(&page(allowed)), "{allowed}");
        }
        for refused in [
            "http://127.0.0.1:8081/",
            "http://127.0.0.1/",
            "https://127.0.0.1:8080/",
            "http://127.0.0.10:8080/",
            "http://localhost:8080/",
            "http://evil.example.com:8080/",
        ] {
            assert!(!pattern.test(&page(refused)), "{refused}");
        }
    }

    #[test]
    fn engine_capability_pattern_keeps_a_default_port_exact() {
        let pattern = pattern_of(engine_at("https://engine.example.com").1);
        assert!(pattern.test(&page("https://engine.example.com")));
        assert!(pattern.test(&page("https://engine.example.com:443/app")));
        for refused in [
            "https://engine.example.com:8443/",
            "http://engine.example.com/",
            "https://other.example.com/",
        ] {
            assert!(!pattern.test(&page(refused)), "{refused}");
        }
    }

    #[test]
    fn configured_origin_prefers_the_run_time_value() {
        let origin = configured_origin(Some("https://engine.example.com")).expect("origin");
        assert_eq!(origin.as_str(), "https://engine.example.com");
        assert_eq!(
            configured_origin(Some("http://engine.example.com")).err(),
            Some(OriginError::Insecure)
        );
    }
}
