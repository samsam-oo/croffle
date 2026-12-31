//! Chat platforms and webhooks: [`base`] has what they share. What a message
//! starts is in [`conversation`], which [`intake`] and [`runtime`] feed.

mod base;

pub use base::*;

pub(crate) mod api;
pub(crate) mod commands;
pub(crate) mod conversation;
pub(crate) mod directory;
pub mod discord;
pub(crate) mod history;
pub(crate) mod hook;
pub(crate) mod intake;
pub(crate) mod kept;
#[cfg(test)]
pub(crate) mod mocks;
pub(crate) mod platform;
pub(crate) mod policy;
pub(crate) mod registry;
pub(crate) mod runtime;
pub mod slack;
pub mod telegram;
#[cfg(test)]
pub(crate) mod testing;
pub(crate) mod webhook;

pub use intake::Intake;
