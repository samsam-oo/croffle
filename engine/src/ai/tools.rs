//! The two tools of a chat turn that need the whole engine, and the cards with
//! which the engine itself asks.

mod friends;
pub(crate) mod manage;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};

pub use croffle_engine_tools::ai::tools::*;

use crate::Fault;
use crate::accounts::Workspaces as _;
use crate::auth::Auth;
use crate::db::PgPool;
use crate::people::questions;
use crate::services::Services;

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

    fn cards<'a>(&self, pool: &'a PgPool) -> BoxFuture<'a, Result<Vec<asking::Card>, Fault>> {
        Box::pin(questions::cards(pool))
    }

    fn answer<'a>(
        &self,
        state: &'a Services,
        device: i64,
        card: &'a str,
        confirmed: bool,
    ) -> BoxFuture<'a, Result<(), Fault>> {
        Box::pin(async move {
            let state = state.accounts.state()?;
            questions::answer(&state, device, card, confirmed).await
        })
    }
}

/// Lets the tools reach the workspaces of this process.
pub(crate) fn attach_engine() {
    attach(&Whole);
}
