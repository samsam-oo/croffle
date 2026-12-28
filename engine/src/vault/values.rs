//! The write-only part of items and provider configurations. No Debug,
//! never serialized into a response. On early return, wipe even the values
//! that weren't requested or whose provider lookup failed.

use std::collections::BTreeMap;
use std::fmt;

use aws_lc_rs::hmac;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use data_encoding::{BASE32, BASE32_NOPAD};
use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zeroize::{Zeroize, Zeroizing};

use super::{Field, Item, MAX_BYTES, MAX_FIELDS};
use crate::Fault;

pub(crate) const MAX_TOTAL: usize = 128 * 1024;

#[derive(Default)]
pub(crate) struct Values(pub BTreeMap<String, String>);

impl Drop for Values {
    fn drop(&mut self) {
        for value in self.0.values_mut() {
            value.zeroize();
        }
    }
}

impl<'de> Deserialize<'de> for Values {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Map;
        impl<'de> Visitor<'de> for Map {
            type Value = Values;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map of unique field IDs to strings")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Values, A::Error> {
                let mut values = Values::default();
                while let Some(key) = input.next_key::<String>()? {
                    if key.len() > 48 || values.0.len() == MAX_FIELDS || values.0.contains_key(&key)
                    {
                        return Err(A::Error::custom("invalid field"));
                    }
                    values.0.insert(key, input.next_value()?);
                }
                Ok(values)
            }
        }
        deserializer.deserialize_map(Map)
    }
}

impl Values {
    pub(crate) fn check(&self, fields: &[Field], limit: usize) -> Result<(), Fault> {
        check(fields, &self.0, limit)
    }

    /// Take ownership before checking so even a rejected value gets wiped.
    /// A provider must return a live code, never a seed or otpauth URI.
    pub(super) fn insert_resolved(
        &mut self,
        field: &Field,
        value: String,
        total: &mut usize,
    ) -> Result<(), Fault> {
        let value = self.0.entry(field.id.clone()).or_insert(value);
        *total += value.len();
        if *total > MAX_TOTAL
            || (field.kind == "otp"
                && (!(6..=8).contains(&value.len()) || !value.bytes().all(|b| b.is_ascii_digit())))
        {
            return Err(Fault::Unavailable);
        }
        Ok(())
    }

    pub(super) fn complete(&self, fields: &[Field]) -> bool {
        fields.iter().all(|field| self.0.contains_key(&field.id))
    }

    /// A missing key means leave that exact field alone, never reuse an
    /// existing secret as a reference, at a new site, or under a new label.
    pub(super) fn retain_unchanged(
        &mut self,
        item: &Item,
        previous: &Item,
        mut old: Values,
    ) -> Result<(), Fault> {
        if item.origin != previous.origin || item.provider != previous.provider {
            return Err(Fault::Invalid);
        }
        for field in &item.fields {
            if self.0.contains_key(&field.id) {
                continue;
            }
            if !previous.fields.contains(field) {
                return Err(Fault::Invalid);
            }
            let (id, value) = old.0.remove_entry(&field.id).ok_or(Fault::Unavailable)?;
            self.0.insert(id, value);
        }
        Ok(())
    }
}

/// Serialize only storable fields of an opt-in submission, without a second
/// in-memory copy of the submitted values.
pub(super) struct Selected<'a> {
    pub fields: &'a [Field],
    pub values: &'a BTreeMap<String, String>,
}

impl Serialize for Selected<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            self.fields
                .iter()
                .map(|field| (&field.id, &self.values[&field.id])),
        )
    }
}

pub(super) fn check(
    fields: &[Field],
    values: &BTreeMap<String, String>,
    limit: usize,
) -> Result<(), Fault> {
    if values.len() != fields.len() || fields.iter().any(|field| !values.contains_key(&field.id)) {
        return Err(Fault::Invalid);
    }
    let mut raw = 0;
    // JSON may grow when quoted. A merged edit must still fit the store's
    // sealed-file limit, including version, nonce, tag and JSON punctuation.
    let mut encoded = 1 + 12 + 16 + 2;
    for (id, value) in values {
        raw += value.len();
        if value.is_empty() || raw > limit || value.contains('\0') {
            return Err(Fault::Invalid);
        }
        encoded += id.len() + 6 + value.len();
        for b in value.bytes() {
            encoded += match b {
                b'"' | b'\\' | b'\t' | b'\n' | b'\r' | 8 | 12 => 1,
                0..=31 => 5,
                _ => 0,
            };
        }
        if encoded > MAX_BYTES {
            return Err(Fault::Invalid);
        }
    }
    Ok(())
}

pub(super) fn validate_local(field: &Field, value: &str) -> Result<(), Fault> {
    match field.kind.as_str() {
        "otp" => seed(value).map(drop),
        "file" => STANDARD
            .decode(value)
            .map(Zeroizing::new)
            .map(drop)
            .map_err(|_| Fault::Invalid),
        "url" => url::Url::parse(value).map(drop).map_err(|_| Fault::Invalid),
        "email"
            if !value.split_once('@').is_some_and(|(user, host)| {
                !user.is_empty()
                    && !host.is_empty()
                    && !host.contains('@')
                    && !value.contains(char::is_whitespace)
            }) =>
        {
            Err(Fault::Invalid)
        }
        _ => Ok(()),
    }
}

fn seed(text: &str) -> Result<Zeroizing<Vec<u8>>, Fault> {
    if text.len() > 512 {
        return Err(Fault::Invalid);
    }
    let mut encoded = Zeroizing::new(text.to_ascii_uppercase());
    encoded.retain(|c| c != ' ');
    let encoding = if encoded.ends_with('=') {
        &BASE32
    } else {
        &BASE32_NOPAD
    };
    let key = Zeroizing::new(
        encoding
            .decode(encoded.as_bytes())
            .map_err(|_| Fault::Invalid)?,
    );
    if !(10..=128).contains(&key.len()) {
        return Err(Fault::Invalid);
    }
    Ok(key)
}

/// RFC 6238's interoperable default: the RFC 4226 HMAC-SHA1 profile,
/// 30-second periods and six digits. Only the code goes to the browser.
pub(super) fn totp(text: &str, seconds: u64) -> Result<String, Fault> {
    let seed = seed(text)?;
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &seed);
    let mut tag = Zeroizing::new([0u8; 20]);
    hmac::sign_to_buffer(&key, &(seconds / 30).to_be_bytes(), &mut tag[..])
        .map_err(|_| Fault::Unavailable)?;
    let offset = usize::from(tag[19] & 15);
    let bytes = tag[offset..offset + 4]
        .try_into()
        .map_err(|_| Fault::Unavailable)?;
    let code = (u32::from_be_bytes(bytes) & 0x7fff_ffff) % 1_000_000;
    Ok(format!("{code:06}"))
}
