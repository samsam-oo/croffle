//! The live pictures an [`Events`](super::Events) hands to the pages of a
//! chat, in the form `screenshots.rs` sends them.

use axum::body::Bytes;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::node_wire::Image;

/// Pictures of the whole engine waiting for its slowest connection. Bounds
/// their memory to this many times [`MAX_IMAGE`](crate::node_wire::MAX_IMAGE); older ones are dropped.
pub(crate) const CAPACITY: usize = 8;
/// Bytes before the image: the cursor and the source.
const HEADER: usize = size_of::<i64>() + 1;

/// A picture on its way to the pages showing `session`.
#[derive(Clone)]
pub(crate) struct Shot {
    pub(crate) session: i64,
    pub(crate) cursor: i64,
    /// The whole message, shared by every connection.
    pub(crate) message: Bytes,
}

impl Shot {
    /// The picture `image` of the action logged at `cursor`; `None` only for
    /// data that is not base64, which no [`Image`] of a node or browser is.
    pub(crate) fn new(session: i64, cursor: i64, browser: bool, image: &Image) -> Option<Self> {
        let mut message =
            Vec::with_capacity(HEADER + base64::decoded_len_estimate(image.data.len()));
        message.extend_from_slice(&cursor.to_be_bytes());
        message.push(u8::from(browser));
        STANDARD.decode_vec(&image.data, &mut message).ok()?;
        Some(Self {
            session,
            cursor,
            message: message.into(),
        })
    }
}
