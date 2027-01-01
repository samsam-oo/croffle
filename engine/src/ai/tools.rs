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

    fn reaction<'a>(
        &self,
        context: &'a Context<'a>,
        target: Option<&'a str>,
        emoji: &'a str,
        on: bool,
    ) -> BoxFuture<'a, Result<(), Fault>> {
        Box::pin(async move {
            let accounts = crate::accounts::for_pool(context.pool).ok_or(Fault::Unavailable)?;
            let state = accounts.state()?;
            if let Some(room) = context.reaction_room {
                let bound: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM croffle.people_sessions \
                     WHERE session_id = $1 AND bot_id = $2 AND room = $3)",
                )
                .bind(context.session)
                .bind(context.bot)
                .bind(room.id)
                .fetch_one(context.pool)
                .await?;
                if !bound {
                    return Err(Fault::Forbidden);
                }
                crate::people::edits::react_as_bot(
                    &state,
                    context.device,
                    room.id,
                    context.bot,
                    target.unwrap_or(room.question),
                    emoji,
                    on,
                )
                .await
            } else {
                let cursor = match target {
                    Some(cursor) => cursor.parse::<i64>().map_err(|_| Fault::Invalid)?,
                    None => context.question_cursor.ok_or(Fault::Forbidden)?,
                };
                croffle_engine_records::chat::reactions::react(
                    &state,
                    context.device,
                    context.session,
                    Some(context.bot),
                    cursor,
                    emoji,
                    on,
                )
                .await
            }
        })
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
