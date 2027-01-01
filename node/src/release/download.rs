//! Bounded GitHub HTTPS transport. Test routing exists only in unit tests;
//! the public update API accepts no endpoint, proxy, certificate or URL.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, Response, Url};

pub(super) struct Transport {
    client: Client,
    #[cfg(test)]
    loopback: Option<Url>,
}

impl Transport {
    pub(super) fn official() -> Result<Self, String> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| "cannot configure node update TLS")?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let client = Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .no_proxy()
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .user_agent(concat!("croffle-node/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(|_| "cannot configure node update download")?;
        Ok(Self {
            client,
            #[cfg(test)]
            loopback: None,
        })
    }

    #[cfg(test)]
    pub(super) fn loopback(origin: Url) -> Result<Self, reqwest::Error> {
        assert!(origin.host_str().is_some_and(|host| host == "127.0.0.1"));
        Ok(Self {
            client: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(Duration::from_secs(2))
                .build()?,
            loopback: Some(origin),
        })
    }

    pub(super) async fn response(&self, raw: &str, artifact: bool) -> Result<Response, String> {
        let mut url = Url::parse(raw).map_err(|_| "invalid node release URL")?;
        for redirects in 0..=3 {
            // Test requests retain official URLs through all validation and
            // redirect handling; only the final network destination changes.
            #[cfg(test)]
            let destination = if let Some(origin) = &self.loopback {
                let mut local = origin.clone();
                local.set_path(url.path());
                local.set_query(url.query());
                local
            } else {
                url.clone()
            };
            #[cfg(not(test))]
            let destination = url.clone();
            let response = self
                .client
                .get(destination)
                .header(
                    "Accept",
                    if artifact {
                        "application/octet-stream"
                    } else {
                        "application/vnd.github+json"
                    },
                )
                .header("X-GitHub-Api-Version", "2022-11-28")
                .header("Accept-Encoding", "identity")
                .send()
                .await
                .map_err(|_| "node release download failed")?;
            if response.status().is_redirection() {
                if !artifact || redirects == 3 {
                    return Err("node release redirect refused".into());
                }
                let next = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| url.join(value).ok())
                    .ok_or("invalid node release redirect")?;
                if !trusted_cdn(&next) {
                    return Err("node release redirect is not a trusted GitHub asset host".into());
                }
                url = next;
                continue;
            }
            if response.status() != reqwest::StatusCode::OK
                || response
                    .headers()
                    .contains_key(reqwest::header::CONTENT_ENCODING)
                || response
                    .headers()
                    .contains_key(reqwest::header::CONTENT_RANGE)
            {
                return Err("node release download refused or unavailable".into());
            }
            return Ok(response);
        }
        Err("node release redirect refused".into())
    }

    pub(super) async fn small(
        &self,
        url: &str,
        maximum: usize,
        artifact: bool,
    ) -> Result<Vec<u8>, String> {
        let mut response = self.response(url, artifact).await?;
        if response
            .content_length()
            .is_some_and(|size| size > maximum as u64)
        {
            return Err("node release response exceeds its limit".into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "node release download failed")?
        {
            if chunk.len() > maximum - bytes.len() {
                return Err("node release response exceeds its limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

fn trusted_cdn(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && matches!(
            url.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirect_hosts_are_exact_https_without_credentials_or_ports() {
        for url in [
            "http://release-assets.githubusercontent.com/file",
            "https://release-assets.githubusercontent.com.evil.example/file",
            "https://evil.example/file",
            "https://user@release-assets.githubusercontent.com/file",
            "https://release-assets.githubusercontent.com:444/file",
            "https://release-assets.githubusercontent.com/file#fragment",
            "https://github.com/samsam-oo/croffle/releases/download/v1.0.6/file",
        ] {
            assert!(
                !trusted_cdn(&Url::parse(url).expect("fixture URL")),
                "{url}"
            );
        }
        assert!(trusted_cdn(
            &Url::parse("https://release-assets.githubusercontent.com/file?signature=fixture")
                .expect("fixture URL")
        ));
    }
}
