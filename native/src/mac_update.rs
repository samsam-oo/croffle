//! Manual updates of a directly distributed Mac bundle. Neither the launcher
//! nor the engine page gets the updater's commands, chooses a channel or sees
//! the system dialog's answer.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine as _};
use reqwest::{Client, StatusCode, redirect};
use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult};
use tauri::plugin::Plugin;
use tauri::{AppHandle, Manager as _};
use tauri_plugin_updater::UpdaterExt;
use url::Url;

use crate::desktop;

const CHECK_FAILED: &str = "Could not check for updates. Try again later.";
const INSTALL_FAILED: &str = "Could not download, verify or install the update. Try again later.";
const INSTALL: &str = "Install and Restart";

/// Only replace an actual bundle, never an App Store installation. For a bare
/// executable the updater would otherwise target its entire containing directory.
fn direct_bundle(executable: &Path) -> bool {
    let Some(contents) = executable.parent().and_then(Path::parent) else {
        return false;
    };
    executable
        .parent()
        .is_some_and(|dir| dir.ends_with("Contents/MacOS"))
        && contents
            .parent()
            .and_then(Path::extension)
            .is_some_and(|ext| ext == "app")
        && matches!(contents.join("_MASReceipt/receipt").try_exists(), Ok(false))
}

fn release_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

fn valid_key(key: &str) -> bool {
    BASE64_STANDARD.decode(key).is_ok_and(|decoded| {
        std::str::from_utf8(&decoded)
            .is_ok_and(|text| minisign_verify::PublicKey::decode(text).is_ok())
    })
}

/// Absent on builds without a release channel. No network at startup.
struct Channel {
    endpoint: Url,
    step: Mutex<Step>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Idle,
    Checking,
    Downloading,
    Installing,
    Leaving,
}

impl Channel {
    fn lock(&self) -> MutexGuard<'_, Step> {
        self.step.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn allows(&self, package: &Url) -> bool {
        release_url(package)
            && package.host() == self.endpoint.host()
            && package.port() == self.endpoint.port()
    }

    fn advance(&self, from: Step, to: Step) -> bool {
        let mut step = self.lock();
        if *step != from {
            return false;
        }
        *step = to;
        true
    }

    /// Quit can cancel a check or download, but must not interrupt a bundle
    /// replacement. Once quitting wins, even a completed download cannot install.
    fn leave(&self) -> bool {
        let mut step = self.lock();
        if *step == Step::Installing {
            return false;
        }
        *step = Step::Leaving;
        true
    }
}

pub(crate) fn configure(app: &AppHandle) {
    let (Some(endpoint), Some(key)) = (
        option_env!("CROFFLE_UPDATER_ENDPOINT"),
        option_env!("CROFFLE_UPDATER_PUBKEY"),
    ) else {
        return;
    };
    if !tauri::utils::platform::current_exe().is_ok_and(|exe| direct_bundle(&exe)) {
        return;
    }
    let key = key.trim();
    let Ok(endpoint) = Url::parse(endpoint) else {
        return;
    };
    if !release_url(&endpoint) || !valid_key(key) {
        return;
    }

    // Initialize just the Rust state used by UpdaterExt, without registering
    // the plugin's IPC handler. The manifest is NOT signed: require the
    // archive signature to bind the advertised version as well as the bytes.
    let config = serde_json::json!({
        "endpoints": [endpoint.as_str()],
        "pubkey": key,
        "requireSignedVersion": true,
    });
    let mut plugin = tauri_plugin_updater::Builder::new().build();
    if plugin.initialize(app, config).is_ok() {
        app.manage(Channel {
            endpoint,
            step: Mutex::new(Step::Idle),
        });
    }
}

pub(crate) fn step(app: &AppHandle) -> Option<Step> {
    let channel = app.try_state::<Channel>()?;
    Some(*channel.lock())
}

pub(crate) fn can_quit(app: &AppHandle) -> bool {
    app.try_state::<Channel>()
        .is_none_or(|channel| channel.leave())
}

pub(crate) fn check(app: &AppHandle) {
    let Some(channel) = app.try_state::<Channel>() else {
        return;
    };
    if !channel.advance(Step::Idle, Step::Checking) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        desktop::refresh_menu(&app);
        let channel = app.state::<Channel>();
        let result = run(&app, &channel).await;
        if let Ok(true) = result {
            // RunEvent::Exit stops the node as for Quit, preserving the
            // user's choice to start it again with the app.
            app.request_restart();
            return;
        }
        {
            let mut step = channel.lock();
            if *step == Step::Leaving {
                return;
            }
            *step = Step::Idle;
        }
        desktop::refresh_menu(&app);
        if let Err(message) = result {
            AsyncMessageDialog::new()
                .set_title("croffle Update")
                .set_description(message)
                .show()
                .await;
        }
    });
}

