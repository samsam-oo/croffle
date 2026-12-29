//! What is around the page in the page's theme: the window and the area behind
//! the page, and on phones the status bar and, on iOS, the keyboard.
//!
//! Pinning a theme here also makes it the system's for the webview, so that
//! its pages, the launcher included, start in it. Without one everything
//! follows the system.

use tauri::{AppHandle, Theme};

/// `--background` of `theme` in web/src/tokens.css, in sRGB.
#[cfg(desktop)]
pub(crate) fn background(theme: Theme) -> tauri::webview::Color {
    use tauri::webview::Color;

    if theme == Theme::Dark {
        Color(21, 21, 21, 255)
    } else {
        Color(255, 255, 255, 255)
    }
}

/// Pins `theme`, or releases it; it must not pin today's system theme.
#[cfg(desktop)]
pub(crate) async fn apply(app: &AppHandle, theme: Option<Theme>) {
    use tauri::Manager as _;

    if let Some(main) = app.get_webview_window(crate::MAIN) {
        let _ = main.set_theme(theme);
        // Only macOS sends no event for a change of our own.
        #[cfg(target_os = "macos")]
        fill(&main);
    }
}

#[cfg(mobile)]
pub(crate) async fn apply(app: &AppHandle, theme: Option<Theme>) {
    use tauri::Manager as _;

    #[cfg(target_os = "ios")]
    let phone = app.state::<crate::ios::IosPlugin>();
    #[cfg(target_os = "android")]
    let phone = app.state::<crate::android::AndroidPlugin>();
    let _ = phone
        .set_theme(theme.map(|theme| theme == Theme::Dark))
        .await;
}

/// Gives the area behind the page the background of the theme that the window
/// has now.
#[cfg(all(desktop, not(windows)))]
pub(crate) fn fill(main: &tauri::WebviewWindow) {
    if let Ok(theme) = main.theme() {
        let _ = main.set_background_color(Some(background(theme)));
    }
}

/// Keeps that area in sync across both system and app changes.
#[cfg(desktop)]
pub(crate) fn on_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    use tauri::Manager as _;

    if let tauri::WindowEvent::ThemeChanged(theme) = event
        && window.label() == crate::MAIN
        && let Some(main) = window.app_handle().get_webview_window(crate::MAIN)
    {
        let _ = main.set_background_color(Some(background(*theme)));
    }
}

/// Applies what the user chose for the engine of `session` before its page
/// loads.
#[cfg(any(target_vendor = "apple", windows))]
pub(crate) async fn select(app: &AppHandle, session: &crate::Session) {
    let (handle, engine) = (app.clone(), std::sync::Arc::clone(session.engine()));
    let theme = tauri::async_runtime::spawn_blocking(move || {
        crate::preferences::pinned(&handle, engine.origin.as_str())
    })
    .await;
    if session.is_open() {
        apply(app, theme.unwrap_or_default()).await;
    }
}
