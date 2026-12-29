//! Private, in-process calls only. The Tauri page never sees this interface.

use tauri::{AppHandle, Manager};

/// Lives with the system delegate. No tap data is inserted into script.
pub(super) struct MainWindow(pub(super) AppHandle);

impl MainWindow {
    /// After a tap: brings the window to the front for the chat to open.
    fn wake(&self) {
        crate::desktop::show(&self.0);
        self.signal();
    }

    /// Lets the page take what is pending. On its own after a response typed
    /// in a notification, which leaves the user in the app they are in.
    fn signal(&self) {
        if let Some(main) = self.0.get_webview_window(crate::MAIN) {
            let _ = main.eval("window.dispatchEvent(new Event('croffle-notification-open'))");
        }
    }
}

#[swift_bridge::bridge]
pub mod ffi {
    enum NotificationOperation {
        Permission(bool),
        Unread(u32),
        Token(bool),
        ExpectProof,
        Proof,
        Gateway,
        Unregister,
        PreviewKey,
        ClearPreview,
        TakeOpen,
        Present,
    }

    enum NotificationResult {
        Done,
        Denied,
        Unavailable,
        Sandbox,
        Production,
        Text,
        Response(u16),
    }

    extern "Rust" {
        type MainWindow;
        fn wake(&self);
        fn signal(&self);
    }

    extern "Swift" {
        fn install_notifications(window: MainWindow) -> bool;
        fn notification_operation(
            operation: NotificationOperation,
            payload: String,
            complete: Box<dyn FnOnce(NotificationResult, String)>,
        );
        fn screen_recording(ask: bool) -> bool;
        fn accessibility(ask: bool) -> bool;
        fn seconds_since_input() -> Option<f64>;
    }
}
