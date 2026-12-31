//! What a message of a chat platform or a webhook starts ([`conversation`]),
//! and what feeds it ([`intake`], [`runtime`], [`hook`]).

pub(crate) mod api;
pub(crate) mod conversation;
pub(crate) mod hook;
pub(crate) mod intake;
pub(crate) mod runtime;
#[cfg(test)]
pub(crate) mod testing;

pub use intake::Intake;

pub use croffle_engine_channels::channels::*;
