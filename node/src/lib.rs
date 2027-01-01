//! croffle node library: the outbound engine link and the capabilities it
//! serves. The node opens no listening socket; it pairs once through a
//! pairing link and then keeps one outbound WebSocket to the engine,
//! usually as a background service of its user (see [`daemon`]).
//!
//! The separate `croffle-browser` program is no node: [`browser_service`]
//! offers the bots' browsers alone, on a local Unix socket.
//!
//! This crate is Apache-2.0 and links no AGPL code: the wire format in
//! [`wire`] is an independent implementation of the documented contract.

#[cfg(any(windows, test))]
mod acl;
mod acp;
#[cfg(unix)]
pub mod browser_service;
pub mod cli;
pub mod client;
pub mod daemon;
pub mod host;
pub mod managed;
pub mod mcp;
pub mod ops;
pub mod paths;
mod relay;
mod release;
pub mod screen;
pub mod shutdown;
#[cfg(all(test, unix))]
#[path = "../provider/src/test_program.rs"]
mod test_program;
mod update;
pub mod wire;
