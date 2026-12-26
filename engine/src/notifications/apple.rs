//! Apple app ↔ engine envelope. The gateway may route by kind and deduplicate
//! by ID, but neither the chat address nor any display text leaves in clear.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Deserializer, Serialize};
use zeroize::{Zeroize, Zeroizing};

use super::PADDED_BYTES;
use super::content::Alert;
use crate::Fault;

/// The only fields ever serialized to the gateway. A device that registered
/// without a key gets the original generic notification.
#[derive(Serialize)]
pub(super) struct Message<'a> {
    kind: &'static str,
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed: Option<String>,
}

impl<'a> Message<'a> {
    pub(super) fn generic(id: &'a str, kind: &'static str) -> Self {
        Self {
            kind,
            id,
            sealed: None,
        }
    }

    pub(super) fn sealed(id: &'a str, alert: &Alert, key: &PreviewKey) -> Result<Self, Fault> {
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| Fault::Unavailable)?;
        Ok(Self {
            kind: alert.kind,
            id,
            sealed: Some(key.seal(id, alert, nonce)?),
        })
    }
}

/// Serialized only inside a sealed vault file, never in a response.
#[derive(Deserialize, Serialize, PartialEq)]
pub(super) struct PreviewKey([u8; 32]);

impl Drop for PreviewKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// The paired registration accepts only the canonical hex string, not the
/// vault representation. Omission is allowed; an explicit null is not.
pub(super) fn read_key<'de, D: Deserializer<'de>>(de: D) -> Result<Option<PreviewKey>, D::Error> {
    let value = Zeroizing::new(String::deserialize(de)?);
    let mut key = PreviewKey([0; 32]);
    if value.bytes().any(|byte| byte.is_ascii_uppercase())
        || hex::decode_to_slice(value.as_bytes(), &mut key.0).is_err()
    {
        return Err(serde::de::Error::custom("invalid preview key"));
    }
    Ok(Some(key))
}

impl PreviewKey {
    /// Pad UTF-8 JSON with spaces to hide the length of the preview.
    fn seal(&self, id: &str, alert: &Alert, nonce: [u8; NONCE_LEN]) -> Result<String, Fault> {
        let key = UnboundKey::new(&AES_256_GCM, &self.0).map_err(|_| Fault::Unavailable)?;
        let aad = format!("croffle.notification.v1:{}:{id}", alert.kind);
        let mut wire = Zeroizing::new([b' '; NONCE_LEN + PADDED_BYTES + 16]);
        let (prefix, rest) = wire.split_at_mut(NONCE_LEN);
        prefix.copy_from_slice(&nonce);
        let (body, suffix) = rest.split_at_mut(PADDED_BYTES);
        serde_json::to_writer(&mut body[..], alert).map_err(|_| Fault::Unavailable)?;
        let tag = LessSafeKey::new(key)
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad.as_bytes()),
                body,
            )
            .map_err(|_| Fault::Unavailable)?;
        suffix.copy_from_slice(tag.as_ref());
        let mut sealed = String::with_capacity(2089);
        sealed.push_str("v1.");
        URL_SAFE_NO_PAD.encode_string(&wire[..], &mut sealed);
        Ok(sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_envelope_matches_the_shared_node_aes_gcm_vector() {
        // Generated with Node createCipheriv('aes-256-gcm', key, nonce).
        // The native test opens this same fixture with CryptoKit.
        let key = PreviewKey(std::array::from_fn(|i| i as u8));
        let nonce = std::array::from_fn(|i| 0xa0 + i as u8);
        let alert = Alert {
            kind: "reply_finished",
            session_id: "9007199254740993".into(),
            binding: "b".repeat(32),
            title: "Sample".into(),
            body: "Hello, 세계!".into(),
            scheduled: false,
            approval: false,
            question: None,
        };
        assert_eq!(
            key.seal(&"a".repeat(64), &alert, nonce).expect("seal"),
            include_str!("../../tests/notification_v1.txt").trim_end()
        );
    }
}
