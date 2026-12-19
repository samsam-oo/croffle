//! Engine integration tests over real TCP and a real PostgreSQL cluster.
//!
//! Database-backed tests need `DATABASE_URL` pointing at an isolated,
//! disposable cluster whose role may create databases. Each test creates and
//! drops its own database. A missing `DATABASE_URL` fails those tests; they
//! are never skipped. The ingress tests serve a probe router and need no
//! database.

mod binary;
mod http;
mod ingress;
mod support;
