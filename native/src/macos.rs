//! AppKit, UserNotifications, and the checks of the system's permissions run
//! inside the signed application. Swift delivers each answer to a notification
//! action once; dropping a Rust action abandons its receiver.

mod bridge;

use std::time::Duration;

use tokio::sync::oneshot;

use crate::notifications::{
    Alert, Environment, Failure, Mac, Notifications, Open, Phone, Platform, PreviewKeyArgs,
    PushToken, Request, Response, credentials,
};
use crate::origin::EngineOrigin;
use bridge::ffi::{self, NotificationOperation as Operation, NotificationResult as Answer};

/// What the user allows this app, and the node that it runs, in System
/// Settings.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Permission {
    ScreenRecording,
    Accessibility,
}

impl Permission {
    /// Whether it is allowed. macOS asks the user only with `ask`.
    pub(crate) fn granted(self, ask: bool) -> bool {
        match self {
            Self::ScreenRecording => ffi::screen_recording(ask),
            Self::Accessibility => ffi::accessibility(ask),
        }
    }
}

/// The time since the last input, unless the screen is locked or macOS does
/// not say.
pub(crate) fn idle() -> Option<Duration> {
    Duration::try_from_secs_f64(ffi::seconds_since_input()?).ok()
}

pub(crate) struct MacPlugin;

impl MacPlugin {
    /// Called on the main thread before entering the AppKit event loop.
    pub(crate) fn install(
        app: &tauri::AppHandle,
        gateway: Option<EngineOrigin>,
    ) -> Notifications<Self> {
        // An ordinary bundle can have a gateway compiled in but no APNs
        // entitlement. Keep the existing local-only opt-in in that case.
        let push = ffi::install_notifications(bridge::MainWindow(app.clone()));
        Notifications::new(Self, gateway.filter(|_| push))
    }
}

async fn call(operation: Operation, payload: String) -> Result<(Answer, String), Failure> {
    let (sender, receiver) = oneshot::channel();
    ffi::notification_operation(
        operation,
        payload,
        Box::new(move |answer, value| {
            let _ = sender.send((answer, value));
        }),
    );
    match receiver.await {
        Ok((Answer::Denied, _)) => Err(Failure::Denied),
        Ok((Answer::Unavailable, _)) | Err(_) => Err(Failure::Unavailable),
        Ok(answer) => Ok(answer),
    }
}

async fn text(operation: Operation) -> Result<String, Failure> {
    match call(operation, String::new()).await? {
        (Answer::Text, text) => Ok(text),
        _ => Err(Failure::Unavailable),
    }
}

async fn perform(operation: Operation) -> Result<(), Failure> {
    match call(operation, String::new()).await? {
        (Answer::Done, _) => Ok(()),
        _ => Err(Failure::Unavailable),
    }
}

impl Mac for MacPlugin {
    async fn permission(&self, ask: bool) -> Result<(), Failure> {
        perform(Operation::Permission(ask)).await
    }

    async fn present(&self, alert: Alert) -> Result<(), Failure> {
        let json = serde_json::to_string(&alert).map_err(|_| Failure::Unavailable)?;
        match call(Operation::Present, json).await? {
            (Answer::Done, _) => Ok(()),
            _ => Err(Failure::Unavailable),
        }
    }
}

impl Phone for MacPlugin {
    async fn set_unread_count(&self, count: u32) -> Result<(), Failure> {
        perform(Operation::Unread(count)).await
    }

    async fn push_token(&self, ask: bool) -> Result<PushToken, Failure> {
        let (answer, token) = call(Operation::Token(ask), String::new()).await?;
        let environment = match answer {
            Answer::Sandbox => Environment::Sandbox,
            Answer::Production => Environment::Production,
            _ => return Err(Failure::Unavailable),
        };
        Ok(PushToken {
            token,
            environment,
            platform: Platform::Apns,
        })
    }

    async fn expect_proof(&self) -> Result<String, Failure> {
        text(Operation::ExpectProof).await
    }

    async fn proof(&self) -> Result<String, Failure> {
        text(Operation::Proof).await
    }

    async fn request(&self, request: Request) -> Result<Response, Failure> {
        let json = serde_json::to_string(&request).map_err(|_| Failure::Unavailable)?;
        match call(Operation::Gateway, json).await? {
            (Answer::Response(status), body) => Ok(Response { status, body }),
            _ => Err(Failure::Unavailable),
        }
    }

    async fn unregister(&self) {
        let _ = perform(Operation::Unregister).await;
    }

    async fn preview_key(&self, origin: &str, binding: &str) -> Result<Option<String>, Failure> {
        let args = PreviewKeyArgs { origin, binding };
        let json = serde_json::to_string(&args).map_err(|_| Failure::Unavailable)?;
        match call(Operation::PreviewKey, json).await? {
            (Answer::Text, key) => Ok(Some(key)),
            (Answer::Done, _) => Ok(None),
            _ => Err(Failure::Unavailable),
        }
    }

    async fn clear_preview(&self) -> Result<(), Failure> {
        perform(Operation::ClearPreview).await
    }

    async fn take_open(&self) -> Result<Option<Open>, Failure> {
        let json = text(Operation::TakeOpen).await?;
        serde_json::from_str(&json).map_err(|_| Failure::Unavailable)
    }

    fn stored(&self) -> Result<Option<String>, Failure> {
        credentials::stored()
    }

    fn store(&self, text: &str) -> Result<(), Failure> {
        credentials::store(text)
    }
}
