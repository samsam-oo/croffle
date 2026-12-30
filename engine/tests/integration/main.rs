//! Engine integration tests over real TCP and a real PostgreSQL cluster.
//!
//! Database-backed tests need `DATABASE_URL` pointing at an isolated,
//! disposable cluster whose role may create databases. Each test creates and
//! drops its own database, usually a copy of a migrated template that stays
//! in the cluster. A missing `DATABASE_URL` fails those tests; they are never
//! skipped. The ingress tests serve a probe router and the web UI tests a
//! router whose database is never reached; neither needs one.

mod accounts;
mod agent_channel;
mod ai;
mod ai_connect;
mod ai_data;
mod ai_login;
mod ai_tools;
mod api;
mod auth;
mod binary;
mod calendar;
mod channel_connections;
mod channel_settings;
mod channels;
mod chat;
mod chat_images;
mod chat_upgrade;
mod connect;
mod connect_upgrade;
mod document_ai;
mod documents;
mod events;
mod explorer;
mod fakes;
mod guests;
mod history_tools;
mod http;
mod inbox;
mod ingress;
mod mcp;
mod message_search;
mod nodes;
mod notifications;
mod organize;
mod people;
mod profile;
mod profile_library;
mod recall_quality;
mod schedules;
mod settings;
mod skills;
mod socket;
mod support;
mod telemetry;
#[path = "../../src/test_database.rs"]
mod test_database;
mod titles;
mod usage;
mod viewer;
mod web;
