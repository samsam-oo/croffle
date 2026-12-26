//! Web Push message encryption (RFC 8291, RFC 8188). Each request has its
//! own ECDH key pair, entirely independent of the VAPID signing key.

use aws_lc_rs::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{self, ECDH_P256, ParsedPublicKey, PrivateKey, UnparsedPublicKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Prk, Salt};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use zeroize::Zeroizing;

use crate::Fault;
use crate::notifications::PADDED_BYTES;

const RECORD_SIZE: u32 = 4096;
const POINT_BYTES: usize = 65;
const HEADER_BYTES: usize = 16 + 4 + 1 + POINT_BYTES;
const TAG_BYTES: usize = 16;

pub(super) struct Receiver {
    point: [u8; POINT_BYTES],
    auth: Zeroizing<[u8; 16]>,
}

impl Receiver {
    pub(super) fn decode(p256dh: &str, auth: &str) -> Result<Self, Fault> {
        let mut receiver = Self {
            point: [0; POINT_BYTES],
            auth: Zeroizing::new([0; 16]),
        };
        decode(p256dh, &mut receiver.point)?;
        decode(auth, &mut receiver.auth[..])?;
        if receiver.point[0] != 4 || *receiver.auth == [0; 16] {
            return Err(Fault::Invalid);
        }
        Ok(receiver)
    }

    /// AWS-LC checks the point is on P-256. On delivery `agree` performs
    /// this same check before using the point.
    pub(super) fn validate(&self) -> Result<(), Fault> {
        ParsedPublicKey::try_from(UnparsedPublicKey::new(&ECDH_P256, &self.point))
            .map(drop)
            .map_err(|_| Fault::Invalid)
    }

    pub(super) fn encrypt(&self, payload: &[u8]) -> Result<Vec<u8>, Fault> {
        let key = PrivateKey::generate(&ECDH_P256).map_err(|_| Fault::Unavailable)?;
        let mut salt = [0; 16];
        getrandom::fill(&mut salt).map_err(|_| Fault::Unavailable)?;
        self.record(&key, salt, payload, PADDED_BYTES)
    }

    fn record(
        &self,
        key: &PrivateKey,
        salt: [u8; 16],
        payload: &[u8],
        padded_bytes: usize,
    ) -> Result<Vec<u8>, Fault> {
        if payload.len() >= padded_bytes {
            return Err(Fault::Invalid);
        }
        let public = key.compute_public_key().map_err(|_| Fault::Unavailable)?;
        let peer = UnparsedPublicKey::new(&ECDH_P256, &self.point);
        let prk = agreement::agree(key, peer, Fault::Invalid, |shared| {
            let combined = Salt::new(HKDF_SHA256, &self.auth[..]).extract(shared);
            let ikm = expand::<32>(
                &combined,
                &[b"WebPush: info\0", &self.point, public.as_ref()],
            )?;
            Ok(Salt::new(HKDF_SHA256, &salt).extract(&ikm[..]))
        })?;
        let cek = expand::<16>(&prk, &[b"Content-Encoding: aes128gcm\0"])?;
        let nonce = expand::<12>(&prk, &[b"Content-Encoding: nonce\0"])?;
        let key = UnboundKey::new(&AES_128_GCM, &cek[..]).map_err(|_| Fault::Unavailable)?;

        let mut body = Vec::with_capacity(HEADER_BYTES + padded_bytes + TAG_BYTES);
        body.extend_from_slice(&salt);
        body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
        body.push(POINT_BYTES as u8);
        body.extend_from_slice(public.as_ref());
        body.extend_from_slice(payload);
        body.push(2);
        body.resize(HEADER_BYTES + padded_bytes, 0);
        // Exactly one record under this key, so the sequence number XORed
        // into its nonce is zero. The header is not additional data.
        let tag = LessSafeKey::new(key)
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(*nonce),
                Aad::empty(),
                &mut body[HEADER_BYTES..],
            )
            .map_err(|_| Fault::Unavailable)?;
        body.extend_from_slice(tag.as_ref());
        Ok(body)
    }
}

fn decode(encoded: &str, out: &mut [u8]) -> Result<(), Fault> {
    match URL_SAFE_NO_PAD.decode_slice(encoded, out) {
        Ok(len) if len == out.len() => Ok(()),
        _ => Err(Fault::Invalid),
    }
}

fn expand<const N: usize>(prk: &Prk, info: &[&[u8]]) -> Result<Zeroizing<[u8; N]>, Fault> {
    struct Bytes(usize);
    impl KeyType for Bytes {
        fn len(&self) -> usize {
            self.0
        }
    }

    let mut out = Zeroizing::new([0; N]);
    prk.expand(info, Bytes(N))
        .and_then(|okm| okm.fill(&mut out[..]))
        .map_err(|_| Fault::Unavailable)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_8291_section_5() {
        let receiver = Receiver::decode(
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "BTBZMqHH6r4Tts7J_aSIgg",
        )
        .expect("receiver");
        let private = URL_SAFE_NO_PAD
            .decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")
            .expect("application server key");
        let key = PrivateKey::from_private_key(&ECDH_P256, &private).expect("P-256");
        let mut salt = [0; 16];
        decode("DGv6ra1nlYgDCS1FRnbzlw", &mut salt).expect("salt");
        let payload = b"When I grow up, I want to be a watermelon";
        let body = receiver
            .record(&key, salt, payload, payload.len() + 1)
            .expect("encrypt");
        assert_eq!(
            URL_SAFE_NO_PAD.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml\
             mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT\
             pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }
}
