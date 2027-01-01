//! Withholds phone alerts while a computer that shows the same alert is in
//! use, until it had no input for the workspace's `phone_after` minutes.
//!
//! Devices report real input, not merely an open window. Input while a chat
//! or the Inbox was shown also confirms every earlier alert it covers, on
//! whatever device: a read mark does not, since a visible chat sets one with
//! nobody there. What is withheld is a row, not a task, so it takes no
//! delivery slot and survives a restart. Reports and chats are never logged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::db::PgPool;
use tokio::time::Instant;

use super::extras::Occurrence;
use super::policy::{self, Category, Topic, wants};
use super::{Cause, Due, content};
use crate::Fault;
use crate::http::AppState;

/// Oldest input a report can tell of.
const MAX_INPUT_AGE_MS: u32 = 60_000;

/// Whether a computer other than `$device` is in use and alerts for this
/// itself. Its own foreground view does not matter: it is in use either way.
/// A closed WebSocket counts only after 15 seconds, longer than a reload or
/// a short network failure takes.
macro_rules! covered {
    ($device:literal, $chat:literal, $category:literal) => {
        concat!(
            "EXISTS (SELECT FROM croffle.computer_inputs c \
                 JOIN croffle.devices d ON d.id = c.device_id \
                 WHERE c.device_id <> ",
            $device,
            " AND c.input_at > now() - make_interval(mins => \
                     (SELECT after_minutes::int FROM croffle.phone_alerts)) \
                 AND (c.disconnected_at IS NULL \
                     OR c.disconnected_at > now() - interval '15 seconds') \
                 AND ",
            wants!($chat, $category),
            ")"
        )
    };
}

