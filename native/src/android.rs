//! Rust is the only caller of the Kotlin plugin. Page commands must pass the
//! engine and main-window checks. The app update check is native only.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Wry};

use crate::keystore::KeyError;
use crate::notifications::{
    Failure, Open, Phone, PreviewKeyArgs, PushToken, Request, Response, Target, http,
};

const REGISTRATION: &str = "notifications";

// A document-start script may run before Chromium has created the root.
// Set the markers as soon as it exists, before the engine's modules run.
pub(crate) const MARKER: &str = r#"(() => {
  if (window !== window.top) return;
  const mark = () => {
    document.documentElement.dataset.croffleAndroid = 'true';
    document.documentElement.dataset.croffleMcp = 'true';
  };
  if (document.documentElement) return mark();
  const observer = new MutationObserver(() => {
    if (!document.documentElement) return;
    observer.disconnect();
    mark();
  });
  observer.observe(document, {childList: true});
})();"#;

#[derive(Clone)]
pub(crate) struct AndroidPlugin(PluginHandle<Wry>);

pub(crate) fn init() -> TauriPlugin<Wry> {
    Builder::new("croffle-android")
        // Never let an unhandled page invocation fall through to Kotlin,
        // even if a future capability accidentally grants plugin access.
        .invoke_handler(|invoke| {
            invoke.resolver.reject(crate::FORBIDDEN);
            true
        })
        .setup(|app, api| {
            let plugin = api.register_android_plugin("app.croffle.client", "CrofflePlugin")?;
            app.manage(AndroidPlugin(plugin));
            Ok(())
        })
        .build()
}

/// reqwest's default verifier on Android requires a separate Java component.
/// Use rustls's public Web PKI roots and normal hostname verification instead.
pub(crate) fn http_client() -> reqwest::ClientBuilder {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let tls = rustls::ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .expect("aws-lc supports TLS 1.2 and 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .https_only(true)
}

impl AndroidPlugin {
    pub(crate) async fn offer_update(&self) {
        let _ = self.call::<()>("offerUpdate", json!({})).await;
    }

    // Device-key commands call these inside spawn_blocking. For notification
    // records the read/commit must not be interrupted by cancellation; let
    // Tokio hand other work off while this worker waits for the UI bridge.
    pub(crate) fn read_secret(&self, name: &str) -> Result<Option<String>, KeyError> {
        #[derive(Deserialize)]
        struct Read {
            // A missing field is a broken store, not an empty one.
            #[serde(deserialize_with = "Option::deserialize")]
            value: Option<String>,
        }
        tokio::task::block_in_place(|| {
            self.0
                .run_mobile_plugin::<Read>("readSecret", json!({ "name": name }))
                .map(|answer| answer.value)
                .map_err(|_| KeyError::Unavailable)
        })
    }

    pub(crate) fn write_secret(&self, name: &str, value: Option<&str>) -> Result<(), KeyError> {
        #[derive(Serialize)]
        struct Write<'a> {
            name: &'a str,
            value: Option<&'a str>,
        }
        tokio::task::block_in_place(|| {
            self.0
                .run_mobile_plugin("writeSecret", Write { name, value })
                .map_err(|_| KeyError::Unavailable)
        })
    }

    async fn call<T: DeserializeOwned>(
        &self,
        command: &str,
        args: impl Serialize,
    ) -> Result<T, Failure> {
        self.0
            .run_mobile_plugin_async(command, args)
            .await
            .map_err(|_| Failure::Unavailable)
    }
}

impl Phone for AndroidPlugin {
    async fn set_unread_count(&self, count: u32) -> Result<(), Failure> {
        self.call("setUnreadCount", json!({ "count": count })).await
    }

    async fn push_token(&self, ask: bool) -> Result<PushToken, Failure> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(deserialize_with = "Option::deserialize")]
            token: Option<String>,
        }
        let answer: Answer = self.call("pushToken", json!({ "ask": ask })).await?;
        PushToken::fcm(answer.token.ok_or(Failure::Denied)?)
    }

    async fn expect_proof(&self) -> Result<String, Failure> {
        #[derive(Deserialize)]
        struct Answer {
            nonce: String,
        }
        let answer: Answer = self.call("expectProof", json!({})).await?;
        Ok(answer.nonce)
    }

    async fn proof(&self) -> Result<String, Failure> {
        #[derive(Deserialize)]
        struct Answer {
            proof: String,
        }
        let answer: Answer = self.call("proof", json!({})).await?;
        Ok(answer.proof)
    }

    async fn request(&self, request: Request) -> Result<Response, Failure> {
        static CLIENT: std::sync::LazyLock<Result<reqwest::Client, Failure>> =
            std::sync::LazyLock::new(|| http::client(http_client()));
        http::send(CLIENT.as_ref().map_err(|_| Failure::Unavailable)?, request).await
    }

    async fn unregister(&self) {
        let _ = self.call::<()>("unregisterPush", json!({})).await;
    }

    async fn preview_key(&self, origin: &str, binding: &str) -> Result<Option<String>, Failure> {
        #[derive(Deserialize)]
        struct Answer {
            key: Option<String>,
        }
        let answer: Answer = self
            .call("previewKey", PreviewKeyArgs { origin, binding })
            .await?;
        Ok(answer.key)
    }

    async fn clear_preview(&self) -> Result<(), Failure> {
        self.call("clearPreview", json!({})).await
    }

    async fn take_open(&self) -> Result<Option<Open>, Failure> {
        #[derive(Deserialize)]
        struct Answer {
            target: Option<Target>,
        }
        let answer: Answer = self.call("takeOpen", json!({})).await?;
        Ok(answer.target.map(|target| Open {
            target,
            response: None,
        }))
    }

    fn stored(&self) -> Result<Option<String>, Failure> {
        self.read_secret(REGISTRATION)
            .map_err(|_| Failure::Unavailable)
    }

    fn store(&self, text: &str) -> Result<(), Failure> {
        self.write_secret(REGISTRATION, Some(text))
            .map_err(|_| Failure::Unavailable)
    }
}
