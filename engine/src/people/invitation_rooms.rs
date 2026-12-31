//! Deletes the rooms of invitation codes with their history, for good
//! (`croffle-engine delete-invitation-rooms`). They, and only they, have no
//! `local_version`; no other room is ever touched.
//!
//! Nothing here runs by itself. [`survey`] counts and changes nothing. An
//! operator who has seen the total repeats it to [`close`], which ends the
//! open rooms and tells other installations, and then to [`erase`], one
//! transaction per account. Both stop when the total is another one, so after
//! an interruption it has to be looked up again.
//!
//! A guest dials its host. A host has no address of a guest and can only wait
//! until the guest's engine, which asks every few seconds, fetched the closed
//! room from the engine that is serving.

use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use tokio::time::{Instant, sleep};

use super::transport::{self, close_invitations};
use crate::db::PgPool;
use crate::{Fault, chat, secrets};

/// How long the command waits for guests: one whose last request failed asks
/// again after a minute.
pub const GUEST_WAIT: Duration = Duration::from_secs(70);
/// Longest wait for a bot that was still answering when its room closed.
const TURN_WAIT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(500);
/// Most hosts told at once.
const MAX_TELLING: usize = 8;

/// The rooms of one account. Never a name or a text.
#[derive(Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub rooms: Rooms,
}

#[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Rooms {
    pub started_open: i64,
    pub started_closed: i64,
    pub joined_open: i64,
    pub joined_closed: i64,
    pub with_posts: i64,
    /// Of the latest post or, where its time is unknown, of the room itself.
    pub latest: Option<String>,
}

impl Rooms {
    pub fn total(&self) -> i64 {
        self.started_open + self.started_closed + self.joined_open + self.joined_closed
    }
}

pub fn total(accounts: &[Account]) -> i64 {
    accounts.iter().map(|account| account.rooms.total()).sum()
}

/// Why nothing more was deleted.
#[derive(Debug, PartialEq, Eq)]
pub enum Stopped {
    /// There are this many rooms, not as many as confirmed.
    Total(i64),
    Failed(Fault),
}

impl<E: Into<Fault>> From<E> for Stopped {
    fn from(error: E) -> Self {
        Self::Failed(error.into())
    }
}

/// An installation that did not confirm that it knows a room is closed.
#[derive(Debug, PartialEq, Eq)]
pub struct Untold {
    pub room: String,
    pub peer: Peer,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Peer {
    /// The address at which the room was joined.
    Host(String),
    /// The account ID of a guest, whose address nobody here knows.
    Guest(String),
}

impl fmt::Display for Untold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.peer {
            Peer::Host(origin) => write!(f, "room {}: its host at {origin}", self.room),
            Peer::Guest(id) => write!(f, "room {}: the server of guest {id}", self.room),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Erased {
    pub rooms: usize,
    /// Chats in which bots answered these rooms, now marked deleted.
    pub hidden_chats: usize,
}

/// Every workspace, those of suspended accounts included.
async fn workspaces(pool: &PgPool) -> Result<Vec<(String, PgPool)>, Fault> {
    let users: Vec<(String, bool)> = sqlx::query_as(
        "SELECT id, is_primary FROM croffle.users WHERE provisioned ORDER BY is_primary DESC, id",
    )
    .fetch_all(pool)
    .await?;
    Ok(users
        .into_iter()
        .map(|(id, primary)| {
            let workspace = if primary {
                pool.clone()
            } else {
                pool.workspace(&id)
            };
            (id, workspace)
        })
        .collect())
}

/// Counts the rooms of each account and changes nothing.
pub async fn survey(pool: &PgPool) -> Result<Vec<Account>, Fault> {
    let mut accounts = Vec::new();
    for (id, workspace) in workspaces(pool).await? {
        let rooms = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE origin IS NULL AND status <> 'closed') AS started_open, \
                 count(*) FILTER (WHERE origin IS NULL AND status = 'closed') AS started_closed, \
                 count(*) FILTER (WHERE origin IS NOT NULL AND status <> 'closed') AS joined_open, \
                 count(*) FILTER (WHERE origin IS NOT NULL AND status = 'closed') AS joined_closed, \
                 count(*) FILTER (WHERE cardinality(sent_at) > 0) AS with_posts, \
                 to_char(max(greatest(created_at, \
                     to_timestamp(sent_at[cardinality(sent_at)] / 1000.0))) \
                     AT TIME ZONE 'UTC', 'YYYY-MM-DD') AS latest \
             FROM croffle.people_rooms WHERE local_version IS NULL",
        )
        .fetch_one(&workspace)
        .await?;
        accounts.push(Account { id, rooms });
    }
    Ok(accounts)
}

