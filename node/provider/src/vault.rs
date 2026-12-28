//! Read one KV v2 record at the operator's HTTPS origin and extract exactly
//! the requested string. No arbitrary API paths, query options or redirects.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use reqwest::{Client, Url, header::HeaderValue};
use serde::de::{DeserializeSeed, Error as _, IgnoredAny, MapAccess, Visitor};
use zeroize::Zeroizing;

use super::{LIMIT, MAX_OUTPUT, component};

static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .ok()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Client::builder()
        .tls_backend_preconfigured(tls)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .timeout(LIMIT)
        .build()
        .ok()
});

pub(super) fn parts(reference: &str) -> Option<(&str, &str, &str)> {
    let (record, field) = reference.split_once('#')?;
    let (mount, path) = record.split_once('/')?;
    (component(mount) && path.split('/').all(component) && component(field))
        .then_some((mount, path, field))
}

pub(super) async fn read(origin: &Url, token: &str, reference: &str) -> Option<String> {
    let (mount, path, field) = parts(reference)?;
    let mut url = origin.clone();
    url.path_segments_mut()
        .ok()?
        .extend(["v1", mount, "data"])
        .extend(path.split('/'));
    let mut header = HeaderValue::from_str(token).ok()?;
    header.set_sensitive(true);
    let mut response = CLIENT
        .as_ref()?
        .get(url)
        .header("X-Vault-Token", header)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_OUTPUT {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    extract(&bytes, field)
}

// A KV v2 GET returns an entire record. Skip unrequested values in place:
// don't build a second plaintext copy of every sibling in a JSON tree.
struct Select<'a>(&'a [&'a str]);

impl<'de> DeserializeSeed<'de> for Select<'_> {
    type Value = String;

    fn deserialize<D: serde::Deserializer<'de>>(self, input: D) -> Result<String, D::Error> {
        input.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Select<'_> {
    type Value = String;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a unique KV field")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<String, M::Error> {
        let mut found = None;
        while let Some(key) = map.next_key::<String>()? {
            if key != self.0[0] {
                map.next_value::<IgnoredAny>()?;
            } else if found.is_some() {
                return Err(M::Error::custom("duplicate field"));
            } else if self.0.len() == 1 {
                found = Some(map.next_value()?);
            } else {
                found = Some(map.next_value_seed(Select(&self.0[1..]))?);
            }
        }
        found.ok_or_else(|| M::Error::custom("missing field"))
    }
}

fn extract(bytes: &[u8], field: &str) -> Option<String> {
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let value = Select(&["data", "data", field])
        .deserialize(&mut json)
        .ok()?;
    json.end().ok()?;
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_v2_never_returns_siblings_or_metadata() {
        let record = br#"{"data":{"metadata":{"missing":"no"},"data":{"secret":"yes","other":"no","nested":{"secret":"no"}}}}"#;
        assert_eq!(extract(record, "secret").as_deref(), Some("yes"));
        assert!(extract(record, "missing").is_none());
        assert!(extract(record, "nested").is_none());
        for bad in [
            r#"{"data":{"data":{"secret":"first","secret":"second"}}}"#,
            r#"{"data":{"data":{"secret":"first"},"data":{"secret":"second"}}}"#,
            r#"{"data":{"data":{"secret":"first"}}}trailing"#,
        ] {
            assert!(extract(bad.as_bytes(), "secret").is_none());
        }
    }
}
