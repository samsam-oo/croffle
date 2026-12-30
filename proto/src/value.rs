//! Bounded JSON-domain serde at the application boundary, never JSON on the wire.

use std::collections::HashSet;
use std::fmt;
use std::io::{self, Write};

use prost::Message;
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};

use crate::v1::rpc_value::Kind;
use crate::{WireError, check, v1};

/// Maximum JSON or encoded structured value size. Calls additionally limit
/// arguments to 64 MiB; replies may use the complete 128 MiB budget.
pub const MAX_VALUE_BYTES: usize = 128 * 1024 * 1024;
/// Maximum child depth, with the root at depth zero. This also keeps generated
/// protobuf parsing below prost's recursion limit (containers add a message).
pub const MAX_VALUE_DEPTH: usize = 32;
/// Maximum value count, including the root and every array/object child.
pub const MAX_VALUE_NODES: usize = 1_000_000;

/// Converts UTF-8 domain JSON into canonical protobuf. Rejects duplicate keys,
/// out-of-range integers, nonfinite reals, and excessive depth, nodes or bytes.
/// Errors never include private input or parser excerpts.
pub fn encode_value(json: &[u8]) -> Result<Vec<u8>, WireError> {
    bound(json.len())?;
    check_integer_tokens(json)?;
    let mut deserializer = serde_json::Deserializer::from_slice(json);
    let mut nodes = 0;
    let value = Seed {
        depth: 0,
        nodes: &mut nodes,
    }
    .deserialize(&mut deserializer)
    .map_err(|_| WireError::InvalidField("value"))?;
    deserializer
        .end()
        .map_err(|_| WireError::InvalidField("value"))?;
    bound(value.encoded_len())?;
    Ok(value.encode_to_vec())
}

/// Converts canonical, bounded protobuf to UTF-8 domain JSON, preserving object
/// order and exact signed/unsigned integers and finite IEEE-754 real values.
pub fn decode_value(bytes: &[u8]) -> Result<Vec<u8>, WireError> {
    bound(bytes.len())?;
    // Count before prost allocates one generated value per encoded element.
    let mut nodes = 0;
    preflight(bytes, Shape::Value, 0, &mut nodes)?;
    let value = v1::RpcValue::decode(bytes).map_err(WireError::Malformed)?;
    if value.encoded_len() != bytes.len() || value.encode_to_vec() != bytes {
        return Err(WireError::NonCanonical);
    }
    let mut nodes = 0;
    validate_value(&value, 0, &mut nodes)?;
    let mut output = BoundedWriter(Vec::new());
    serde_json::to_writer(&mut output, &Json(&value))
        .map_err(|_| WireError::InvalidField("value"))?;
    Ok(output.0)
}

fn bound(len: usize) -> Result<(), WireError> {
    if len > MAX_VALUE_BYTES {
        Err(WireError::TooLarge { len })
    } else {
        Ok(())
    }
}

fn count(depth: usize, nodes: &mut usize) -> Result<(), WireError> {
    check(depth <= MAX_VALUE_DEPTH, "value_depth")?;
    *nodes += 1;
    check(*nodes <= MAX_VALUE_NODES, "value_nodes")
}

fn unique(fields: &[v1::RpcField]) -> Result<(), WireError> {
    let mut names = HashSet::with_capacity(fields.len());
    for field in fields {
        check(names.insert(field.name.as_str()), "value_fields")?;
    }
    Ok(())
}

fn validate_value(value: &v1::RpcValue, depth: usize, nodes: &mut usize) -> Result<(), WireError> {
    count(depth, nodes)?;
    match value.kind.as_ref().ok_or(WireError::MissingPayload)? {
        Kind::NullValue(null) => check(*null, "null_value"),
        Kind::Integer(integer) => check(*integer < 0, "integer"),
        Kind::Real(real) => check(real.is_finite(), "real"),
        Kind::Array(array) => {
            for item in &array.items {
                validate_value(item, depth + 1, nodes)?;
            }
            Ok(())
        }
        Kind::Object(object) => {
            unique(&object.fields)?;
            for field in &object.fields {
                validate_value(
                    field.value.as_ref().ok_or(WireError::MissingPayload)?,
                    depth + 1,
                    nodes,
                )?;
            }
            Ok(())
        }
        Kind::Boolean(_) | Kind::Unsigned(_) | Kind::Text(_) => Ok(()),
    }
}

