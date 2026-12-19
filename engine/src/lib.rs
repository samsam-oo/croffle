//! croffle engine library: configuration, database, HTTP, and server
//! plumbing used by the `croffle-engine` binary and its tests.

pub mod config;
pub mod db;
pub mod healthcheck;
pub mod http;
pub mod ingress;
pub mod logging;
pub mod server;