/// Stops unless there are exactly `confirmed` rooms.
async fn check(pool: &PgPool, confirmed: i64) -> Result<Vec<Account>, Stopped> {
    let accounts = survey(pool).await?;
    match total(&accounts) {
        total if total == confirmed => Ok(accounts),
        total => Err(Stopped::Total(total)),
    }
}

/// A room to end, in the workspace that has it, and whom to tell.
struct Notice {
    workspace: PgPool,
    room: String,
    /// The address of the host, or the account ID of the guest.
    peer: String,
}

/// Closes every open room and answers which other installations did not
/// confirm that they know it, after waiting for guests for up to `wait`.
pub async fn close(pool: &PgPool, confirmed: i64, wait: Duration) -> Result<Vec<Untold>, Stopped> {
    check(pool, confirmed).await?;
    let mut hosted = HashSet::new();
    let mut joined = HashSet::new();
    let mut hosts = Vec::new();
    let mut guests = Vec::new();
    for (id, workspace) in workspaces(pool).await? {
        let notice = |(room, peer)| Notice {
            workspace: workspace.clone(),
            room,
            peer,
        };
        let mut tx = workspace.begin().await?;
        let open: Vec<(String, String)> = sqlx::query_as(
            "SELECT g.room, g.member FROM croffle.people_guests g \
             JOIN croffle.people_rooms r ON r.id = g.room \
             WHERE r.local_version IS NULL AND r.status <> 'closed' ORDER BY 1, 2",
        )
        .fetch_all(&mut *tx)
        .await?;
        guests.extend(open.into_iter().map(notice));
        close_invitations(&mut tx, None).await?;
        let rooms: Vec<(String, Option<String>, bool)> = sqlx::query_as(
            "SELECT id, origin, close_pending FROM croffle.people_rooms \
             WHERE local_version IS NULL ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        for (room, origin, pending) in rooms {
            let Some(origin) = origin else {
                hosted.insert(room);
                continue;
            };
            if pending {
                hosts.push(notice((room.clone(), origin)));
            }
            joined.insert((room, id.clone()));
        }
    }
    // Two accounts of this installation need no message: both sides are
    // closed by now.
    let (here, hosts): (Vec<_>, Vec<_>) = hosts
        .into_iter()
        .partition(|notice| hosted.contains(&notice.room));
    for Notice {
        workspace, room, ..
    } in here
    {
        sqlx::query("UPDATE croffle.people_rooms SET close_pending = false WHERE id = $1")
            .bind(room)
            .execute(&workspace)
            .await?;
    }
    guests.retain(|notice| !joined.contains(&(notice.room.clone(), notice.peer.clone())));

    let mut untold = tell(pool, hosts).await?;
    let missing = await_guests(guests, wait).await?;
    untold.extend(missing.into_iter().map(|notice| Untold {
        room: notice.room,
        peer: Peer::Guest(notice.peer),
    }));
    Ok(untold)
}

/// Tells the hosts of joined rooms; answers those that did not confirm.
async fn tell(pool: &PgPool, hosts: Vec<Notice>) -> Result<Vec<Untold>, Fault> {
    if hosts.is_empty() {
        return Ok(Vec::new());
    }
    // A guest's credential derives from the engine key.
    secrets::initialize(pool).await?;
    Ok(stream::iter(hosts)
        .map(|notice| async move {
            let told = transport::leave(&notice.workspace, &notice.room).await;
            told.is_err().then_some(Untold {
                room: notice.room,
                peer: Peer::Host(notice.peer),
            })
        })
        .buffered(MAX_TELLING)
        .filter_map(std::future::ready)
        .collect()
        .await)
}

/// Waits until the serving engine handed the closed rooms to `guests`, which
/// it notes in `people_sent`; answers those that did not come.
async fn await_guests(mut guests: Vec<Notice>, wait: Duration) -> Result<Vec<Notice>, Fault> {
    let given_up = Instant::now() + wait;
    loop {
        let mut missing = Vec::with_capacity(guests.len());
        for notice in guests {
            let told: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM croffle.people_sent WHERE room = $1 AND id = $2)",
            )
            .bind(&notice.room)
            .bind(&notice.peer)
            .fetch_one(&notice.workspace)
            .await?;
            if !told {
                missing.push(notice);
            }
        }
        if missing.is_empty() || Instant::now() >= given_up {
            return Ok(missing);
        }
        guests = missing;
        sleep(POLL).await;
    }
}

