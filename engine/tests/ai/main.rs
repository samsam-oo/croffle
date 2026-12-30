//! The AI side: vendor accounts and sign-in, turns against the fake CLIs,
//! documents and what bots learn, and schedules with the turns they start.
//!
//! One of the engine's integration test binaries; `support` says what each
//! needs.

mod agent_channel;
mod ai;
mod ai_connect;
mod ai_data;
mod ai_login;
mod calendar;
mod document_ai;
mod documents;
mod recall_quality;
mod schedules;
mod titles;

#[path = "../support/fakes.rs"]
pub mod fakes;
#[path = "../support/mod.rs"]
pub mod support;
