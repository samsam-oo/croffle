//! Signed updates for direct Mac bundles and Windows NSIS installations.
//! Windows checks once on launch; either platform can check from the menu.
//! Neither the launcher nor the engine page gets the updater's commands,
//! chooses a channel or sees the system dialog's answer.

#[cfg(any(not(windows), test))]
use std::path::Path;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::prelude::{BASE64_STANDARD, Engine as _};
use reqwest::{Client, StatusCode, redirect};
use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult};
use tauri::plugin::Plugin;
use tauri::{AppHandle, Manager as _};
use tauri_plugin_updater::UpdaterExt;
use url::Url;

use crate::desktop;
use crate::language::{korean, text};

enum Failure {
    Check,
    Install,
}

impl Failure {
    fn message(self, manual: bool) -> Option<&'static str> {
        match self {
            Self::Check if !manual => None,
            Self::Check => Some(text(
                "Could not check for updates. Try again later.",
                "업데이트를 확인하지 못했어요. 나중에 다시 시도해 주세요.",
            )),
            Self::Install => Some(text(
                "Could not download, verify or install the update. Try again later.",
                "업데이트를 다운로드하거나 검증하거나 설치하지 못했어요. 나중에 다시 시도해 \
                 주세요.",
            )),
        }
    }
}

/// Only replace an actual bundle, never an App Store installation. For a bare
/// executable the updater would otherwise target its entire containing directory.
#[cfg(any(not(windows), test))]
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

fn simple_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

const ASSET_HOST: &str = "release-assets.githubusercontent.com";

fn github_path(url: &Url) -> Option<&str> {
    (release_url(url)
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.query().is_none())
    .then(|| url.path())
}

fn tagged_asset<'a>(repository: &str, url: &'a Url) -> Option<(&'a str, &'a str)> {
    let (tag, name) = github_path(url)?
        .strip_prefix(repository)?
        .strip_prefix("/releases/download/")?
        .split_once('/')?;
    (simple_name(tag) && simple_name(name)).then_some((tag, name))
}

fn signed_asset(url: &Url) -> bool {
    release_url(url)
        && url.host_str() == Some(ASSET_HOST)
        && url.port().is_none()
        && url
            .path()
            .strip_prefix("/github-production-release-asset/")
            .is_some_and(|path| path.split('/').all(simple_name))
        && url.query().is_some_and(|query| {
            query.split('&').any(|param| {
                param
                    .strip_prefix("sig=")
                    .is_some_and(|sig| !sig.is_empty())
            })
        })
}

/// Only GitHub can hand off a release asset to its CDN. Each transition
/// consumes a hop; neither the manifest nor the CDN can choose a new origin.
#[derive(Clone, Copy)]
enum Redirects<'a> {
    Latest { repository: &'a str, name: &'a str },
    Asset,
    None,
}

impl<'a> Redirects<'a> {
    fn feed(endpoint: &'a Url) -> Option<Self> {
        match endpoint.host_str()? {
            "github.com" => {
                let (repository, name) =
                    github_path(endpoint)?.split_once("/releases/latest/download/")?;
                let (owner, repo) = repository.strip_prefix('/')?.split_once('/')?;
                (simple_name(owner) && simple_name(repo) && simple_name(name))
                    .then_some(Self::Latest { repository, name })
            }
            ASSET_HOST => None,
            _ => release_url(endpoint).then_some(Self::None),
        }
    }

    fn follow(self, target: &Url) -> Option<Self> {
        match self {
            Self::Latest { repository, name }
                if tagged_asset(repository, target).is_some_and(|(_, asset)| asset == name) =>
            {
                Some(Self::Asset)
            }
            Self::Latest { .. } | Self::Asset if signed_asset(target) => Some(Self::None),
            _ => None,
        }
    }
}

fn valid_key(key: &str) -> bool {
    BASE64_STANDARD.decode(key).is_ok_and(|decoded| {
        std::str::from_utf8(&decoded)
            .is_ok_and(|text| minisign_verify::PublicKey::decode(text).is_ok())
    })
}

