//! The AI of the croffle engine: the accounts of the vendor CLIs, the models
//! and settings of each bot, what a turn tells the CLI and reads from it, and
//! what keeps long chats short. The tools a turn calls are above.

pub mod ai {
    mod base;

    pub use base::*;

    pub mod assist;
    pub mod catalog;
    pub mod claude;
    pub mod codex;
    pub mod compact;
    pub mod context;
    pub mod data;
    pub mod draw;
    pub mod group;
    pub mod helper;
    pub mod ledger;
    pub mod login;
    pub mod lookup;
    mod reactions;
    pub mod review;
    pub mod silence;
    pub mod state;
    pub mod steer;
    pub mod warm;
    pub mod web;
}

use croffle_engine_channels::{channels, guides};
use croffle_engine_core::*;
use croffle_engine_records::{chat, documents};
use croffle_engine_services::{names, nodes, services};