/// True only after a signed bundle was installed. No release notes or
/// server-provided error text is shown in a system dialog.
async fn run(app: &AppHandle, channel: &Channel) -> Result<bool, &'static str> {
    let updater = app
        .updater_builder()
        .version_comparator(|current, release| release.version.cmp_precedence(&current).is_gt())
        .build()
        .map_err(|_| CHECK_FAILED)?;
    let client = Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| CHECK_FAILED)?;
    let manifest = fetch(&client, channel.endpoint.clone(), 15, 128 * 1024)
        .await
        .ok_or(CHECK_FAILED)?;
    // Feed bounded bytes to Tauri's own platform and version selection.
    let release = serde_json::from_slice(&manifest).map_err(|_| CHECK_FAILED)?;
    let Some(update) = updater.restore_update(release).map_err(|_| CHECK_FAILED)? else {
        AsyncMessageDialog::new()
            .set_title("croffle is up to date")
            .set_description(format!("You have croffle {}.", app.package_info().version))
            .show()
            .await;
        return Ok(false);
    };
    if !channel.allows(&update.download_url)
        || update.version.len() > 128
        || update.signature.trim().is_empty()
    {
        return Err(CHECK_FAILED);
    }
    let answer = AsyncMessageDialog::new()
        .set_title(format!("Update croffle to {}?", update.version))
        .set_description(
            "croffle will download the update and restart. This interrupts work on this \
             computer’s node. A node set to start with the app will start again.",
        )
        .set_buttons(MessageButtons::OkCancelCustom(
            INSTALL.into(),
            "Cancel".into(),
        ))
        .show()
        .await;
    if !matches!(answer, MessageDialogResult::Custom(button) if button == INSTALL)
        || !channel.advance(Step::Checking, Step::Downloading)
    {
        return Ok(false);
    }
    desktop::refresh_menu(app);
    let package = fetch(&client, update.download_url.clone(), 300, 512 * 1024 * 1024)
        .await
        .ok_or(INSTALL_FAILED)?;
    if !channel.advance(Step::Downloading, Step::Installing) {
        return Ok(false);
    }
    desktop::refresh_menu(app);
    // Update::install verifies the signature and signed version before
    // unpacking. It may need the main thread for macOS authorization.
    tauri::async_runtime::spawn_blocking(move || update.install(package))
        .await
        .map_err(|_| INSTALL_FAILED)?
        .map_err(|_| INSTALL_FAILED)?;
    Ok(true)
}

/// The updater's built-in requests buffer arbitrary lengths. Bound both
/// responses before parsing the static feed or verifying the package.
async fn fetch(client: &Client, url: Url, seconds: u64, limit: usize) -> Option<Vec<u8>> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(seconds))
        .send()
        .await
        .ok()?;
    if response.status() != StatusCode::OK
        || response.content_length().is_some_and(|n| n > limit as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > limit {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(step: Step) -> Channel {
        Channel {
            endpoint: Url::parse("https://releases.example.com/latest.json").expect("feed"),
            step: Mutex::new(step),
        }
    }

    #[test]
    fn never_replace_a_store_app_or_a_directory_of_unbundled_programs() {
        let dir = tempfile::tempdir().expect("directory");
        let contents = dir.path().join("croffle.app/Contents");
        let receipt = contents.join("_MASReceipt");
        std::fs::create_dir_all(&receipt).expect("receipt directory");
        let exe = contents.join("MacOS/croffle");
        assert!(direct_bundle(&exe));
        std::fs::write(receipt.join("receipt"), []).expect("receipt");
        assert!(!direct_bundle(&exe));
        for path in [
            "/target/release/croffle",
            "/tmp/Contents/MacOS/croffle",
            "/tmp/croffle.app/Contents/MacOS/tools/croffle",
            "/tmp/croffle.app/Contents/Other/croffle",
        ] {
            assert!(!direct_bundle(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn the_feed_cannot_move_the_download_to_another_origin_or_add_credentials() {
        let channel = channel(Step::Idle);
        for url in [
            "http://releases.example.com/app",
            "https://other.example.com/app",
            "https://releases.example.com:444/app",
            "https://user@releases.example.com/app",
            "https://releases.example.com/app#fragment",
            "file:///app",
        ] {
            assert!(!channel.allows(&Url::parse(url).expect("url")), "{url}");
        }
        let same =
            Url::parse("https://releases.example.com:443/v1/croffle.app.tar.gz").expect("url");
        assert!(channel.allows(&same));
    }

    #[test]
    fn an_empty_or_malformed_signing_key_does_not_enable_updates() {
        assert!(!valid_key(""));
        assert!(!valid_key("not base64"));
        assert!(!valid_key(&BASE64_STANDARD.encode("not a public key")));
    }

    #[test]
    fn only_one_check_and_quit_before_replacement_cancels_it() {
        let channel = channel(Step::Idle);
        assert!(channel.advance(Step::Idle, Step::Checking));
        assert!(!channel.advance(Step::Idle, Step::Checking));
        assert!(channel.advance(Step::Checking, Step::Downloading));
        assert!(channel.leave());
        assert!(!channel.advance(Step::Downloading, Step::Installing));
    }

    #[test]
    fn quit_cannot_interrupt_the_replacement() {
        let channel = channel(Step::Downloading);
        assert!(channel.advance(Step::Downloading, Step::Installing));
        assert!(!channel.leave());
        assert!(!channel.advance(Step::Idle, Step::Checking));
    }
}