/// Tauri can also launch MSI packages. Accept only our x64 setup executable,
/// with the filename and version in the *signed* part of the CLI signature.
/// This is a format check only; install verifies the signature on the bytes
/// and this comment before the Windows exit hook runs.
#[cfg(any(windows, test))]
fn nsis_asset(url: &Url, version: &str, comment: &str) -> bool {
    let Some(name) = url.path_segments().and_then(|mut path| path.next_back()) else {
        return false;
    };
    let mut fields = comment.split('\t');
    fields.next().is_some_and(|s| s.starts_with("timestamp:"))
        && !version.contains(['-', '+'])
        && name
            .strip_prefix("croffle_")
            .and_then(|s| s.strip_suffix("_x64-setup.exe"))
            == Some(version)
        && fields.next().and_then(|s| s.strip_prefix("file:")) == Some(name)
        && fields.next().and_then(|s| s.strip_prefix("version:")) == Some(version)
        && fields.next().is_none()
}

#[cfg(windows)]
fn nsis_update(update: &tauri_plugin_updater::Update) -> bool {
    BASE64_STANDARD
        .decode(&update.signature)
        .is_ok_and(|bytes| {
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| minisign_verify::Signature::decode(text).ok())
                .is_some_and(|sig| {
                    nsis_asset(&update.download_url, &update.version, sig.trusted_comment())
                })
        })
}

