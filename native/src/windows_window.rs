//! The decorated Windows frame and its fallback when WebView2 cannot start.

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tauri::webview::Color;
use tauri::{AppHandle, Theme};
use tauri_plugin_opener::OpenerExt;

use crate::surroundings;

/// The system choice matters here only before there is a window to ask.
/// Once created, Tauri tracks Windows app mode (including contrast themes)
/// and passes the resolved theme on to WebView2.
pub(super) fn background(theme: Option<Theme>) -> Color {
    surroundings::background(theme.unwrap_or_else(|| {
        let dark = winreg::HKCU
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
            .is_ok_and(|light| light == 0);
        if dark { Theme::Dark } else { Theme::Light }
    }))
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
