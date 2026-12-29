//! The decorated Windows frame and its fallback when WebView2 cannot start.

use std::sync::Arc;

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tauri::webview::Color;
use tauri::{AppHandle, Manager, Theme, Window, WindowEvent};
use tauri_plugin_opener::OpenerExt;

use crate::{MAIN, Session, config_dir, preferences};

/// The system choice matters here only before there is a window to ask.
/// Once created, Tauri tracks Windows app mode (including contrast themes)
/// and passes the resolved theme on to WebView2.
pub(super) fn background(theme: Option<Theme>) -> Color {
    let dark = match theme {
        Some(theme) => theme == Theme::Dark,
        None => winreg::HKCU
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
            .is_ok_and(|light| light == 0),
    };
    if dark {
        Color(24, 24, 24, 255)
    } else {
        Color(255, 255, 255, 255)
    }
}

/// Resolve a launcher selection before navigating to its page. The launcher
/// already follows the system, which is also the fallback on a read error.
pub(super) async fn select(app: &AppHandle, session: &Session) {
    let Ok(dir) = config_dir(app) else {
        return;
    };
    let engine = Arc::clone(session.engine());
    let theme = tauri::async_runtime::spawn_blocking(move || {
        preferences::windows_theme(&dir, engine.origin.as_str())
    })
    .await;
    if let Ok(Some(theme)) = theme
        && session.is_open()
    {
        apply(app, Some(theme));
    }
}

/// None releases the override; it must not pin today's system preference.
pub(super) fn apply(app: &AppHandle, theme: Option<Theme>) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.set_theme(theme);
    }
}

/// Keep the surface under the page in sync across both OS and app changes.
pub(super) fn on_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::ThemeChanged(theme) = event
        && window.label() == MAIN
        && let Some(main) = window.app_handle().get_webview_window(MAIN)
    {
        let _ = main.set_background_color(Some(background(Some(*theme))));
    }
}

/// A native task dialog, independent of the failed webview. Run in setup,
/// before the tray and node start: returning the window error from setup
/// would panic, and retrying in the same process would reuse a failed runtime.
pub(super) fn recover(app: &AppHandle) -> ! {
    const MICROSOFT: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";
    const DOWNLOAD: &str = "Open Microsoft page";
    const RESTART: &str = "Restart Croffle";
    const QUIT: &str = "Quit";

    let dialog = || {
        MessageDialog::new()
            .set_title("Croffle — WebView2")
            .set_level(MessageLevel::Error)
    };
    let mut choice = dialog()
        .set_description(
            "Croffle couldn’t open its window. It needs the Microsoft Edge WebView2 Runtime.\n\n\
             Install the Evergreen Runtime from Microsoft. If it’s already installed, repair it \
             in Windows Settings > Apps > Installed apps, then restart Croffle.",
        )
        .set_buttons(MessageButtons::YesNoCancelCustom(
            DOWNLOAD.into(),
            RESTART.into(),
            QUIT.into(),
        ))
        .show();
    if matches!(&choice, MessageDialogResult::Custom(button) if button == DOWNLOAD) {
        let message = match app.opener().open_url(MICROSOFT, None::<&str>) {
            Ok(()) => "Finish installing or repairing WebView2, then restart Croffle.".to_owned(),
            Err(_) => format!(
                "Couldn’t open the browser. Visit {MICROSOFT} to install the Evergreen Runtime, \
                 then restart Croffle."
            ),
        };
        choice = dialog()
            .set_description(message)
            .set_buttons(MessageButtons::OkCancelCustom(RESTART.into(), QUIT.into()))
            .show();
    }
    if matches!(choice, MessageDialogResult::Custom(button) if button == RESTART) {
        app.restart();
    }
    app.cleanup_before_exit();
    std::process::exit(1);
}