/// Absent on builds without a release channel.
struct Channel {
    endpoint: Url,
    step: Mutex<Step>,
    #[cfg(windows)]
    cleaned_up: AtomicBool,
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
    fn new(endpoint: Url) -> Self {
        Self {
            endpoint,
            step: Mutex::new(Step::Idle),
            #[cfg(windows)]
            cleaned_up: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Step> {
        self.step.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn package(&self, package: &Url, version: &str) -> Option<Redirects<'_>> {
        match Redirects::feed(&self.endpoint)? {
            Redirects::Latest { repository, .. } => {
                let (tag, _) = tagged_asset(repository, package)?;
                (tag.strip_prefix('v') == Some(version)).then_some(Redirects::Asset)
            }
            Redirects::None => (release_url(package)
                && package.host() == self.endpoint.host()
                && package.port() == self.endpoint.port())
            .then_some(Redirects::None),
            Redirects::Asset => None,
        }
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
    // Tauri stamps the binary at bundle time. Do not switch MSI installs
    // over to NSIS, or offer a setup program from a development build.
    #[cfg(windows)]
    if !cfg!(target_arch = "x86_64")
        || tauri::utils::platform::bundle_type() != Some(tauri::utils::config::BundleType::Nsis)
    {
        return;
    }
    #[cfg(not(windows))]
    if !tauri::utils::platform::current_exe().is_ok_and(|exe| direct_bundle(&exe)) {
        return;
    }
    let key = key.trim();
    let Ok(endpoint) = Url::parse(endpoint) else {
        return;
    };
    if Redirects::feed(&endpoint).is_none() || !valid_key(key) {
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
        app.manage(Channel::new(endpoint));
        #[cfg(windows)]
        start_check(app, false);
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
    start_check(app, true);
}

fn start_check(app: &AppHandle, manual: bool) {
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
        let result = run(&app, &channel, manual).await;
        #[cfg(windows)]
        if channel.cleaned_up.load(Ordering::Relaxed) {
            // Successful NSIS handoff never returns. If Windows refused to
            // start setup the tray and window have already been torn down.
            notice(
                text("Croffle Update", "Croffle 업데이트"),
                text(
                    "Windows could not start setup. Croffle will reopen without updating.",
                    "Windows에서 설치 프로그램을 시작하지 못했어요. 업데이트하지 않고 Croffle을 \
                     다시 열어요.",
                ),
            )
            .await;
            app.request_restart();
            return;
        }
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
        if let Err(error) = result
            && let Some(message) = error.message(manual)
        {
            notice(text("Croffle Update", "Croffle 업데이트"), message).await;
        }
    });
}

/// Says something with one button, whose name rfd itself has only in English
/// on a Mac.
async fn notice(title: &str, message: &str) {
    AsyncMessageDialog::new()
        .set_title(title)
        .set_description(message)
        .set_buttons(MessageButtons::OkCustom(text("OK", "확인").into()))
        .show()
        .await;
}

/// True only after a signed bundle was installed. No release notes or
/// server-provided error text is shown in a system dialog.
async fn run(app: &AppHandle, channel: &Channel, manual: bool) -> Result<bool, Failure> {
    let builder = app
        .updater_builder()
        .version_comparator(|current, release| release.version.cmp_precedence(&current).is_gt());
    #[cfg(windows)]
    let builder = {
        let app = app.clone();
        // The plugin exits the process directly, bypassing RunEvent::Exit.
        // Replacing its default hook also makes us responsible for cleanup.
        builder
            .target("windows-x86_64-nsis")
            .on_before_exit(move || {
                app.state::<Channel>()
                    .cleaned_up
                    .store(true, Ordering::Relaxed);
                crate::windows_alerts::reset(&app);
                desktop::shutdown(&app);
                // This hook runs on the blocking installer worker. Preserve
                // a pending Stop just as Quit does before the app relaunches.
                tauri::async_runtime::block_on(desktop::saved_stops(&app));
                app.cleanup_before_exit();
            })
    };
    let updater = builder.build().map_err(|_| Failure::Check)?;
    let client = Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| Failure::Check)?;
    let feed = Redirects::feed(&channel.endpoint).ok_or(Failure::Check)?;
    let manifest = fetch(&client, channel.endpoint.clone(), feed, 15, 128 * 1024)
        .await
        .ok_or(Failure::Check)?;
    if *channel.lock() != Step::Checking {
        return Ok(false);
    }
    // Feed bounded bytes to Tauri's own platform and version selection.
    let release = serde_json::from_slice(&manifest).map_err(|_| Failure::Check)?;
    let Some(update) = updater
        .restore_update(release)
        .map_err(|_| Failure::Check)?
    else {
        if manual {
            let version = &app.package_info().version;
            let message = if korean() {
                format!("Croffle {version} 버전을 쓰고 있어요.")
            } else {
                format!("You have Croffle {version}.")
            };
            notice(
                text("Croffle is up to date", "Croffle이 최신 버전이에요"),
                &message,
            )
            .await;
        }
        return Ok(false);
    };
    let redirects = channel
        .package(&update.download_url, &update.version)
        .ok_or(Failure::Check)?;
    if update.version.len() > 128 || update.signature.trim().is_empty() {
        return Err(Failure::Check);
    }
    #[cfg(windows)]
    if !nsis_update(&update) {
        return Err(Failure::Check);
    }
    // On Windows the first custom button is the default. An unexpected
    // prompt at launch must not treat Enter as permission to install.
    let install = text("Install and Restart", "설치하고 다시 시작");
    let buttons = if cfg!(windows) {
        MessageButtons::OkCancelCustom(text("Not Now", "나중에").into(), install.into())
    } else {
        MessageButtons::OkCancelCustom(install.into(), text("Cancel", "취소").into())
    };
    let title = if korean() {
        format!("Croffle 앱을 {} 버전으로 업데이트할까요?", update.version)
    } else {
        format!("Update Croffle to {}?", update.version)
    };
    let answer = AsyncMessageDialog::new()
        .set_title(title)
        .set_description(text(
            "Croffle will download the update and restart. This interrupts work on this \
             computer’s node. A node set to start with the app will start again.",
            "업데이트를 다운로드한 다음 Croffle을 다시 시작해요. 이 컴퓨터의 노드에서 진행 중인 \
             작업은 중단돼요. 앱과 함께 시작하도록 설정한 노드는 다시 시작돼요.",
        ))
        .set_buttons(buttons)
        .show()
        .await;
    if !matches!(answer, MessageDialogResult::Custom(button) if button == install)
        || !channel.advance(Step::Checking, Step::Downloading)
    {
        return Ok(false);
    }
    desktop::refresh_menu(app);
    let package = fetch(
        &client,
        update.download_url.clone(),
        redirects,
        300,
        512 * 1024 * 1024,
    )
    .await
    .ok_or(Failure::Install)?;
    #[cfg(windows)]
    if !package.starts_with(b"MZ") {
        return Err(Failure::Install);
    }
    if !channel.advance(Step::Downloading, Step::Installing) {
        return Ok(false);
    }
    desktop::refresh_menu(app);
    // Update::install verifies the signature and signed version before
    // unpacking. It may need the main thread for macOS authorization.
    tauri::async_runtime::spawn_blocking(move || update.install(package))
        .await
        .map_err(|_| Failure::Install)?
        .map_err(|_| Failure::Install)?;
    Ok(true)
}

/// The updater's built-in requests buffer arbitrary lengths. Bound both
/// responses before parsing the static feed or verifying the package.
async fn fetch(
    client: &Client,
    mut url: Url,
    mut redirects: Redirects<'_>,
    seconds: u64,
    limit: usize,
) -> Option<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut response = loop {
        let response = client
            .get(url)
            .timeout(deadline.checked_duration_since(Instant::now())?)
            .send()
            .await
            .ok()?;
        match response.status() {
            StatusCode::OK => break response,
            StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT => {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)?
                    .to_str()
                    .ok()?;
                url = Url::parse(location).ok()?;
                if url.as_str() != location {
                    return None;
                }
                redirects = redirects.follow(&url)?;
            }
            _ => return None,
        }
    };
    if response.content_length().is_some_and(|n| n > limit as u64) {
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
        let channel = Channel::new(url("https://releases.example.com/latest.json"));
        *channel.lock() = step;
        channel
    }

    #[test]
    fn silent_startup_check_still_reports_failures_after_consent() {
        assert!(Failure::Check.message(false).is_none());
        assert!(Failure::Check.message(true).is_some());
        assert!(Failure::Install.message(false).is_some());
    }

    #[test]
    fn the_windows_setup_name_and_version_must_match_the_signed_fields() {
        let name = "croffle_1.2.3_x64-setup.exe";
        let setup = url(&format!("https://releases.example.com/{name}"));
        let comment = format!("timestamp:1\tfile:{name}\tversion:1.2.3");
        assert!(nsis_asset(&setup, "1.2.3", &comment));
        for other in [
            "croffle_1.2.3_x64.msi",
            "croffle_1.2.3_arm64-setup.exe",
            "croffle_1.2.2_x64-setup.exe",
            "croffle_1.2.3_x64-setup.exe.zip",
        ] {
            let renamed = url(&format!("https://releases.example.com/{other}"));
            assert!(!nsis_asset(
                &renamed,
                "1.2.3",
                &comment.replace(name, other)
            ));
            assert!(!nsis_asset(&setup, "1.2.3", &comment.replace(name, other)));
        }
        for malformed in [
            format!("timestamp:1\tfile:{name}"),
            format!("timestamp:1\tfile:{name}\tversion:1.2.2"),
            format!("{comment}\tversion:1.2.2"),
        ] {
            assert!(!nsis_asset(&setup, "1.2.3", &malformed));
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
            assert!(
                channel
                    .package(&Url::parse(url).expect("url"), "1.0.0")
                    .is_none(),
                "{url}"
            );
        }
        let same =
            Url::parse("https://releases.example.com:443/v1/croffle.app.tar.gz").expect("url");
        let package = channel.package(&same, "1.0.0").expect("same origin");
        let feed = Redirects::feed(&channel.endpoint).expect("custom feed");
        for redirects in [feed, package] {
            assert!(redirects.follow(&same).is_none());
            assert!(redirects.follow(&url(CDN)).is_none());
        }
    }

    const FEED: &str = "https://github.com/example/fork/releases/latest/download/latest.json";
    const TAGGED: &str = "https://github.com/example/fork/releases/download/v1.2.3/latest.json";
    const CDN: &str = "https://release-assets.githubusercontent.com/github-production-release-asset/123/abc-456?sp=r&sig=example%2Bvalue%3D";

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test URL")
    }

    #[test]
    fn github_packages_are_tagged_assets_of_the_configured_repository() {
        let mut channel = channel(Step::Idle);
        channel.endpoint = url(FEED);
        let archive = url(
            "https://github.com/example/fork/releases/download/v1.2.3/croffle-arm64.app.tar.gz",
        );
        let package = channel.package(&archive, "1.2.3").expect("release archive");
        assert!(package.follow(&url(TAGGED)).is_none());
        let final_hop = package.follow(&url(CDN)).expect("asset download");
        assert!(final_hop.follow(&url(CDN)).is_none());
        assert!(channel.package(&archive, "1.2.4").is_none());

        for rejected in [
            FEED,
            CDN,
            "https://github.com/other/fork/releases/download/v1.2.3/app",
            "https://github.com/example/forked/releases/download/v1.2.3/app",
            "https://github.com/example/fork/releases/download/1.2.3/app",
            "https://github.com/example/fork/releases/download/v1.2.3/path/app",
            "https://github.com/example/fork/releases/download/v1.2.3/path%2Fapp",
            "https://github.com/example/fork/releases/download/v1.2.3/app?next=other",
            "https://github.com/example/fork/releases/download/v1.2.3/app#fragment",
            "https://user@github.com/example/fork/releases/download/v1.2.3/app",
            "https://github.com:444/example/fork/releases/download/v1.2.3/app",
            "http://github.com/example/fork/releases/download/v1.2.3/app",
        ] {
            assert!(
                channel.package(&url(rejected), "1.2.3").is_none(),
                "{rejected}"
            );
        }
    }

    #[test]
    fn only_the_same_feed_asset_may_intervene_before_the_final_signed_download() {
        let endpoint = url(FEED);
        let feed = Redirects::feed(&endpoint).expect("latest release");
        let tagged = feed.follow(&url(TAGGED)).expect("tagged release");
        for rejected in [
            FEED,
            "https://github.com/example/other/releases/download/v1.2.3/latest.json",
            "https://github.com/example/fork/releases/download/v1.2.3/other.json",
            "https://github.com/example/fork/releases/download/a%2Fb/latest.json",
            "https://github.com/example/fork/releases/download/v1.2.3/latest.json?other",
        ] {
            assert!(feed.follow(&url(rejected)).is_none(), "{rejected}");
        }
        assert!(tagged.follow(&url(TAGGED)).is_none());
        for redirects in [feed, tagged] {
            let last = redirects.follow(&url(CDN)).expect("final download");
            assert!(last.follow(&url(CDN)).is_none());
            assert!(last.follow(&url(TAGGED)).is_none());
            for rejected in [
                "https://release-assets.githubusercontent.com.example.com/github-production-release-asset/a?sig=x",
                "http://release-assets.githubusercontent.com/github-production-release-asset/a?sig=x",
                "https://release-assets.githubusercontent.com:444/github-production-release-asset/a?sig=x",
                "https://user@release-assets.githubusercontent.com/github-production-release-asset/a?sig=x",
                "https://release-assets.githubusercontent.com/github-production-release-asset/a?sig=x#f",
                "https://release-assets.githubusercontent.com/elsewhere/a?sig=x",
                "https://release-assets.githubusercontent.com/github-production-release-asset/a%2Fb?sig=x",
                "https://release-assets.githubusercontent.com/github-production-release-asset/a?other=sig=x",
                "https://release-assets.githubusercontent.com/github-production-release-asset/a?sig=",
            ] {
                assert!(redirects.follow(&url(rejected)).is_none(), "{rejected}");
            }
        }
    }

    #[test]
    fn invalid_github_feeds_do_not_fall_back_to_custom_origin_rules() {
        for rejected in [
            CDN,
            TAGGED,
            "https://github.com/example/fork/releases/latest/download/latest.json?x",
            "https://github.com/example/fork/releases/latest/download/path/latest.json",
            "https://github.com:444/example/fork/releases/latest/download/latest.json",
            "https://github.com/example%2Fother/fork/releases/latest/download/latest.json",
            "http://github.com/example/fork/releases/latest/download/latest.json",
        ] {
            assert!(Redirects::feed(&url(rejected)).is_none(), "{rejected}");
        }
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
