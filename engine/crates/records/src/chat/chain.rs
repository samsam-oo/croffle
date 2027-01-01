//! Limits on work that automatic turns start by themselves
//! (`croffle.turn_chains`, migration 0145).
//!
//! Any turn may schedule, hand work to other bots, and wake other chats, and
//! each of these starts further turns that may do the same. Nobody watches
//! most of them, so every automatic turn knows its *depth*, the number of such
//! steps since a person's message or since a repeating schedule started it,
//! and its *root*, the turn where that began. An automatic turn may start more
//! ([`extend`]) only below [`MAX_DEPTH`], and all automatic turns of one root
//! start at most [`MAX_STARTED`] things together. What a person's own turn
//! starts is not counted here; the limits of schedules, handoffs, and notices
//! hold for it as for every turn.
//!
//! - Bot work, its report, a waking notice, and a schedule that happens once
//!   are one step deeper than the turn that asked for them ([`Step::Next`]).
//! - Each run of a repeating schedule is a root of its own, or it would stop
//!   for good at some point. It keeps its depth ([`Step::Repeat`]), so
//!   schedules made by runs of schedules end too, and [`own_schedules`] bounds
//!   how many of them there are at once.
//! - The end of a background command goes on with the turn that started it
//!   ([`Step::Same`]): building and then testing is one piece of work, at any
//!   depth. As that adds no depth, each command an automatic turn starts counts
//!   for its root ([`extend_command`]), or a command and the turn at its end
//!   could go on for good.
//! - Members that a turn brings in answer the same event in its place
//!   ([`joined`]) and bring in nobody themselves.
//! - A question from a friend or a shared room is a root of its own, one step
//!   deep: a bot may have asked it ([`crate::people`]). So is what came of a
//!   question to a friend's bot ([`super::handoff`]): each such question was
//!   approved by a person, and what follows from the answer goes back to it.

use sqlx::{PgConnection, Postgres, Transaction};

use crate::Fault;

/// Depth at which an automatic turn may start nothing more.
pub const MAX_DEPTH: i16 = 4;
/// Most schedules, bot jobs, waking notices, and background commands all
/// automatic turns of one root start.
pub(crate) const MAX_STARTED: i32 = 24;
/// In place of [`MAX_DEPTH`] for what adds no depth.
const ANY_DEPTH: i16 = i16::MAX;

/// How an automatic turn follows from the turn that asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Next,
    Repeat,
    Same,
}

/// Records the place of the automatic turn `turn`, which `source` asked for;
/// `None` when no turn did, but a device, a friend, or a bot or webhook in a
/// channel.
pub async fn started(
    tx: &mut Transaction<'_, Postgres>,
    turn: i64,
    source: Option<i64>,
    step: Step,
) -> Result<(), Fault> {
    sqlx::query(concat!(
        "INSERT INTO croffle.turn_chains (turn, root, depth, memory_restricted) \
         SELECT $1, CASE WHEN $3 THEN $1 ELSE coalesce(c.root, $2, $1) END, \
                coalesce(c.depth, 0) + $4, CASE WHEN $2::bigint IS NOT NULL THEN ",
        crate::forbids_memory!("$2"),
        " END FROM (SELECT 1) one LEFT JOIN croffle.turn_chains c ON c.turn = $2",
    ))
    .bind(turn)
    .bind(source)
    .bind(step == Step::Repeat)
    .bind(i16::from(step != Step::Same))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Puts `turns`, whose bots `caller` brought in, where `caller` is; nowhere
/// when that is a person's turn.
pub async fn joined(
    tx: &mut Transaction<'_, Postgres>,
    caller: i64,
    turns: &[i64],
) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.turn_chains (turn, root, depth) \
         SELECT t.turn, c.root, c.depth \
         FROM croffle.turn_chains c, unnest($2::bigint[]) t (turn) WHERE c.turn = $1",
    )
    .bind(caller)
    .bind(turns)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// `Limited` when [`extend`] would now refuse `items` things that `turn`
