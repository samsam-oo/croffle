//! The chat platforms of the croffle engine: Slack, Discord, Telegram, and
//! webhooks, the connections to them with their rules and sealed secrets, and
//! the messages kept to be quoted. What a message starts is the engine's to
//! decide ([`channels::Inbox`]).

pub mod guides;

pub mod channels {
    mod base;

    pub use base::*;

    pub mod commands;
    pub mod directory;
    pub mod discord;
    pub mod history;
    pub mod kept;
    #[cfg(any(test, feature = "testing"))]
    pub mod mocks;
    pub mod platform;
    pub mod policy;
    pub mod registry;
    pub mod slack;
    pub mod telegram;
    pub mod webhook;
}

#[cfg(any(test, feature = "testing"))]
use croffle_engine_core::home;
use croffle_engine_core::{
    Fault, accounts, auth, db, events, guard, json, outbound, risk, settings, text,
};
#[cfg(test)]
use croffle_engine_core::{http, ingress, server};
use croffle_engine_services::{mcp, secrets};
