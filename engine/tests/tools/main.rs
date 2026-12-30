//! What the tool calls of a bot do: approvals, nodes, browser, MCP servers,
//! schedules, saved logins and history.
//!
//! One of the engine's integration test binaries; `support` says what each
//! needs.

mod ai_tools;
mod history_tools;

#[path = "../support/fakes.rs"]
pub mod fakes;
#[path = "../support/mod.rs"]
pub mod support;