/// starts. It counts nothing: this only spares the user a question about what
/// could not run.
pub async fn check(db: &mut PgConnection, turn: i64, items: usize) -> Result<(), Fault> {
    room(db, turn, items, MAX_DEPTH).await
}

/// [`check`] for [`extend_command`].
pub async fn check_command(db: &mut PgConnection, turn: i64) -> Result<(), Fault> {
    room(db, turn, 1, ANY_DEPTH).await
}

async fn room(db: &mut PgConnection, turn: i64, items: usize, end: i16) -> Result<(), Fault> {
    let items = i32::try_from(items).map_err(|_| Fault::Limited)?;
    let full: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.turn_chains c \
             LEFT JOIN croffle.chain_roots r ON r.root = c.root \
             WHERE c.turn = $1 AND (c.depth >= $2 OR coalesce(r.started, 0) + $4 > $3))",
    )
    .bind(turn)
    .bind(end)
    .bind(MAX_STARTED)
    .bind(items)
    .fetch_one(db)
    .await?;
    if full { Err(Fault::Limited) } else { Ok(()) }
}

/// Counts `items` things that `turn` starts in `tx`; `Limited` for an
/// automatic turn that is too deep or whose root has started too many. A
/// person's turn always may.
pub async fn extend(
    tx: &mut Transaction<'_, Postgres>,
    turn: i64,
    items: usize,
) -> Result<(), Fault> {
    count(tx, turn, items, MAX_DEPTH).await
}

/// [`extend`] by a background command, whose end is no step deeper: it counts
/// for the root at any depth.
pub async fn extend_command(tx: &mut Transaction<'_, Postgres>, turn: i64) -> Result<(), Fault> {
    count(tx, turn, 1, ANY_DEPTH).await
}

async fn count(
    tx: &mut Transaction<'_, Postgres>,
    turn: i64,
    items: usize,
    end: i16,
) -> Result<(), Fault> {
    let place: Option<(i64, i16)> =
        sqlx::query_as("SELECT root, depth FROM croffle.turn_chains WHERE turn = $1")
            .bind(turn)
            .fetch_optional(&mut **tx)
            .await?;
    let Some((root, depth)) = place else {
        return Ok(());
    };
    let items = i32::try_from(items).map_err(|_| Fault::Limited)?;
    if depth >= end || items > MAX_STARTED {
        return Err(Fault::Limited);
    }
    // The row is locked until commit, so concurrent starts count one after
    // another.
    let counted = sqlx::query(
        "INSERT INTO croffle.chain_roots AS r (root, started) VALUES ($1, $2) \
         ON CONFLICT (workspace_id, root) DO UPDATE SET started = r.started + $2 \
         WHERE r.started + $2 <= $3",
    )
    .bind(root)
    .bind(items)
    .bind(MAX_STARTED)
    .execute(&mut **tx)
    .await?;
    if counted.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Fault::Limited)
    }
}

/// `Limited` when the automatic turn `turn` of `bot` asks for a schedule while
/// `most` active ones of that bot were already made by automatic turns, in
/// whatever chats. The limit of each chat does not bound those made in chats
/// that runs opened. Only final while the caller holds the bot's row.
pub async fn own_schedules(
    db: &mut PgConnection,
    turn: i64,
    bot: i64,
    most: i64,
) -> Result<(), Fault> {
    let full: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.turn_chains WHERE turn = $1) \
            AND (SELECT count(*) FROM croffle.schedules s \
                 JOIN croffle.approvals a ON a.id = s.approval_id \
                 JOIN croffle.turn_chains c ON c.turn = a.ai_turn \
                 WHERE s.bot_id = $2) >= $3",
    )
    .bind(turn)
    .bind(bot)
    .bind(most)
    .fetch_one(db)
    .await?;
    if full { Err(Fault::Limited) } else { Ok(()) }
}
