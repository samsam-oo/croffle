//! The tools that a chat turn of the croffle engine calls, with their
//! approvals. The two that need the whole engine come in through
//! [`ai::tools::Engine`].

pub mod ai {
    pub mod tools {
        mod base;

        pub use base::*;

        pub mod access;
        pub mod asking;
        pub mod bots;
        pub mod browser;
        pub mod channel;
        pub mod command_secret;
        pub mod files;
        pub mod focus;
        pub mod history;
        pub mod ideas;
        pub mod images;
        pub mod job;
        pub mod manual;
        pub mod mcp;
        pub mod nodes;
        pub mod notify;
        mod origin;
        pub mod reactions;
        pub mod room;
        pub mod schedule;
        pub mod secret_input;
        pub mod shell;
        pub mod skill;
        pub mod streak;
        pub mod task;
        pub mod thread;
    }

    pub use croffle_engine_ai::ai::*;
}

pub mod script;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

use croffle_engine_channels::{channels, guides};
use croffle_engine_core::*;
use croffle_engine_records::{chat, documents};
use croffle_engine_services::{integrations, mcp, names, nodes, services, vault};
