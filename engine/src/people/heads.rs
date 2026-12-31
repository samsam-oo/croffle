//! What a page needs of a room beside its posts, which it reads from the log:
//! the chat that has them, how far everyone has read, what the servers of its
//! people support, and the account's own posts that have no number yet.
//! Nothing here reads a post or the document.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use super::Local;
use super::transport::{self, PendingPost};
use crate::Fault;
use crate::db::PgPool;
use crate::http::AppState;

/// Without these a server is older, whatever later versions add.
const BASIC: [&str; 2] = ["room_log", "live"];

#[derive(Serialize, sqlx::FromRow)]
pub(super) struct Head {
    #[serde(skip)]
    pub(super) room: String,
    session: i64,
    last_seq: i64,
    /// By account, as far as it is known.
    #[sqlx(json)]
    reads: BTreeMap<String, i64>,
    /// Whether someone chose the name.
    named: bool,
    /// What every server in it supports.
    #[sqlx(skip)]
    can: Vec<String>,
    /// The names of the people whose server is older.
    #[sqlx(skip)]
    behind: Vec<String>,
    #[sqlx(skip)]
    pending: Vec<PendingPost>,
    /// The people of `behind`.
    #[serde(skip)]
    #[sqlx(skip)]
    older: HashSet<String>,
}

/// What another server that takes part in a room supports, and who is there.
#[derive(sqlx::FromRow)]
struct Peer {
    room: String,
    features: Vec<String>,
    people: Vec<String>,
}

/// Those of `rooms` whose posts are in the log.
pub(super) async fn load(state: &AppState, rooms: &[String]) -> Result<Vec<Head>, Fault> {
    let mut heads: Vec<Head> = sqlx::query_as(
        "SELECT r.id AS room, s.id AS session, r.reads, \
             coalesce((SELECT max(e.room_seq) FROM croffle.chat_events e \
                       WHERE e.session_id = s.id AND e.room_seq > 0), 0) AS last_seq, \
             EXISTS (SELECT 1 FROM croffle.chat_events e \
                     WHERE e.session_id = s.id AND e.kind = 'post_note') AS named \
         FROM croffle.people_rooms r \
         JOIN croffle.chat_sessions s ON s.room = r.id AND NOT s.channel_only \
         WHERE r.id = ANY ($1) ORDER BY r.id",
    )
    .bind(rooms)
    .fetch_all(&state.pool)
    .await?;
    let control = state.accounts.control();
    let mut peers: HashMap<String, Vec<Peer>> = HashMap::new();
    for peer in peers_of(control, rooms).await? {
        peers.entry(peer.room.clone()).or_default().push(peer);
    }
    let waiting = transport::waiting(state).await?;
    for head in &mut heads {
        let peers = peers.remove(&head.room).unwrap_or_default();
        head.can = crate::federation::FEATURES
            .iter()
            .filter(|&&feature| peers.iter().all(|peer| supports(peer, feature)))
            .map(|&feature| feature.to_owned())
            .collect();
        head.older = older(peers);
        if waiting.contains(&head.room) {
            head.pending = transport::unsent(state, &head.room).await?;
            head.pending.retain(|post| post.kind == "message");
        }
    }
    Ok(heads)
}

fn supports(peer: &Peer, feature: &str) -> bool {
    peer.features.iter().any(|known| known == feature)
}

fn older(peers: Vec<Peer>) -> HashSet<String> {
    peers
        .into_iter()
        .filter(|peer| !BASIC.iter().all(|feature| supports(peer, feature)))
        .flat_map(|peer| peer.people)
        .collect()
}

/// The other servers in `rooms`, with that which orders one even when all its
/// people have left.
async fn peers_of(control: &PgPool, rooms: &[String]) -> Result<Vec<Peer>, Fault> {
    Ok(sqlx::query_as(
        "SELECT t.room, coalesce(f.features, '{}') AS features, \
             coalesce(array_agg(t.person) FILTER (WHERE t.person IS NOT NULL), '{}') AS people \
         FROM ( \
             SELECT m.room, p.domain, p.id AS person FROM croffle.local_members m \
             JOIN croffle.remote_people p ON p.id = m.user_id \
             WHERE m.room = ANY ($1) AND NOT m.departed \
             UNION ALL \
             SELECT id, origin, NULL FROM croffle.local_rooms \
             WHERE id = ANY ($1) AND origin IS NOT NULL \
         ) t LEFT JOIN croffle.federation_sent f ON f.domain = t.domain \
         GROUP BY t.room, t.domain, f.features ORDER BY t.room, t.domain",
    )
    .bind(rooms)
    .fetch_all(control)
    .await?)
}

impl Head {
    /// Adds what the roster of the room tells.
    pub(super) fn complete(&mut self, local: &Local) {
        self.named |= !transport::unnamed(&local.room);
        self.behind = names(local, &self.older);
    }

    /// Everything of it that changes without the room.
    pub(super) fn stamp(&self) -> Result<Vec<u8>, Fault> {
        let mut older: Vec<&String> = self.older.iter().collect();
        older.sort_unstable();
        serde_json::to_vec(&(self, older)).map_err(|_| Fault::Unavailable)
    }
}

fn names(local: &Local, people: &HashSet<String>) -> Vec<String> {
    let members = local.room.members.iter();
    members
        .filter(|member| member.left_after.is_none() && people.contains(&member.id))
        .map(|member| member.name.clone())
        .collect()
}

/// Whose servers keep `feature` out of the room `local`, by name, or nothing
/// when all support it. Nobody is left on one that only orders the room.
pub(super) async fn without(
    control: &PgPool,
    local: &Local,
    feature: &str,
) -> Result<Option<Vec<String>>, Fault> {
    let mut peers = peers_of(control, std::slice::from_ref(&local.room.id)).await?;
    peers.retain(|peer| !supports(peer, feature));
    if peers.is_empty() {
        return Ok(None);
    }
    let people = peers.into_iter().flat_map(|peer| peer.people).collect();
    Ok(Some(names(local, &people)))
}
