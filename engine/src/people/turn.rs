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

use crate::ai::review::{Attached, PeopleTurn};
use crate::db::PgPool;
use sqlx::{PgExecutor, Postgres, Transaction};
use tokio::sync::mpsc;
use tokio::time::{self, Instant, MissedTickBehavior};

use super::parts::{PACE, Parts};
use super::{Local, Timeline, ai};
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

/// Runs `prompt` with what is `attached` as a turn of `bot` in its hidden chat
/// for the room `local`, which sees `parts` of it meanwhile.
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
        tx.commit().await?;
        let asked = (prompt, attached);
        time::timeout(MAX_TURN, drive(state, &turn, asked, local, question, parts))
            .await
            .map_err(|_| Fault::Unavailable)?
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
    (prompt, attached): (&str, Attached),
    local: &Local,
    question: &str,
    parts: &mut Parts,
) -> Result<ai::Answer, Fault> {
    let call = tools::Call::default();
    let context = turn.context(&call);
    let (pieces, mut rx) = mpsc::channel(1);
    let people = PeopleTurn {
        pool: context.pool,
        bot: context.bot,
        session: context.session,
        turn: context.turn,
        approval_mode: context.approval_mode,
    };
    let live = parts.streams();
    let ai = &state.ai;
    let private = local.room.direct;
    let mut run = pin!(ai.run_people(&people, prompt, attached, private, live, pieces));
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
                        return ai::ask_owner(args.trim());
                    }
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
                }
                Some(Piece::Drawing { id }) => {
                    text.clear();
                    drawings.insert(id, turn.drawing().await?);
                }
                Some(Piece::Drawn { id, made }) => {
                    text.clear();
                    let drawing = match drawings.remove(&id) {
                        Some(drawing) => drawing,
                        None => turn.drawing().await?,
                    };
                    turn.drawn(&drawing, &made).await?;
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
                    match finished {
                        Some(result) => result?,
                        None => run.await?,
                    }
                    return ai::parse(&(text, lost));
                }
            },
            _ = pace.tick() => parts.show(state, local, &text).await?,
            _ = poll.tick() => turn.check().await?,
        }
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
