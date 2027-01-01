//! The turn that answers a question of a friend or a shared room: the owner's
//! bot with every tool of its private chat, under the same settings and
//! approvals.
//!
//! It runs on a leased turn ([`Turn`]) of a hidden chat, one per room and bot
//! (`croffle.people_sessions`), for the owner's device that connected last.
//! Of its events devices see only what a channel conversation shows: its
//! approvals and questions, among the channel approvals. The room gets the
//! final answer that [`super::ai`] checks, and before it only what
//! [`super::parts`] shows. It has no place for a picture: one the model makes
//! itself is only told of.
//!
//! Once the model began a reply ([`ai::replying`]), its text is for the room:
//! a tool call or another message after that ends the answer.
//!
//! Somebody else, or another bot, started it, and nobody watches it. So it is
//! the root of a chain ([`chain`]), a command that keeps failing alike ends
//! it, and a room gets at most [`MAX_HOURLY`] such turns an hour. The caller
//! drops it once the question may no longer be answered.

use std::collections::HashMap;
use std::pin::pin;
use std::time::Duration;

use crate::ai::review::{Attached, Continuation, PeopleTurn};
use crate::db::PgPool;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use sqlx::{PgExecutor, Postgres, Transaction};
use tokio::sync::mpsc;
use tokio::time::{self, Instant, MissedTickBehavior};

use super::parts::{PACE, Parts};
use super::{Local, Timeline, ai, edits};
use crate::Fault;
use crate::ai::tools::Loss;
use crate::ai::{Piece, tools};
use crate::chat::channel::Turn;
use crate::chat::runaway::{Limits, Verdict};
use crate::chat::{MAX_TURN, chain, tree};
use crate::http::AppState;
use crate::nodes::ToolOutput;

/// Most turns of one room that begin within [`WINDOW`].
const MAX_HOURLY: i64 = 60;
const WINDOW: Duration = Duration::from_secs(60 * 60);
/// Longest text of an answer, in bytes; what may be posted is far shorter.
const MAX_ANSWER: usize = 32 * 1024;
/// How often a turn looks whether it may go on.
const POLL: Duration = Duration::from_secs(1);

/// Counts a turn of `room`; `false` for one too many. The caller holds the
/// room's row.
pub(super) async fn admit(tx: &mut Transaction<'_, Postgres>, room: &str) -> Result<bool, Fault> {
    sqlx::query(
        "DELETE FROM croffle.people_turns \
         WHERE room = $1 AND started_at <= now() - make_interval(secs => $2)",
    )
    .bind(room)
    .bind(WINDOW.as_secs_f64())
    .execute(&mut **tx)
    .await?;
    let counted = sqlx::query(
        "INSERT INTO croffle.people_turns (room) SELECT $1 \
         WHERE (SELECT count(*) FROM croffle.people_turns WHERE room = $1) < $2",
    )
    .bind(room)
    .bind(MAX_HOURLY)
    .execute(&mut **tx)
    .await?;
    Ok(counted.rows_affected() == 1)
}

/// What a turn answers: its text after the last tool call, not yet checked, and
/// why a picture its model made, or tried to make, itself is not there.
pub(super) type Said = (String, Option<Loss>);

#[derive(Serialize, Deserialize)]
struct Saved {
    provider: Continuation,
    question: String,
    scope: [u8; 32],
}

fn scope(local: &Local) -> Result<[u8; 32], Fault> {
    // Edits and deletions are append-only, including those for old batches.
    let change = local
        .room
        .messages
        .iter()
        .rev()
        .find(|m| matches!(m.kind.as_str(), edits::EDIT | edits::DELETE))
        .map(|m| &m.id);
    let bytes = serde_json::to_vec(&(
        local.revision,
        local.local_policy,
        &local.me,
        local.room.direct,
        &local.room.members,
        &local.room.title,
        change,
    ))
    .map_err(|_| Fault::Invalid)?;
    Ok(crate::auth::digest(&bytes))
}

