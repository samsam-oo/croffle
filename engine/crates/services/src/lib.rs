//! What the croffle engine reaches outside itself, but for its AI and the
//! chat platforms: the MCP servers bots may use with their sign-ins, password
//! managers and the vault, paired nodes with their screens and browsers, and
//! integration providers. And the engine's secret key, which seals what they
//! store.

pub mod integrations;
pub mod mcp;
pub mod names;
pub mod nodes;
pub mod secrets;
pub mod services;
pub mod vault;

#[cfg(test)]
use croffle_engine_core::server;
use croffle_engine_core::{
    Fault, accounts, api, auth, changes, db, events, guard, home, hosts, http, ingress, node_wire,
    outbound, risk, settings, state,
};
