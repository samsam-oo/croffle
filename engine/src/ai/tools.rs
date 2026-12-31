//! The two tools of a chat turn that need the whole engine.

mod friends;
pub(crate) mod manage;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};

pub use croffle_engine_tools::ai::tools::*;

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
