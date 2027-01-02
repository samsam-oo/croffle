//! One rate-friendly public release lookup, shared across workspace hubs.
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use reqwest::{Client, StatusCode, header};
use serde::Deserialize;
use tokio::sync::Mutex;
use tokio::time::Instant;

#[cfg(not(any(test, feature = "testing")))]
const LATEST: &str = "https://api.github.com/repos/samsam-oo/croffle/releases/latest";
/// Nothing listens here: a test of the engine never asks GitHub.
#[cfg(any(test, feature = "testing"))]
const LATEST: &str = "http://127.0.0.1:1/releases/latest";
const DOWNLOAD: &str = "https://github.com/samsam-oo/croffle/releases/download";
const MAX_BODY: usize = 1024 * 1024;
const FRESH: Duration = Duration::from_secs(900);
const RETRY: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
pub(super) struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    browser_download_url: String,
    size: u64,
}

impl Release {
    pub(super) fn version(&self) -> Option<&str> {
        let version = self.tag_name.strip_prefix('v')?;
        (!self.draft && !self.prerelease && number(version).is_some()).then_some(version)
    }

    pub(super) fn available(&self, platform: &str) -> bool {
        if !matches!(
            platform,
            "linux-x86_64" | "linux-aarch64" | "macos-x86_64" | "macos-aarch64"
        ) {
            return false;
        }
        let Some(version) = self.version() else {
            return false;
        };
        let binary = format!("croffle-node-{version}-{platform}");
        let checksum = format!("{binary}.sha256");
        [(&binary, 128 * 1024 * 1024), (&checksum, 4096)]
            .into_iter()
            .all(|(name, max)| {
                self.assets
                    .iter()
                    .filter(|asset| &asset.name == name)
                    .count()
                    == 1
                    && self.assets.iter().any(|asset| {
                        &asset.name == name
                            && asset.state == "uploaded"
                            && asset.size > 0
                            && asset.size <= max
                            && asset.browser_download_url == format!("{DOWNLOAD}/v{version}/{name}")
                    })
            })
    }
}

/// Canonical stable semver only. Product versions are not crate placeholder 0.0.0.
pub(super) fn number(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.');
    let mut result = [0; 3];
    for value in &mut result {
        let part = parts.next()?;
        if part.is_empty()
            || part.len() > 9
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

#[derive(Default)]
struct Cache {
    until: Option<Instant>,
    etag: Option<String>,
    release: Option<Arc<Release>>,
    error: String,
}

impl Cache {
    async fn get(&mut self, client: &Client, endpoint: &str) -> (Option<Arc<Release>>, String) {
        if self.until.is_some_and(|until| until > Instant::now()) {
            return (self.release.clone(), self.error.clone());
        }
        // Set before awaiting: cancellation cannot turn repeated reads into a request storm.
        self.until = Some(Instant::now() + RETRY);
        self.error = "release_unavailable".into();
        let mut request = client
            .get(endpoint)
            .header(header::ACCEPT, "application/vnd.github+json");
        if let Some(etag) = &self.etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let result = async {
            let mut response = request.send().await.ok()?;
            let retry = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(60)
                .clamp(60, 3600);
            let reset = response
                .headers()
                .get("x-ratelimit-reset")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .map(|reset| {
                    reset
                        .saturating_sub(
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .ok()
                                .map_or(0, |d| d.as_secs()),
                        )
                        .clamp(60, 3600)
                });
            if matches!(
                response.status(),
                StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
            ) {
                self.until =
                    Some(Instant::now() + Duration::from_secs(retry.max(reset.unwrap_or(60))));
                return None;
            }
            if response.status() == StatusCode::NOT_MODIFIED && self.release.is_some() {
                return Some(());
            }
            if response.status() != StatusCode::OK
                || response
                    .content_length()
                    .is_some_and(|n| n > MAX_BODY as u64)
            {
                return None;
            }
            let etag = response
                .headers()
                .get(header::ETAG)
                .and_then(|v| v.to_str().ok())
                .filter(|v| v.len() <= 512)
                .map(str::to_owned);
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.ok()? {
                if chunk.len() > MAX_BODY.saturating_sub(body.len()) {
                    return None;
                }
                body.extend_from_slice(&chunk);
            }
            let release: Release = serde_json::from_slice(&body).ok()?;
            release.version()?;
            self.release = Some(Arc::new(release));
            self.etag = etag;
            Some(())
        }
        .await;
        if result.is_some() {
            self.until = Some(Instant::now() + FRESH);
            self.error.clear();
        }
        // A stale release can be displayed, but never authorizes a start after lookup failure.
        (self.release.clone(), self.error.clone())
    }
}

pub(super) async fn latest() -> (Option<Arc<Release>>, String) {
    static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache::default()));
    static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
        Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .user_agent("croffle-node-update")
            .build()
            .ok()
    });
    let Some(client) = CLIENT.as_ref() else {
        return (None, "release_unavailable".into());
    };
    CACHE.lock().await.get(client, LATEST).await
}

#[cfg(test)]
mod tests;
