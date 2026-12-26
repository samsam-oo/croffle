//! Direct browser Web Push. A subscription URL is a capability: never log
//! it, a request, a response, or an underlying transport error. Registration
//! checks the URL and keys without contacting anyone. Every delivery repeats
//! those checks and pins DNS to public addresses for that request only.

mod encryption;

use std::ffi::OsString;
use std::marker::PhantomData;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::agreement::{ECDH_P256, PrivateKey};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::header::{self, HeaderValue};
use reqwest::{Method, Request, Response};
use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use url::{Position, Url};
use zeroize::Zeroize;

use self::encryption::Receiver;
use crate::mcp::transport;
use crate::{Fault, secrets};

/// Optional public contact for push services. Required by Safari. Never
/// infer a contact from a request's Host header or reveal the engine URL.
pub const SUBJECT: &str = "CROFFLE_WEB_PUSH_SUBJECT";
const APPLE: &str = "https://web.push.apple.com/";
const HOUR: u64 = 3600;

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(transparent)]
pub(super) struct Subscription(#[serde(deserialize_with = "object")] Registration);

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Registration {
    endpoint: String,
    #[serde(deserialize_with = "object")]
    keys: Keys,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Keys {
    p256dh: String,
    auth: String,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.endpoint.zeroize();
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.p256dh.zeroize();
        self.auth.zeroize();
    }
}

/// Like `api::bot_model`, don't let derived structs accept arrays.
fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(de: D) -> Result<T, D::Error> {
    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    de.deserialize_map(Object(PhantomData))
}

impl Subscription {
    pub(super) fn validate(&self) -> Result<(), Fault> {
        self.endpoint()?;
        self.receiver()?.validate()
    }

    fn endpoint(&self) -> Result<Url, Fault> {
        let url = transport::webhook_endpoint(&self.0.endpoint)?;
        let host = url.domain().ok_or(Fault::Invalid)?;
        // Browser-supplied, serialized HTTPS URLs only. This also rules out
        // parser repairs such as stripped userinfo, backslashes and dot paths.
        if url.as_str() != self.0.endpoint || url.port().is_some() || url.path() == "/" {
            return Err(Fault::Invalid);
        }
        // Chromium builds using kPushMessagingStagingGcmEndpoint get a
        // single FCM token here. No other Google host or path is implied.
        let staging = host == "jmt17.google.com"
            && url.query().is_none()
            && url.path().strip_prefix("/fcm/send/").is_some_and(|token| {
                !token.is_empty()
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.~:".contains(&b))
            });
        if staging
            || matches!(
                host,
                "fcm.googleapis.com"
                    | "updates.push.services.mozilla.com"
                    | "web.push.apple.com"
                    | "notify.windows.com"
            )
            || host
                .strip_suffix(".notify.windows.com")
                .is_some_and(|region| region.split('.').all(dns_label))
        {
            Ok(url)
        } else {
            Err(Fault::Invalid)
        }
    }

    fn receiver(&self) -> Result<Receiver, Fault> {
        Receiver::decode(&self.0.keys.p256dh, &self.0.keys.auth)
    }
}

fn dns_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn subject(raw: Option<OsString>) -> Result<Option<String>, Fault> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let value = raw.into_string().map_err(|_| Fault::Invalid)?;
    if value.len() > 256 || value.contains(['?', '#', '\\']) {
        return Err(Fault::Invalid);
    }
    if let Some(address) = value.strip_prefix("mailto:") {
        let (local, domain) = address.split_once('@').ok_or(Fault::Invalid)?;
        if !(1..=64).contains(&local.len())
            || local.starts_with('.')
            || local.ends_with('.')
            || local.contains("..")
            || !local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
            || !domain.contains('.')
            || !domain.split('.').all(dns_label)
        {
            return Err(Fault::Invalid);
        }
    } else if !value.starts_with("https://") || value.contains('@') {
        return Err(Fault::Invalid);
    } else {
        transport::webhook_endpoint(&value)?;
    }
    Ok(Some(value))
}

pub(super) struct Sender {
    signing: EcdsaKeyPair,
    public: String,
    subject: Option<String>,
    /// Apple asks that a JWT not be refreshed more than once an hour.
    /// Cache only that one origin, never user-supplied endpoint URLs.
    apple_token: Mutex<Option<(u64, HeaderValue)>>,
}

impl Sender {
    pub(super) fn new() -> Result<Self, Fault> {
        let seed = secrets::key(super::VAPID_DOMAIN).ok_or(Fault::Unavailable)?;
        Self::from_seed(seed, subject(std::env::var_os(SUBJECT))?)
    }

