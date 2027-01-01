//! What the croffle engine keeps of chats and what its bots know: the chat
//! list, rooms, notices, jobs and handoffs between bots, and the documents
//! with their search, profiles and skills. What answers a chat is above.

pub mod chat {
    mod common;

    pub use common::*;
    pub use decision::Action;

    pub mod acp;
    pub mod archived;
    pub mod auto_organize;
    pub mod branch;
    pub mod chain;
    pub mod decision;
    pub mod due;
    pub mod files;
    pub mod handoff;
    pub mod hidden;
    pub mod import;
    pub mod job;
    pub mod mentions;
    pub mod notice;
    pub mod preferences;
    pub mod provenance;
    pub mod quote;
    pub mod reactions;
    pub mod recovery;
    pub mod reply;
    pub mod room;
    pub mod search;
    pub mod tree;
    pub mod waits;
}

pub mod documents {
    mod base;

    pub use base::*;

    pub mod embeddings;
    pub mod import;
    pub mod notes;
    pub mod profile;
    pub mod search;
    pub mod skills;
    pub mod store;
}

use croffle_engine_core::*;
use croffle_engine_services::{mcp, nodes, services};