// Consume before the CLI can append anything, even if it never returns.
// A cancelled turn, malformed answer or private proposal must not become
// model history on a later question.
async fn take(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    local: &Local,
    scope: [u8; 32],
) -> Result<Option<Continuation>, Fault> {
    let saved: Option<Json<Saved>> = sqlx::query_scalar(
        "SELECT continuation FROM croffle.people_sessions \
         WHERE session_id = $1 FOR UPDATE",
    )
    .bind(session)
    .fetch_one(&mut **tx)
    .await?;
    let Some(Json(saved)) = saved else {
        return Ok(None);
    };
    sqlx::query("UPDATE croffle.people_sessions SET continuation = NULL WHERE session_id = $1")
        .bind(session)
        .execute(&mut **tx)
        .await?;
    let posted = saved.scope == scope
        && local.room.messages.iter().rev().any(|m| {
            m.kind == "reply"
                && m.via_bot
                && m.author == local.me
                && m.reply_to.as_ref() == Some(&saved.question)
        });
    Ok(posted.then_some(saved.provider))
}

/// Runs `prompt` with what is `attached` as a turn of `bot` in its hidden chat.
pub(super) async fn run(
    state: &AppState,
    local: &Local,
    bot: i64,
    question: &str,
    (prompt, attached): (&str, Attached),
    parts: &mut Parts,
) -> Result<ai::Answer, Fault> {
    let device = device(&state.pool).await?;
    let session = session(&state.pool, &local.room, bot).await?;
    let turn = begin(state, device, bot, session).await?;
    let result = async {
        let mut tx = state.pool.begin().await?;
        let id = turn.context(&tools::Call::default()).turn;
        chain::started(&mut tx, id, None, chain::Step::Next).await?;
        let scope = scope(local)?;
        let previous = take(&mut tx, session, local, scope).await?;
        tx.commit().await?;
        let asked = (prompt, attached, previous);
        let (answer, next) =
            time::timeout(MAX_TURN, drive(state, &turn, asked, local, question, parts))
                .await
                .map_err(|_| Fault::Unavailable)??;
        if let Some(provider) = next {
            sqlx::query(
                "UPDATE croffle.people_sessions SET continuation = $3 \
                 WHERE session_id = $1 AND EXISTS (SELECT FROM croffle.sessions \
                     WHERE id = $1 AND ai_turn = $2 AND NOT cancel_requested)",
            )
            .bind(session)
            .bind(id)
            .bind(Json(Saved {
                provider,
                question: question.to_owned(),
                scope,
            }))
            .execute(&state.pool)
            .await?;
        }
        Ok(answer)
    }
    .await;
    turn.finish(result.as_ref().map(|_| ()).map_err(|fault| *fault))
        .await?;
    result
}

/// The owner's device the turn acts for. Sharing a bot or joining a room is
/// stored without one, and it might be gone by now.
pub(super) async fn device<'e>(db: impl PgExecutor<'e>) -> Result<i64, Fault> {
    sqlx::query_scalar(
        "SELECT id FROM croffle.devices WHERE kind = 'device' \
         ORDER BY last_connected_at DESC NULLS LAST, id DESC LIMIT 1",
    )
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Unauthorized)
}

/// The hidden chat of `bot` for `room`, created for the first question.
async fn session(pool: &PgPool, room: &Timeline, bot: i64) -> Result<i64, Fault> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT FROM croffle.people_rooms WHERE id = $1 FOR UPDATE")
        .bind(&room.id)
        .execute(&mut *tx)
        .await?;
    let known: Option<i64> = sqlx::query_scalar(
        "SELECT session_id FROM croffle.people_sessions WHERE room = $1 AND bot_id = $2",
    )
    .bind(&room.id)
    .bind(bot)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(session) = known {
        return Ok(session);
    }
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, $2, true) RETURNING id",
    )
    .bind(bot)
    .bind(title(room))
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO croffle.people_sessions (room, bot_id, session_id) VALUES ($1, $2, $3)",
    )
    .bind(&room.id)
    .bind(bot)
    .bind(session)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(session)
}

