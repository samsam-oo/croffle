//! What people see and share: accounts, chats and their pictures, the Inbox,
//! friends, linked rooms, profiles and usage.
//!
//! One of the engine's integration test binaries; `support` says what each
//! needs.

mod accounts;
mod archived;
mod bot_waits;
mod channels;
mod chat;
mod chat_images;
mod chat_upgrade;
mod events;
mod explorer;
mod guests;
mod inbox;
mod message_search;
mod organize;
mod people;
mod profile;
mod profile_library;
mod rls;
mod socket;
mod usage;

#[path = "../support/fakes.rs"]
pub mod fakes;
#[path = "../support/mod.rs"]
pub mod support;
