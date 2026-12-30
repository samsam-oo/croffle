//! The engine as a service: the executable, HTTP and its listener, pairing,
//! settings, nodes and their screens, notifications, and connected services.
//!
//! One of the engine's integration test binaries; `support` says what each
//! needs.

mod api;
mod auth;
mod binary;
mod channel_connections;
mod channel_settings;
mod connect;
mod connect_upgrade;
mod http;
mod ingress;
mod mcp;
mod nodes;
mod notifications;
mod rpc;
mod settings;
mod skills;
mod telemetry;
mod viewer;
mod web;

#[path = "../support/fakes.rs"]
pub mod fakes;
#[path = "../support/mod.rs"]
pub mod support;