/// What Schedules calls the place of a schedule made there: the part before
/// the last dot, as for a channel conversation. A private exchange stays
/// unnamed.
fn title(room: &Timeline) -> String {
    const KIND: &str = " · Shared chat";
    let name = if room.direct { "Friend" } else { &room.title };
    let kept = tree::MAX_TITLE_CHARS - KIND.chars().count();
    name.chars()
        .take(kept)
        .map(|c| if c.is_control() { ' ' } else { c })
        .chain(KIND.chars())
        .collect()
}

/// Starts the turn once no other one, such as a schedule's, has the chat. The
/// caller gives up when the question may no longer be answered.
async fn begin(state: &AppState, device: i64, bot: i64, session: i64) -> Result<Turn, Fault> {
    let deadline = Instant::now() + MAX_TURN;
    loop {
        match Turn::start(state, device, bot, session, None).await {
            Err(Fault::Conflict) if Instant::now() < deadline => time::sleep(POLL).await,
            started => return started,
        }
    }
}

async fn drive(
    state: &AppState,
    turn: &Turn,
    (prompt, attached, previous): (&str, Attached, Option<Continuation>),
    local: &Local,
    question: &str,
    parts: &mut Parts,
) -> Result<(ai::Answer, Option<Continuation>), Fault> {
    let call = tools::Call::default();
    let context = turn.context(&call);
    let (pieces, mut rx) = mpsc::channel(1);
    let people = PeopleTurn {
        pool: context.pool,
        bot: context.bot,
        session: context.session,
        turn: context.turn,
        approval_mode: context.approval_mode,
        previous,
    };
    let live = parts.streams();
    let ai = &state.ai;
    let private = local.room.direct;
    parts.show(state, local, "").await?;
    let mut run = pin!(ai.run_people(people, prompt, attached, private, live, pieces));
    let focus = tools::Focus::guarding(tools::repeat_stop());
    let mut limits = Limits::new(Instant::now());
    let mut text = String::new();
    // Why the latest picture of the model is missing, and those the CLI is
    // making, by its own names.
    let mut lost = None;
    let mut drawings = HashMap::new();
    let mut finished = None;
    let mut poll = time::interval(POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut pace = time::interval(PACE);
    pace.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            result = &mut run, if finished.is_none() => finished = Some(result),
            piece = rx.recv() => match piece {
                Some(Piece::Text(part)) => {
                    if text.len() + part.len() > MAX_ANSWER {
                        return Err(Fault::Invalid);
                    }
                    text.push_str(&part);
                }
                Some(
                    Piece::Another
                    | Piece::Tool { .. }
                    | Piece::Web { .. }
                    | Piece::Drawing { .. }
                    | Piece::Drawn { .. },
                ) if ai::replying(&text) => return Err(Fault::Forbidden),
                Some(Piece::Another) => text.clear(),
                Some(Piece::Tool { action, reply }) => {
                    // What came before are working notes, no answer.
                    text.clear();
                    match limits.arrived(Instant::now()) {
                        Verdict::Run => {}
                        Verdict::Refuse => {
                            let _ = reply.send(Err(Fault::Runaway.into()));
                            continue;
                        }
                        Verdict::End => return Err(turn.overrun(&limits)),
                    }
                    // Stop the provider here: no later text can echo a private draft.
                    if let Some(args) = action.trim().strip_prefix("/ask_owner")
                        && (args.is_empty() || args.starts_with(char::is_whitespace))
                    {
                        turn.check().await?;
                        super::transport::authorize_audience(state, local, context.bot).await?;
                        return ai::ask_owner(args.trim()).map(|answer| (answer, None));
                    }
                    let tool = category(&action);
                    let step = parts.start(tool);
                    let result = {
                        let room = tools::reactions::Room { id: &local.room.id, question };
                        let mut call = pin!(execute((state, local), turn, room, &focus, &mut limits, &action));
                        loop {
                            tokio::select! {
                                result = &mut call => break result,
                                _ = pace.tick() => parts.show(state, local, &text).await?,
                            }
                        }
                    };
                    parts.finish(step, tool, result.is_ok());
                    if limits.repeated(focus.repeated()) {
                        return Err(turn.overrun(&limits));
                    }
                    let _ = reply.send(limits.finished(tools::identity(&action), result));
                }
                Some(Piece::Web { label, failed }) => {
                    text.clear();
                    if limits.web_ran(Instant::now()) {
                        return Err(turn.overrun(&limits));
                    }
                    let outcome = (!failed).then_some(()).ok_or(Fault::Unavailable);
                    turn.web(&label, outcome).await?;
                    let step = parts.start("/web");
                    parts.finish(step, "/web", !failed);
                }
                Some(Piece::Drawing { id }) => {
                    text.clear();
                    drawings.insert(id, (turn.drawing().await?, parts.start("/images")));
                }
                Some(Piece::Drawn { id, made }) => {
                    text.clear();
                    let (drawing, step) = match drawings.remove(&id) {
                        Some(drawing) => drawing,
                        None => (turn.drawing().await?, parts.start("/images")),
                    };
                    turn.drawn(&drawing, &made).await?;
                    parts.finish(step, "/images", made.is_ok());
                    lost = Some(match made {
                        Ok(_) => Loss::Nowhere,
                        Err(unmade) => Loss::Unmade(unmade.why),
                    });
                }
                // A room holds only text.
                Some(Piece::Images(_) | Piece::Fallback(_) | Piece::Ended) => {}
                // Nothing steers this turn.
                Some(Piece::Steered(_)) => return Err(Fault::Forbidden),
                None => {
                    let next = match finished {
                        Some(result) => result?,
                        None => run.await?,
                    };
                    return Ok((ai::parse(&(text, lost))?, next));
                }
            },
            _ = pace.tick() => parts.show(state, local, &text).await?,
            _ = poll.tick() => turn.check().await?,
        }
    }
}