/// Deletes the rooms, which [`close`] ended, account by account. `Conflict`
/// while one is open or a bot still works for it.
pub async fn erase(pool: &PgPool, confirmed: i64) -> Result<Erased, Stopped> {
    let accounts = check(pool, confirmed).await?;
    let mut erased = Erased::default();
    for (id, workspace) in workspaces(pool).await? {
        // An account without any still has marks of joining to drop.
        let counted = accounts
            .iter()
            .find(|account| account.id == id)
            .map_or(0, |account| account.rooms.total());
        let given_up = Instant::now() + TURN_WAIT;
        let done = loop {
            match erase_account(&workspace, &id, counted).await {
                Err(Stopped::Failed(Fault::Conflict)) if Instant::now() < given_up => {
                    sleep(POLL).await;
                }
                done => break done?,
            }
        };
        erased.rooms += done.rooms;
        erased.hidden_chats += done.hidden_chats;
    }
    Ok(erased)
}

/// Everything of one account, or nothing.
async fn erase_account(workspace: &PgPool, id: &str, counted: i64) -> Result<Erased, Stopped> {
    let mut tx = workspace.begin().await?;
    let locked: Vec<(String, i64, bool)> = sqlx::query_as(
        "SELECT id, roster_id, status = 'closed' FROM croffle.people_rooms \
         WHERE local_version IS NULL ORDER BY id FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    let found = i64::try_from(locked.len()).map_err(|_| Fault::Invalid)?;
    if found != counted {
        return Err(Stopped::Total(found));
    }
    if locked.iter().any(|(_, _, closed)| !closed) {
        return Err(Fault::Conflict.into());
    }
    let (rooms, places): (Vec<String>, Vec<i64>) = locked
        .into_iter()
        .map(|(room, place, _)| (room, place))
        .unzip();
    let sessions: Vec<i64> =
        sqlx::query_scalar("SELECT session_id FROM croffle.people_sessions WHERE room = ANY ($1)")
            .bind(&rooms)
            .fetch_all(&mut *tx)
            .await?;
    for statement in [
        // These refer to a room and keep it.
        "DELETE FROM croffle.people_invites WHERE room = ANY ($1)",
        "DELETE FROM croffle.people_guests WHERE room = ANY ($1)",
        "DELETE FROM croffle.people_sent WHERE room = ANY ($1)",
        "DELETE FROM croffle.room_reads WHERE room = ANY ($1)",
        // Requests, inbox entries, the order, turn counts and the link to
        // the hidden chats go with it.
        "DELETE FROM croffle.people_rooms WHERE id = ANY ($1) AND local_version IS NULL",
        // These only name it.
        "DELETE FROM croffle.inbox_reads \
         WHERE starts_with(id, 'room:') AND split_part(id, ':', 2) = ANY ($1)",
    ] {
        sqlx::query(statement)
            .bind(&rooms)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM croffle.people_joining")
        .execute(&mut *tx)
        .await?;
    // An arrangement that placed such a room can no longer be undone.
    sqlx::query(
        "DELETE FROM croffle.chat_organized WHERE EXISTS ( \
             SELECT 1 FROM jsonb_array_elements(placements) p \
             WHERE p->>'kind' = 'room' AND (p->>'id')::bigint = ANY ($1))",
    )
    .bind(&places)
    .execute(&mut *tx)
    .await?;
    let alerts: Vec<String> = rooms.iter().map(|room| format!("room:{room}")).collect();
    for statement in [
        "UPDATE croffle.devices SET alert_chats = alert_chats - $1 WHERE alert_chats ?| $1",
        "DELETE FROM croffle.alert_views WHERE view = ANY ($1)",
        "DELETE FROM croffle.view_inputs WHERE view = ANY ($1)",
        "DELETE FROM croffle.phone_alert_holds WHERE chat = ANY ($1)",
    ] {
        sqlx::query(statement)
            .bind(&alerts)
            .execute(&mut *tx)
            .await?;
    }
    chat::retire_hidden(&mut tx, &sessions).await?;
    // The directory of hosts is in the first workspace. Nothing of this
    // account's may follow in this transaction.
    sqlx::query("SET LOCAL croffle.workspace = 'primary'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM croffle.people_hosts WHERE room = ANY ($1) AND user_id = $2")
        .bind(&rooms)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Erased {
        rooms: rooms.len(),
        hidden_chats: sessions.len(),
    })
}
