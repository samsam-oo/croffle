//! croffle engine library: configuration, database, HTTP, pairing, the
//! shared event log, the settings registry, chat, the AI engine (vendor CLIs
//! with their own logins), the remote MCP servers bots may use, the MCP
//! endpoint outside apps may use, optional integration providers, per-bot
//! documents with local semantic search and idle review, the secret guard,
//! the engine's secret key and the keys derived from it, the node link with
//! the screen and browser viewers, the live screenshots of a chat, the
//! pictures of its messages, typed app RPC and bounded media upgrades, the
//! served web UI, and the opt-in outbound
//! integrations (linked chat channels, notifications, telemetry) used by
//! the `croffle-engine` binary and its tests.

pub mod accounts;
pub mod ai;
pub mod api;
pub mod browser;
pub mod channels;
pub mod chat;
mod connect;
pub mod documents;
pub mod federation;
pub mod healthcheck;
pub mod http;
mod inbox;
pub mod logging;
pub mod notifications;
pub mod people;
pub mod rpc;
mod screenshots;
pub mod script;
pub mod socket;
pub mod telemetry;
#[cfg(test)]
mod tests;
pub(crate) mod usage;
pub mod viewer;
pub mod web;

use croffle_engine_channels::guides;
#[cfg(test)]
use croffle_engine_core::testing;
pub use croffle_engine_core::{
    Fault, auth, config, db, events, guard, ingress, node_wire, outbound, risk, server, settings,
    user_agent,
};
use croffle_engine_core::{
    approvals, changes, home, hosts, images, keywords, schedule_cron, state, text,
};
use croffle_engine_records::chat::files;
use croffle_engine_services::{integrations, mcp, names, services, vault};
pub use croffle_engine_services::{nodes, secrets};