// serde_json without arbitrary_precision otherwise rounds oversized integer
// tokens into f64. Scan only lexical numbers outside strings before serde does
// the grammar/UTF-8 validation. Decimal/exponent tokens intentionally use f64.
fn check_integer_tokens(json: &[u8]) -> Result<(), WireError> {
    let mut at = 0;
    let mut quoted = false;
    while at < json.len() {
        match json[at] {
            b'\\' if quoted => {
                at += 2;
                continue;
            }
            b'"' => quoted = !quoted,
            b'-' | b'0'..=b'9' if !quoted => {
                let start = at;
                at += 1;
                while at < json.len()
                    && matches!(json[at], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    at += 1;
                }
                let token = &json[start..at];
                if !token.iter().any(|byte| matches!(byte, b'.' | b'e' | b'E')) {
                    let text = std::str::from_utf8(token)
                        .map_err(|_| WireError::InvalidField("integer"))?;
                    check(
                        if text.starts_with('-') {
                            text.parse::<i64>().is_ok()
                        } else {
                            text.parse::<u64>().is_ok()
                        },
                        "integer",
                    )?;
                }
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    Ok(())
}

struct Seed<'a> {
    depth: usize,
    nodes: &'a mut usize,
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = v1::RpcValue;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        count(self.depth, self.nodes).map_err(de::Error::custom)?;
        deserializer.deserialize_any(self)
    }
}

fn value(kind: Kind) -> v1::RpcValue {
    v1::RpcValue { kind: Some(kind) }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = v1::RpcValue;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a bounded domain value")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(value(Kind::NullValue(true)))
    }
    fn visit_bool<E: de::Error>(self, boolean: bool) -> Result<Self::Value, E> {
        Ok(value(Kind::Boolean(boolean)))
    }
    fn visit_i64<E: de::Error>(self, integer: i64) -> Result<Self::Value, E> {
        Ok(value(if integer < 0 {
            Kind::Integer(integer)
        } else {
            Kind::Unsigned(integer as u64)
        }))
    }
    fn visit_u64<E: de::Error>(self, integer: u64) -> Result<Self::Value, E> {
        Ok(value(Kind::Unsigned(integer)))
    }
    fn visit_f64<E: de::Error>(self, real: f64) -> Result<Self::Value, E> {
        if !real.is_finite() {
            return Err(E::custom("nonfinite real"));
        }
        Ok(value(Kind::Real(real)))
    }
    fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
        Ok(value(Kind::Text(text.to_owned())))
    }
    fn visit_string<E: de::Error>(self, text: String) -> Result<Self::Value, E> {
        Ok(value(Kind::Text(text)))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(Seed {
            depth: self.depth + 1,
            nodes: self.nodes,
        })? {
            items.push(item);
        }
        Ok(value(Kind::Array(v1::RpcArray { items })))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let child = map.next_value_seed(Seed {
                depth: self.depth + 1,
                nodes: self.nodes,
            })?;
            fields.push(v1::RpcField {
                name,
                value: Some(child),
            });
        }
        unique(&fields).map_err(de::Error::custom)?;
        Ok(value(Kind::Object(v1::RpcObject { fields })))
    }
}

struct Json<'a>(&'a v1::RpcValue);
impl Serialize for Json<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self
            .0
            .kind
            .as_ref()
            .ok_or_else(|| serde::ser::Error::custom("missing value"))?
        {
            Kind::NullValue(_) => serializer.serialize_unit(),
            Kind::Boolean(value) => serializer.serialize_bool(*value),
            Kind::Integer(value) => serializer.serialize_i64(*value),
            Kind::Unsigned(value) => serializer.serialize_u64(*value),
            Kind::Real(value) => serializer.serialize_f64(*value),
            Kind::Text(value) => serializer.serialize_str(value),
            Kind::Array(array) => {
                let mut seq = serializer.serialize_seq(Some(array.items.len()))?;
                for item in &array.items {
                    seq.serialize_element(&Json(item))?;
                }
                seq.end()
            }
            Kind::Object(object) => {
                let mut map = serializer.serialize_map(Some(object.fields.len()))?;
                for field in &object.fields {
                    let value = field
                        .value
                        .as_ref()
                        .ok_or_else(|| serde::ser::Error::custom("missing value"))?;
                    map.serialize_entry(&field.name, &Json(value))?;
                }
                map.end()
            }
        }
    }
}

struct BoundedWriter(Vec<u8>);
impl Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_VALUE_BYTES.saturating_sub(self.0.len()) {
            return Err(io::Error::other("value limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Value,
    Array,
    Object,
    Field,
}

// Walk nested message slices without allocating. Unknown fields, wrong wire
// kinds and malformed lengths fail closed before generated message parsing.
fn preflight(
    mut bytes: &[u8],
    shape: Shape,
    depth: usize,
    nodes: &mut usize,
) -> Result<(), WireError> {
    if matches!(shape, Shape::Value) {
        count(depth, nodes)?;
    }
    while !bytes.is_empty() {
        let tag = varint(&mut bytes)?;
        match (shape, tag) {
            (Shape::Value, 8 | 16 | 24 | 32) => {
                varint(&mut bytes)?;
            }
            (Shape::Value, 41) => {
                take(&mut bytes, 8)?;
            }
            (Shape::Value, 50) | (Shape::Field, 10) => {
                delimited(&mut bytes)?;
            }
            (Shape::Value, 58) => preflight(delimited(&mut bytes)?, Shape::Array, depth, nodes)?,
            (Shape::Value, 66) => preflight(delimited(&mut bytes)?, Shape::Object, depth, nodes)?,
            (Shape::Array, 10) => {
                preflight(delimited(&mut bytes)?, Shape::Value, depth + 1, nodes)?
            }
            (Shape::Object, 10) => preflight(delimited(&mut bytes)?, Shape::Field, depth, nodes)?,
            (Shape::Field, 18) => {
                preflight(delimited(&mut bytes)?, Shape::Value, depth + 1, nodes)?
            }
            _ => return Err(WireError::NonCanonical),
        }
    }
    Ok(())
}

fn malformed() -> WireError {
    WireError::InvalidField("value")
}
fn varint(bytes: &mut &[u8]) -> Result<u64, WireError> {
    let mut result = 0;
    for shift in (0..70).step_by(7) {
        let (&byte, rest) = bytes.split_first().ok_or_else(malformed)?;
        *bytes = rest;
        if shift == 63 && byte > 1 {
            return Err(malformed());
        }
        result |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(result);
        }
    }
    Err(malformed())
}
fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8], WireError> {
    if len > bytes.len() {
        return Err(malformed());
    }
    let (head, tail) = bytes.split_at(len);
    *bytes = tail;
    Ok(head)
}
fn delimited<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], WireError> {
    let len = usize::try_from(varint(bytes)?).map_err(|_| malformed())?;
    take(bytes, len)
}

impl fmt::Debug for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RpcValueKind { .. }")
    }
}
impl fmt::Debug for v1::RpcValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RpcValue { .. }")
    }
}
impl fmt::Debug for v1::RpcField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RpcField { .. }")
    }
}
