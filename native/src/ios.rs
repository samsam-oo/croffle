//! The Swift plugin in `ios/`, which does through UIKit and the system's
//! notifications what neither the page nor Tauri can.
//!
//! Only the shell's own commands call it. The plugin has no permissions, so
//! Tauri refuses a call that the page makes to it directly.

use std::collections::HashMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use tauri::plugin::mobile::PluginInvokeError;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Wry};

use crate::links::{Kind, Link};
use crate::notifications::{
    Environment, Failure, Open, Phone, Platform, PreviewKeyArgs, PushToken, Request, Response,
    credentials,
};

tauri::ios_plugin_binding!(init_plugin_croffle_ios);

/// The haptics the plugin plays.
pub const HAPTICS: [&str; 4] = ["selection", "lift", "impact", "success"];

/// The running Swift plugin, kept as managed state.
#[derive(Clone)]
pub struct IosPlugin(PluginHandle<Wry>);

/// Registers the Swift plugin and manages [`IosPlugin`].
pub fn init() -> TauriPlugin<Wry> {
    Builder::new("croffle-ios")
        .setup(|app, api| {
            app.manage(IosPlugin(api.register_ios_plugin(init_plugin_croffle_ios)?));
            Ok(())
        })
        .build()
}

// The async calls hold no thread while UIKit works on the main thread.
impl IosPlugin {
    /// Offers the App Store listing chosen at build time, never by the engine.
    pub async fn offer_update(&self) {
        let Some(id) = option_env!("CROFFLE_APP_STORE_ID") else {
            return;
        };
        if !id.bytes().all(|byte| byte.is_ascii_digit()) || !id.bytes().any(|byte| byte != b'0') {
            return;
        }
        let _: Result<(), PluginInvokeError> = self
            .0
            .run_mobile_plugin_async("offerUpdate", HashMap::from([("id", id)]))
            .await;
    }

    /// Pins the native side to the light or dark theme; `None` has it follow
    /// the system.
    pub async fn set_theme(&self, dark: Option<bool>) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin_async("setTheme", HashMap::from([("dark", dark)]))
            .await
    }

    /// Plays `kind`, one of [`HAPTICS`]. Fails when the plugin did not hand
    /// it to UIKit: the app is not in front, or another one just played.
    pub async fn haptic(&self, kind: &str) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin_async("haptic", HashMap::from([("kind", kind)]))
            .await
    }

    /// Opens `link`: a web page in the system's Safari view over the app, and
    /// anything else in its app, for [`Kind::App`] once the user agreed to a
    /// question that this does not wait for.
    pub(crate) async fn open_link(&self, link: &Link) {
        let kind = match link.kind {
            Kind::Web => "web",
            Kind::Direct => "direct",
            Kind::App => "app",
        };
        let args = HashMap::from([("kind", kind), ("url", link.url.as_str())]);
        let _: Result<(), PluginInvokeError> =
            self.0.run_mobile_plugin_async("openLink", args).await;
    }

    /// Calls a command without arguments whose failures have no details.
    async fn ask<T: DeserializeOwned>(&self, command: &str) -> Result<T, Failure> {
        self.0
            .run_mobile_plugin_async(command, ())
            .await
            .map_err(|_| Failure::Unavailable)
    }
}

/// Both are absent without permission.
#[derive(Deserialize)]
struct PushAnswer {
    token: Option<String>,
    environment: Option<Environment>,
}

#[derive(Deserialize)]
struct NonceAnswer {
    nonce: String,
}

#[derive(Deserialize)]
struct ProofAnswer {
    proof: String,
}

#[derive(Deserialize)]
struct KeyAnswer {
    key: Option<String>,
}

#[derive(Deserialize)]
struct OpenAnswer {
    target: Option<Open>,
}

impl Phone for IosPlugin {
    async fn set_unread_count(&self, count: u32) -> Result<(), Failure> {
        self.0
            .run_mobile_plugin_async("setUnreadCount", HashMap::from([("count", count)]))
            .await
            .map_err(|_| Failure::Unavailable)
    }

    async fn push_token(&self, ask: bool) -> Result<PushToken, Failure> {
        let answer: PushAnswer = self
            .0
            .run_mobile_plugin_async("pushToken", HashMap::from([("ask", ask)]))
            .await
            .map_err(|_| Failure::Unavailable)?;
        match (answer.token, answer.environment) {
            (Some(token), Some(environment)) => Ok(PushToken {
                token,
                environment,
                platform: Platform::Apns,
            }),
            _ => Err(Failure::Denied),
        }
    }

    async fn expect_proof(&self) -> Result<String, Failure> {
        let answer: NonceAnswer = self.ask("expectProof").await?;
        Ok(answer.nonce)
    }

    async fn proof(&self) -> Result<String, Failure> {
        let answer: ProofAnswer = self.ask("proof").await?;
        Ok(answer.proof)
    }

    async fn request(&self, request: Request) -> Result<Response, Failure> {
        self.0
            .run_mobile_plugin_async("gatewayRequest", request)
            .await
            .map_err(|_| Failure::Unavailable)
    }

    async fn unregister(&self) {
        // It has no failure of its own.
        let _: Result<(), Failure> = self.ask("unregisterPush").await;
    }

    async fn preview_key(&self, origin: &str, binding: &str) -> Result<Option<String>, Failure> {
        let answer: KeyAnswer = self
            .0
            .run_mobile_plugin_async("previewKey", PreviewKeyArgs { origin, binding })
            .await
            .map_err(|_| Failure::Unavailable)?;
        Ok(answer.key)
    }

    async fn clear_preview(&self) -> Result<(), Failure> {
        self.ask("clearPreview").await
    }

    async fn take_open(&self) -> Result<Option<Open>, Failure> {
        let answer: OpenAnswer = self.ask("takeOpen").await?;
        Ok(answer.target)
    }

    fn stored(&self) -> Result<Option<String>, Failure> {
        credentials::stored()
    }

    fn store(&self, text: &str) -> Result<(), Failure> {
        credentials::store(text)
    }
}
