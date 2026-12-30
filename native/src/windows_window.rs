//! The decorated Windows frame and its fallback when WebView2 cannot start.

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tauri::webview::Color;
use tauri::{AppHandle, Theme};
use tauri_plugin_opener::OpenerExt;

use crate::language::{korean, text};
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
    let download = text("Open Microsoft page", "Microsoft 페이지 열기");
    let restart = text("Restart Croffle", "Croffle 다시 시작");
    let quit = text("Quit", "종료");

    let dialog = || {
        MessageDialog::new()
            .set_title("Croffle — WebView2")
            .set_level(MessageLevel::Error)
    };
    let mut choice = dialog()
        .set_description(text(
            "Croffle couldn’t open its window. It needs the Microsoft Edge WebView2 Runtime.\n\n\
             Install the Evergreen Runtime from Microsoft. If it’s already installed, repair it \
             in Windows Settings > Apps > Installed apps, then restart Croffle.",
            "Croffle 창을 열지 못했어요. Microsoft Edge WebView2 Runtime이 필요해요.\n\n\
             Microsoft에서 Evergreen Runtime을 설치해 주세요. 이미 설치되어 있으면 Windows 설정 > \
             앱 > 설치된 앱에서 복구한 다음 Croffle을 다시 시작해 주세요.",
        ))
        .set_buttons(MessageButtons::YesNoCancelCustom(
            download.into(),
            restart.into(),
            quit.into(),
        ))
        .show();
    if matches!(&choice, MessageDialogResult::Custom(button) if button == download) {
        let message = match app.opener().open_url(MICROSOFT, None::<&str>) {
            Ok(()) => text(
                "Finish installing or repairing WebView2, then restart Croffle.",
                "WebView2 설치나 복구를 마친 다음 Croffle을 다시 시작해 주세요.",
            )
            .to_owned(),
            Err(_) if korean() => format!(
                "브라우저를 열지 못했어요. {MICROSOFT} 페이지에서 Evergreen Runtime을 설치한 \
                 다음 Croffle을 다시 시작해 주세요."
            ),
            Err(_) => format!(
                "Couldn’t open the browser. Visit {MICROSOFT} to install the Evergreen Runtime, \
                 then restart Croffle."
            ),
        };
        choice = dialog()
            .set_description(message)
            .set_buttons(MessageButtons::OkCancelCustom(restart.into(), quit.into()))
            .show();
    }
    if matches!(choice, MessageDialogResult::Custom(button) if button == restart) {
        app.restart();
    }
    app.cleanup_before_exit();
    std::process::exit(1);
}
