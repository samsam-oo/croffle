//! Engine integration tests over real TCP and a real PostgreSQL cluster.
//!
//! Database-backed tests need `DATABASE_URL` pointing at an isolated,
//! disposable cluster whose role may create databases. Each test creates and
//! drops its own database. A missing `DATABASE_URL` fails those tests; they
//! are never skipped. The ingress tests serve a probe router and the web UI
//! tests a router whose database is never reached; neither needs one.

mod ai;
mod api;
mod auth;
mod binary;
mod chat;
mod events;
mod http;
mod ingress;
mod nodes;
mod socket;
mod support;
mod viewer;
mod web;
