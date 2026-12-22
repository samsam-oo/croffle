//! croffle node library: the outbound engine link and the capabilities it
//! serves. The node opens no listening socket; it pairs once through a
//! pairing link and then keeps one outbound WebSocket to the engine.
//!
//! This crate is Apache-2.0 and links no AGPL code: the wire format in
//! [`wire`] is an independent implementation of the documented contract.

#[cfg(any(windows, test))]
mod acl;
pub mod client;
pub mod host;
pub mod mcp;
pub mod ops;
pub mod paths;
pub mod screen;
pub mod wire;