/// Only fixed tool names leave the hidden chat. Even a malformed verb or
/// node selector may contain private input.
fn category(action: &str) -> &str {
    let verb = action.split_whitespace().next().unwrap_or_default();
    match verb.split('@').next().unwrap_or_default() {
        name @ ("/doc" | "/thread" | "/history" | "/files" | "/task" | "/schedule" | "/skill"
        | "/nodes" | "/job" | "/acp" | "/bots" | "/notify" | "/friends" | "/mcp"
        | "/discord" | "/slack" | "/webhook" | "/manage" | "/reaction" | "/secrets"
        | "/ask" | "/images" | "/browser" | "/room" | "/computer" | "/run" | "/read"
        | "/write" | "/say" | "/react" | "/recent") => name,
        _ => "/tool",
    }
}

/// Runs one tool call while the turn may go on, however long it waits for its
/// place in the pace of `limits` or for a device.
async fn execute(
    (state, local): (&AppState, &Local),
    turn: &Turn,
    room: tools::reactions::Room<'_>,
    focus: &tools::Focus,
    limits: &mut Limits,
    action: &str,
) -> Result<ToolOutput, Fault> {
    turn.check().await?;
    let call = tools::Call::default();
    let context = tools::Context {
        reaction_room: Some(room),
        ..turn.context(&call)
    };
    let mut execute = pin!(async {
        limits.paced().await;
        if action.split_whitespace().next() == Some("/reaction") {
            super::transport::authorize_audience(state, local, context.bot).await?;
            if local.room.direct {
                let question = local
                    .room
                    .messages
                    .iter()
                    .find(|message| message.id == room.question)
                    .ok_or(Fault::Forbidden)?;
                if question.kind != "message"
                    || question.author == local.me
                    || question.target.as_deref() != Some(local.me.as_str())
                    || question.target_bot.is_some_and(|bot| bot != context.bot)
                {
                    return Err(Fault::Forbidden);
                }
            }
        }
        tools::execute(&context, focus, action).await
    });
    let mut poll = time::interval(POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            result = &mut execute => return result,
            _ = poll.tick() => turn.check().await?,
        }
    }
}
