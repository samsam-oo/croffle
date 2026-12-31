//! The tools of a chat turn. [`base`] runs a call; [`manage`] and [`friends`]
//! are the two that need the whole engine.

mod access;
pub(crate) mod asking;
mod base;
mod bots;
pub(super) mod browser;
mod channel;
mod command_secret;
mod files;
mod focus;
mod friends;
mod history;
pub(crate) mod ideas;
mod images;
mod job;
pub(crate) mod manage;
pub mod manual;
pub(super) mod mcp;
mod nodes;
mod notify;
mod room;
pub(crate) mod schedule;
pub(crate) mod secret_input;
mod shell;
pub(crate) mod skill;
mod streak;
mod task;
pub(crate) mod thread;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};

pub use base::*;

use crate::Fault;
use crate::auth::Auth;

struct Whole;

impl Engine for Whole {
    fn manage<'a>(
        &self,
        context: &'a Context<'a>,
        request: Map<String, Value>,
    ) -> BoxFuture<'a, Result<String, Fault>> {
        Box::pin(manage::execute(context, request))
    }

    fn friends<'a>(
        &self,
        context: &'a Context<'a>,
        focus: &'a Focus,
        auth: &'a Auth,
        op: &'a str,
        request: Value,
    ) -> BoxFuture<'a, Result<Value, Fault>> {
        Box::pin(friends::execute(context, focus, auth, op, request))
    }
}

/// Lets the tools reach the workspaces of this process.
pub(crate) fn attach_engine() {
    attach(&Whole);
}