/// Records input `ago` milliseconds before now. Only a computer that shows
/// notifications itself is `computer`; `view` is what the input was made in.
pub(super) async fn input(
    pool: &PgPool,
    device: i64,
    ago: u32,
    view: Option<&str>,
    computer: bool,
) -> Result<(), Fault> {
    if ago > MAX_INPUT_AGE_MS {
        return Err(Fault::Invalid);
    }
    let ago = i64::from(ago);
    if computer {
        sqlx::query(
            "INSERT INTO croffle.computer_inputs AS c (device_id, input_at) \
             SELECT id, now() - $2 * interval '1 millisecond' FROM croffle.devices WHERE id = $1 \
             ON CONFLICT (workspace_id, device_id) DO UPDATE \
             SET input_at = greatest(c.input_at, EXCLUDED.input_at), disconnected_at = NULL",
        )
        .bind(device)
        .bind(ago)
        .execute(pool)
        .await?;
    }
    if let Some(view) = view {
        // An alert on its way to the queue is checked again when it leaves.
        sqlx::query(
            "WITH seen AS ( \
                 INSERT INTO croffle.view_inputs AS v (device_id, view, input_at) \
                 SELECT id, $3, now() - $2 * interval '1 millisecond' \
                 FROM croffle.devices WHERE id = $1 \
                 ON CONFLICT (workspace_id, device_id, view) DO UPDATE \
                 SET input_at = greatest(v.input_at, EXCLUDED.input_at) \
                 RETURNING v.input_at \
             ) DELETE FROM croffle.phone_alert_holds h USING seen \
             WHERE ($3 = 'inbox' OR h.chat = $3) \
                 AND h.at_ms < floor(extract(epoch FROM seen.input_at) * 1000)",
        )
        .bind(device)
        .bind(ago)
        .bind(view)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Whether the phone alert must not be sent now: it was confirmed, or is
/// withheld from here on.
pub(super) async fn withheld(
    pool: &PgPool,
    due: &Due,
    cause: &Cause,
    topic: &Topic,
) -> Result<bool, Fault> {
    let (confirmed, covered): (bool, bool) = sqlx::query_as(concat!(
        "SELECT EXISTS (SELECT FROM croffle.view_inputs WHERE view IN ('inbox', $2) \
             AND floor(extract(epoch FROM input_at) * 1000) > $4), ",
        covered!("$1", "$2::text", "$3::text")
    ))
    .bind(due.device_id)
    .bind(topic.chat.as_deref())
    .bind(topic.category)
    .bind(topic.at_ms)
    .fetch_one(pool)
    .await?;
    if covered && !confirmed {
        keep(pool, due, cause, topic).await?;
    }
    Ok(confirmed || covered)
}

/// Queues a phone alert that found no free delivery slot, as if withheld.
pub(super) async fn queue(state: &AppState, due: &Due, cause: &Cause) -> Result<(), Fault> {
    let pool = &state.pool;
    match cause {
        Cause::Event(cursor) => match content::subject(state, *cursor, false, due.device_id).await?
        {
            Some(source) => keep(pool, due, cause, &source.topic()).await,
            None => Ok(()),
        },
        Cause::Inbox(item) => keep(pool, due, cause, &item.topic).await,
    }
}

async fn keep(pool: &PgPool, due: &Due, cause: &Cause, topic: &Topic) -> Result<(), Fault> {
    let (cursor, item) = match cause {
        Cause::Event(cursor) => (Some(*cursor), None),
        Cause::Inbox(item) => (None, Some(item.id.as_str())),
    };
    let slot = match (&topic.chat, topic.category, cause) {
        (Some(chat), Category::Replies | Category::Scheduled | Category::Posts, _) => chat.clone(),
        (_, _, Cause::Event(cursor)) => format!("event:{cursor}"),
        (_, _, Cause::Inbox(item)) => format!("item:{}", item.id),
    };
    // Attempts finish in any order: an older reply never replaces a newer.
    sqlx::query(
        "INSERT INTO croffle.phone_alert_holds AS h \
             (device_id, web_push, generation, slot, cursor, item, chat, category, at_ms) \
         SELECT device_id, web_push, generation, $4, $5, $6, $7, $8, $9 \
         FROM croffle.notifications WHERE device_id = $1 AND web_push = $2 AND generation = $3 \
         ON CONFLICT (workspace_id, device_id, web_push, slot) DO UPDATE \
         SET generation = EXCLUDED.generation, cursor = EXCLUDED.cursor, item = EXCLUDED.item, \
             category = EXCLUDED.category, at_ms = EXCLUDED.at_ms, held_at = EXCLUDED.held_at \
         WHERE h.generation <> EXCLUDED.generation \
             OR (h.at_ms, coalesce(h.cursor, 0)) <= (EXCLUDED.at_ms, coalesce(EXCLUDED.cursor, 0))",
    )
    .bind(due.device_id)
    .bind(due.web_push)
    .bind(&due.generation)
    .bind(slot)
    .bind(cursor)
    .bind(item)
    .bind(topic.chat.as_deref())
    .bind(topic.category)
    .bind(topic.at_ms)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Held {
    #[sqlx(flatten)]
    due: Due,
    cursor: Option<i64>,
    item: Option<String>,
    #[sqlx(flatten)]
    topic: Topic,
}

/// Takes up to `limit` alerts that no computer in use covers any more,
/// oldest first. Each goes to one engine only, which checks everything else
/// again before it sends.
pub(super) async fn release(
    pool: &PgPool,
    gateway: Option<&str>,
    web: &str,
    limit: usize,
) -> Result<Vec<(Due, Cause)>, Fault> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut held: Vec<Held> = sqlx::query_as(concat!(
        "WITH free AS ( \
             SELECT h.device_id, h.web_push, h.slot FROM croffle.phone_alert_holds h \
             JOIN croffle.notifications n USING (device_id, web_push) \
             WHERE n.scope = CASE WHEN n.web_push THEN $2::text ELSE $1::text END AND NOT ",
        covered!("h.device_id", "h.chat", "h.category"),
        " ORDER BY h.at_ms LIMIT $3 FOR UPDATE OF h SKIP LOCKED \
         ) DELETE FROM croffle.phone_alert_holds h USING free f \
         WHERE h.device_id = f.device_id AND h.web_push = f.web_push AND h.slot = f.slot \
         RETURNING h.device_id, h.web_push, h.generation, true AS push_only, \
             h.cursor, h.item, h.chat, h.category, h.at_ms"
    ))
    .bind(gateway)
    .bind(web)
    .bind(limit as i64)
    .fetch_all(pool)
    .await?;
    held.sort_unstable_by_key(|held| held.topic.at_ms);
    Ok(held
        .into_iter()
        .filter_map(|held| {
            let cause = match (held.cursor, held.item) {
                (Some(cursor), _) => Cause::Event(cursor),
                (None, id) => Cause::Inbox(Arc::new(Occurrence::held(id?, held.topic))),
            };
            Some((held.due, cause))
        })
        .collect())
}

/// Input is kept longer than any alert that it could confirm.
pub(super) async fn sweep(pool: &PgPool) -> Result<(), Fault> {
    for expired in [
        "DELETE FROM croffle.phone_alert_holds WHERE held_at < now() - interval '24 hours'",
        "DELETE FROM croffle.computer_inputs WHERE input_at < now() - interval '48 hours'",
        "DELETE FROM croffle.view_inputs WHERE input_at < now() - interval '48 hours'",
    ] {
        sqlx::query(expired).execute(pool).await?;
    }
    Ok(())
}

/// The WebSockets of this process by device. Only the notification worker
/// writes them down, so a close and a reconnect are never stored in the
/// wrong order.
#[derive(Default)]
pub(super) struct Presence(Mutex<Sockets>);

#[derive(Default)]
struct Sockets {
    open: HashMap<i64, usize>,
    /// When the last one closed, until that is stored.
    closed: HashMap<i64, Instant>,
}

impl Presence {
    fn sockets(&self) -> MutexGuard<'_, Sockets> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn open(&self, device: i64) {
        let mut sockets = self.sockets();
        *sockets.open.entry(device).or_default() += 1;
        sockets.closed.remove(&device);
    }

    pub(super) fn close(&self, device: i64) {
        let mut sockets = self.sockets();
        if let Some(count) = sockets.open.get_mut(&device) {
            *count -= 1;
            if *count == 0 {
                sockets.open.remove(&device);
                sockets.closed.insert(device, Instant::now());
            }
        }
    }

    /// Stores what closed, and clears what this process still has open: an
    /// engine that started or lost a connection cannot know of it.
    pub(super) async fn store(&self, pool: &PgPool) -> Result<(), Fault> {
        let (open, closed): (Vec<i64>, Vec<(i64, Instant)>) = {
            let sockets = self.sockets();
            (
                sockets.open.keys().copied().collect(),
                sockets.closed.iter().map(|(id, at)| (*id, *at)).collect(),
            )
        };
        if !open.is_empty() {
            sqlx::query(
                "UPDATE croffle.computer_inputs SET disconnected_at = NULL \
                 WHERE device_id = ANY($1) AND disconnected_at IS NOT NULL",
            )
            .bind(open)
            .execute(pool)
            .await?;
        }
        if !closed.is_empty() {
            let (devices, ago): (Vec<i64>, Vec<i64>) = closed
                .iter()
                .map(|(id, at)| {
                    let ago = i64::try_from(at.elapsed().as_millis()).unwrap_or(i64::MAX);
                    (*id, ago)
                })
                .unzip();
            // Later input came without a WebSocket, so it is still in use.
            sqlx::query(
                "UPDATE croffle.computer_inputs c \
                 SET disconnected_at = greatest(c.disconnected_at, s.at) \
                 FROM (SELECT device, now() - ago * interval '1 millisecond' AS at \
                       FROM unnest($1::bigint[], $2::bigint[]) AS s (device, ago)) s \
                 WHERE c.device_id = s.device AND c.input_at <= s.at",
            )
            .bind(&devices)
            .bind(&ago)
            .execute(pool)
            .await?;
            policy::left(pool, &devices, &ago).await?;
            let mut sockets = self.sockets();
            for (device, at) in closed {
                if sockets.closed.get(&device) == Some(&at) {
                    sockets.closed.remove(&device);
                }
            }
        }
        Ok(())
    }
}

/// An engine that stopped could not store that its WebSockets closed. Any
/// that is still open, also in another engine, clears this again.
pub(super) async fn restart(pool: &PgPool) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.computer_inputs SET disconnected_at = now() WHERE disconnected_at IS NULL",
    )
    .execute(pool)
    .await?;
    Ok(())
}
