//! croffle app shell: one Tauri window showing the engine-served web UI of
//! a single trusted engine origin.
//!
//! The window never leaves that origin: other navigations, new windows, and
//! downloads are refused, and so are web permission requests other than
//! notifications. The page gets no Tauri API except three commands that
//! keep the device key in the operating system's credential store, and only
//! when the call comes from the main window showing the engine origin.

pub mod keystore;
pub mod origin;

use std::sync::Arc;

use tauri::ipc::{CapabilityBuilder, CommandArg, CommandItem, InvokeError};
use tauri::utils::acl::ExecutionContext;
use tauri::utils::url::UrlPattern;
use tauri::webview::{NewWindowResponse, PermissionKind, PermissionResponse};
use tauri::{Manager, Runtime, State, WebviewUrl, WebviewWindowBuilder};
use url::Url;
use zeroize::Zeroizing;

use keystore::{KeyError, KeyStore};
use origin::{DEFAULT_ORIGIN, EngineOrigin, OriginError};

/// Label of the only window and of its webview.
pub const MAIN: &str = "main";

/// The variable that names the engine origin. Read at build time for the
/// default on every platform and, on desktop, at run time as an override.
pub const ORIGIN_VAR: &str = "CROFFLE_ENGINE_ORIGIN";

/// The key commands, the only commands the engine page may call.
const COMMANDS: [&str; 3] = ["load_key", "save_key", "clear_key"];

/// Rejection of a key command call from anything but the engine page in
/// the main window.
const FORBIDDEN: &str = "forbidden";

/// The engine origin: the run-time value of [`ORIGIN_VAR`] when given
/// (desktop only), else its build-time value, else [`DEFAULT_ORIGIN`].
pub fn configured_origin(runtime: Option<&str>) -> Result<EngineOrigin, OriginError> {
    let text = runtime
        .or(option_env!("CROFFLE_ENGINE_ORIGIN"))
        .unwrap_or(DEFAULT_ORIGIN);
    EngineOrigin::parse(text)
}

/// What the key commands trust, kept as managed state.
struct Engine {
    origin: EngineOrigin,
    /// The execution context of the capability granted to the engine page.
    context: ExecutionContext,
    keys: KeyStore,
}

/// Proof that a key command was invoked by the engine page in the main
/// window. Extracted before the command body runs; a refusal rejects the
/// call with `forbidden`.
struct EngineCaller;

impl<'de, R: Runtime> CommandArg<'de, R> for EngineCaller {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = item.message.webview_ref();
        let engine = webview
            .try_state::<Arc<Engine>>()
            .ok_or_else(|| InvokeError::from(FORBIDDEN))?;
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
            Ok(Self)
        } else {
            Err(InvokeError::from(FORBIDDEN))
        }
    }
}

/// Where a key command call came from.
struct Caller<'a> {
    webview: &'a str,
    window: &'a str,
    /// The page the webview shows now.
    page: Option<&'a Url>,
}

/// Whether a key command call is allowed: the main webview in the main
/// window, currently showing a page of the engine origin, and authorized by
/// Tauri through the engine capability alone. Tauri grants that capability
/// only after matching the IPC request's own origin against the engine
/// origin, so both the requesting frame and the top-level page are checked.
fn caller_allowed<'a>(
    origin: &EngineOrigin,
    context: &ExecutionContext,
    caller: Caller<'_>,
    granted: impl IntoIterator<Item = &'a ExecutionContext>,
) -> bool {
    let mut granted = granted.into_iter().peekable();
    let through_engine = granted.peek().is_some() && granted.all(|granted| granted == context);
    caller.webview == MAIN
        && caller.window == MAIN
        && caller.page.is_some_and(|page| origin.allows(page))
        && through_engine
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
async fn load_key(
    _caller: EngineCaller,
    engine: State<'_, Arc<Engine>>,
) -> Result<Option<String>, String> {
    let engine = Arc::clone(&engine);
    blocking(move || engine.keys.load()).await
}

/// Stores the device key, 64 lowercase hexadecimal characters.
#[tauri::command]
async fn save_key(
    _caller: EngineCaller,
    engine: State<'_, Arc<Engine>>,
    key: String,
) -> Result<(), String> {
    let key = Zeroizing::new(key);
    let engine = Arc::clone(&engine);
    blocking(move || engine.keys.save(&key)).await
}

/// Removes the device key; succeeds when there is none.
#[tauri::command]
async fn clear_key(_caller: EngineCaller, engine: State<'_, Arc<Engine>>) -> Result<(), String> {
    let engine = Arc::clone(&engine);
    blocking(move || engine.keys.clear()).await
}

/// Starts the shell; on failure prints the reason and exits with status 1.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(message) = start() {
        eprintln!("croffle-native: {message}");
        std::process::exit(1);
    }
}

fn start() -> Result<(), String> {
    let origin = configured_origin(runtime_origin()?.as_deref())
        .map_err(|error| format!("invalid {ORIGIN_VAR}: {error}"))?;
    let pattern: UrlPattern = origin
        .ipc_pattern()
        .parse()
        .map_err(|_| format!("invalid {ORIGIN_VAR}: not usable as an IPC origin"))?;
    let engine = Arc::new(Engine {
        keys: KeyStore::new(origin.as_str()),
        context: ExecutionContext::Remote { url: pattern },
        origin,
    });
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![load_key, save_key, clear_key])
        .setup(move |app| {
            let capability = COMMANDS.iter().fold(
                CapabilityBuilder::new("engine")
                    .remote(engine.origin.ipc_pattern().to_owned())
                    .local(false)
                    .window(MAIN)
                    .webview(MAIN),
                |capability, command| {
                    capability.permission(format!("allow-{}", command.replace('_', "-")))
                },
            );
            app.add_capability(capability)?;
            let url = engine.origin.url().clone();
            let navigation = engine.origin.clone();
            let permissions = engine.origin.clone();
            app.manage(engine);
            WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(url))
                .title("croffle")
                .inner_size(1280.0, 800.0)
                .min_inner_size(360.0, 560.0)
                .incognito(true)
                .disable_drag_drop_handler()
                .on_navigation(move |url| navigation.allows(url))
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false)
                .on_permission_request(move |webview, kind| {
                    let engine_page = webview.url().is_ok_and(|page| permissions.allows(&page));
                    match kind {
                        PermissionKind::Notifications if engine_page => PermissionResponse::Default,
                        _ => PermissionResponse::Deny,
                    }
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .map_err(|error| format!("cannot start: {error}"))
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
            "tauri://localhost/",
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