    fn from_seed(seed: &[u8; 32], subject: Option<String>) -> Result<Self, Fault> {
        // Deterministic rejection sampling: not every 32-byte HKDF output
        // is a valid P-256 scalar. AWS-LC validates it and computes its
        // public point. This key is used only to sign, never for ECDH.
        for counter in 0..=u8::MAX {
            let scalar = secrets::derive(seed, &[counter])?;
            let Ok(key) = PrivateKey::from_private_key(&ECDH_P256, &scalar[..]) else {
                continue;
            };
            let point = key.compute_public_key().map_err(|_| Fault::Unavailable)?;
            let signing = EcdsaKeyPair::from_private_key_and_public_key(
                &ECDSA_P256_SHA256_FIXED_SIGNING,
                &scalar[..],
                point.as_ref(),
            )
            .map_err(|_| Fault::Unavailable)?;
            return Ok(Self {
                public: URL_SAFE_NO_PAD.encode(signing.public_key().as_ref()),
                signing,
                subject,
                apple_token: Mutex::default(),
            });
        }
        Err(Fault::Unavailable)
    }

    pub(super) fn public_key(&self) -> &str {
        &self.public
    }

    pub(super) fn validate(&self, subscription: &Subscription) -> Result<(), Fault> {
        subscription.validate()?;
        self.require_contact(&subscription.0.endpoint)
    }

    fn require_contact(&self, endpoint: &str) -> Result<(), Fault> {
        if self.subject.is_none() && endpoint.starts_with(APPLE) {
            return Err(Fault::Unavailable);
        }
        Ok(())
    }

    pub(super) async fn send(
        &self,
        subscription: &Subscription,
        payload: &[u8],
    ) -> Result<Response, Fault> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Fault::Unavailable)?;
        let request = self.request(subscription, payload, now.as_secs())?;
        transport::webhook_client(request.url())
            .await?
            .execute(request)
            .await
            .map_err(|_| Fault::Unavailable)
    }

    fn request(
        &self,
        subscription: &Subscription,
        payload: &[u8],
        now: u64,
    ) -> Result<Request, Fault> {
        let url = subscription.endpoint()?;
        self.require_contact(url.as_str())?;
        let body = subscription.receiver()?.encrypt(payload)?;
        let authorization = self.authorization(&url, now)?;
        let mut request = Request::new(Method::POST, url);
        let headers = request.headers_mut();
        headers.insert(header::AUTHORIZATION, authorization);
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        headers.insert(
            header::CONTENT_ENCODING,
            HeaderValue::from_static("aes128gcm"),
        );
        headers.insert("ttl", HeaderValue::from(HOUR));
        headers.insert("urgency", HeaderValue::from_static("high"));
        *request.body_mut() = Some(body.into());
        Ok(request)
    }

    fn authorization(&self, url: &Url, now: u64) -> Result<HeaderValue, Fault> {
        let origin = &url[..Position::BeforePath];
        if !url.as_str().starts_with(APPLE) {
            return self.sign(origin, now);
        }
        let mut token = self
            .apple_token
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((issued, header)) = &*token
            && (*issued..*issued + HOUR).contains(&now)
        {
            return Ok(header.clone());
        }
        let header = self.sign(origin, now)?;
        *token = Some((now, header.clone()));
        Ok(header)
    }

    /// RFC 8292: ES256 JWT for this push service's origin, not the
    /// subscription path/query. The signature is fixed-width r || s.
    fn sign(&self, origin: &str, now: u64) -> Result<HeaderValue, Fault> {
        #[derive(Serialize)]
        struct Claims<'a> {
            aud: &'a str,
            exp: u64,
            #[serde(skip_serializing_if = "Option::is_none")]
            sub: Option<&'a str>,
        }

        let claims = serde_json::to_vec(&Claims {
            aud: origin,
            exp: now + 2 * HOUR,
            sub: self.subject.as_deref(),
        })
        .map_err(|_| Fault::Unavailable)?;
        let mut value = String::from("vapid t=");
        let start = value.len();
        URL_SAFE_NO_PAD.encode_string(br#"{"typ":"JWT","alg":"ES256"}"#, &mut value);
        value.push('.');
        URL_SAFE_NO_PAD.encode_string(claims, &mut value);
        let signature = self
            .signing
            .sign(&SystemRandom::new(), &value.as_bytes()[start..])
            .map_err(|_| Fault::Unavailable)?;
        value.push('.');
        URL_SAFE_NO_PAD.encode_string(signature.as_ref(), &mut value);
        value.push_str(", k=");
        value.push_str(&self.public);
        let mut header = HeaderValue::try_from(value).map_err(|_| Fault::Unavailable)?;
        header.set_sensitive(true);
        Ok(header)
    }
}

#[cfg(test)]
mod tests;
