//! The bots' AI: the vendor CLIs of the signed-in accounts and what a turn
//! gives them ([`base`]), and the tools they call ([`tools`]).

pub(crate) mod assist;
mod base;
pub(crate) mod catalog;
mod claude;
mod codex;
pub(crate) mod compact;
mod context;
pub mod data;
pub(crate) mod draw;
mod group;
pub mod helper;
pub(crate) mod ledger;
pub mod login;
pub(crate) mod lookup;
pub(crate) mod review;
pub mod state;
pub(crate) mod steer;
pub mod tools;
mod warm;
mod web;

pub use base::*;
