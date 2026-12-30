//! Outbound only: a host never has a callback address or a credential for
//! this engine. Only the explicitly accepted invitation selects an origin.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use url::Url;
use zeroize::Zeroizing;

use super::{AppState, Exchange, Fault, INVITE, Message, ROOM, Timeline, auth, policy};
use crate::mcp::transport::{webhook_client, webhook_endpoint};
use crate::{guard, outbound, secrets};

/// A canonical origin only. Never accept a supplied path, userinfo, query,
/// fragment, or alternate spelling of a loopback IP. The loopback exception
/// is only enabled at join by an owner using a local client on this machine.
pub(super) fn endpoint(origin: &str, loopback: bool) -> Result<Url, Fault> {
    if origin.len() > 1024 {
        return Err(Fault::Invalid);
    }
    guard::check(origin)?;
    let mut url = if loopback && origin.starts_with("http://") {
        let url = Url::parse(origin).map_err(|_| Fault::Invalid)?;
        if !matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")) {
            return Err(Fault::Invalid);
        }
        url
    } else {
        webhook_endpoint(origin)?
    };
    if url.origin().ascii_serialization() != origin || url.port() == Some(0) {
        return Err(Fault::Invalid);
    }
    url.set_path("/api/people/exchange");
    Ok(url)
}

async fn client(url: &Url) -> Result<reqwest::Client, Fault> {
    if url.scheme() == "https" {
        // Public addresses only, including every DNS answer, pinned for
        // this operation. The operator's private MCP list does not apply.
        return webhook_client(url).await;
    }
    if url.host_str() == Some("localhost") {
        // Never use a resolver's interpretation of localhost.
        let port = url.port_or_known_default().ok_or(Fault::Invalid)?;
        let local = [
            SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
        ];
        return outbound::builder()?
            .resolve_to_addrs("localhost", &local)
            .build()
            .map_err(|_| Fault::Unavailable);
    }
    outbound::client()
}

/// The room and member IDs have fixed widths; the last component is exactly
/// 32 bytes. Even a copied invitation under another origin gets a different
/// credential. No private key material is stored in PostgreSQL.
fn credential(
    origin: &str,
    room: &str,
    me: &str,
    invite_hash: &[u8],
) -> Result<Zeroizing<String>, Fault> {
    let master = secrets::key(secrets::PEOPLE_DOMAIN).ok_or(Fault::Unavailable)?;
    let context = Sha256::new()
        .chain_update(origin)
        .chain_update(room)
        .chain_update(me)
        .chain_update(invite_hash)
        .finalize();
    let key = secrets::derive(master, &context)?;
    Ok(Zeroizing::new(hex::encode(&key[..])))
}

async fn request(url: Url, key: &str, op: &Exchange) -> Result<Option<Timeline>, Fault> {
    // Bound resolution, connect, and the entire response together.
    tokio::time::timeout(Duration::from_secs(8), fetch(url, key, op))
        .await
        .map_err(|_| Fault::Unavailable)?
}

async fn fetch(url: Url, key: &str, op: &Exchange) -> Result<Option<Timeline>, Fault> {
    let scheme = if matches!(op, Exchange::Join { .. }) {
        INVITE
    } else {
        ROOM
    };
    let mut header =
        HeaderValue::from_str(&format!("{scheme} {key}")).map_err(|_| Fault::Invalid)?;
    header.set_sensitive(true);
    let mut response = client(&url)
        .await?
        .post(url)
        .header(AUTHORIZATION, header)
        .json(op)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NO_CONTENT if matches!(op, Exchange::Pull { known: Some(_), .. }) => {
            return Ok(None);
        }
        // A remote refusal must never log the local device out.
        StatusCode::UNAUTHORIZED if matches!(op, Exchange::Join { .. }) => {
            return Err(Fault::Unauthorized);
        }
        StatusCode::BAD_REQUEST
        | StatusCode::UNAUTHORIZED
        | StatusCode::FORBIDDEN
        | StatusCode::CONFLICT => return Err(Fault::Conflict),
        StatusCode::TOO_MANY_REQUESTS => return Err(Fault::Limited),
        _ => return Err(Fault::Unavailable),
    }
    if response
        .content_length()
        .is_some_and(|len| len > outbound::MAX_BODY_BYTES as u64)
    {
        return Err(Fault::Unavailable);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if bytes.len() + chunk.len() > outbound::MAX_BODY_BYTES {
            return Err(Fault::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    // Decode the struct directly so duplicate fields cannot disappear into
    // a JSON map. The same policy as on the host checks every transition.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(Fault::Invalid);
    }
    let room: Timeline = serde_json::from_slice(&bytes).map_err(|_| Fault::Invalid)?;
    policy::validate(&room)?;
    Ok(Some(room))
}

pub(in crate::people) async fn join(
    state: &AppState,
    code: &str,
    bot_id: Option<i64>,
    allow_bots: bool,
    loopback: bool,
) -> Result<String, Fault> {
    if code.len() > 2048 {
        return Err(Fault::Invalid);
    }
    let (origin, invitation) = code.trim().split_once("/#room=").ok_or(Fault::Invalid)?;
    let (room, token) = invitation.split_once("&key=").ok_or(Fault::Invalid)?;
    if !policy::valid_id(room) || !super::valid_key(token) {
        return Err(Fault::Invalid);
    }
    let url = endpoint(origin, loopback)?;
    let (mut tx, member) = super::admission(state, bot_id, allow_bots).await?;
    let invite_hash = auth::digest(token.as_bytes());
    let key = credential(origin, room, &member.id, &invite_hash)?;
    let attempt = super::id()?;
    let reserved = sqlx::query(
        "INSERT INTO croffle.people_joining (room, attempt) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(&attempt)
    .execute(&mut *tx)
    .await?;
    // Test for an existing room *after* serializing on the slot: the
    // previous attempt may just have exchanged its slot for a room.
    if reserved.rows_affected() != 1
        || sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM croffle.people_rooms WHERE id = $1)",
        )
        .bind(room)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(Fault::Conflict);
    }
    tx.commit().await?;

    let op = Exchange::Join {
        room: room.into(),
        member,
        key_hash: hex::encode(auth::digest(key.as_bytes())),
    };
    let result = match request(url, token, &op).await {
        // The owner may have retried after losing a successful redemption's
        // reply. A previously enrolled engine can still prove membership;
        // the invitation never redeems twice, even in that case.
        Err(Fault::Unauthorized) => {
            let pull = Exchange::Pull {
                room: room.into(),
                known: None,
            };
            request(endpoint(origin, loopback)?, &key, &pull).await
        }
        other => other,
    };
    let mut tx = state.pool.begin().await?;
    let released =
        sqlx::query("DELETE FROM croffle.people_joining WHERE room = $1 AND attempt = $2")
            .bind(room)
            .bind(attempt)
            .execute(&mut *tx)
            .await?;
    if released.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    let (timeline, member) = match (result, op) {
        (Ok(Some(timeline)), Exchange::Join { member, .. })
            if timeline.id == room
                && timeline.status == "open"
                && timeline.host != member.id
                && timeline.members.contains(&member) =>
        {
            (timeline, member)
        }
        (result, _) => {
            tx.commit().await?;
            return Err(result.err().unwrap_or(Fault::Invalid));
        }
    };
    super::insert(
        tx,
        &timeline,
        &member.id,
        bot_id,
        Some((origin, &invite_hash)),
    )
    .await?;
    Ok(timeline.id)
}

#[derive(sqlx::FromRow)]
struct Upstream {
    origin: String,
    me: String,
    invite_hash: Vec<u8>,
    version: i32,
    status: String,
    close_pending: bool,
}

impl Upstream {
    async fn get(state: &AppState, room: &str) -> Result<Option<Self>, Fault> {
        Ok(sqlx::query_as(
            "SELECT origin, me, invite_hash, version, status, close_pending \
             FROM croffle.people_rooms WHERE id = $1 AND origin IS NOT NULL",
        )
        .bind(room)
        .fetch_optional(&state.pool)
        .await?)
    }

    async fn request(&self, room: &str, op: &Exchange) -> Result<Option<Timeline>, Fault> {
        let key = credential(&self.origin, room, &self.me, &self.invite_hash)?;
        request(endpoint(&self.origin, true)?, &key, op).await
    }
}

pub(in crate::people) async fn sync(state: &AppState, room: &str) -> Result<(), Fault> {
    let Some(peer) = Upstream::get(state, room).await? else {
        return Ok(());
    };
    if peer.close_pending {
        let op = Exchange::Close { room: room.into() };
        let closed = peer.request(room, &op).await?.ok_or(Fault::Invalid)?;
        if closed.id != room || closed.status != "closed" {
            return Err(Fault::Invalid);
        }
        // A local close is final: never import more data after leaving.
        sqlx::query(
            "UPDATE croffle.people_rooms SET close_pending = false WHERE id = $1 AND close_pending",
        )
        .bind(room)
        .execute(&state.pool)
        .await?;
    } else if peer.status != "closed" {
        let op = Exchange::Pull {
            room: room.into(),
            known: Some(peer.version),
        };
        if let Some(timeline) = peer.request(room, &op).await? {
            merge(state, room, timeline).await?;
        }
    }
    Ok(())
}

fn digest(message: &Message) -> Result<[u8; 32], Fault> {
    Ok(auth::digest(
        &serde_json::to_vec(message).map_err(|_| Fault::Invalid)?,
    ))
}

/// Record authorization *before* sending. A concurrent poll can already
/// contain the post when the request is still waiting for its response.
pub(super) async fn authorize(
    db: &mut PgConnection,
    room: &str,
    message: &Message,
) -> Result<(), Fault> {
    let result = sqlx::query(
        "INSERT INTO croffle.people_sent AS s (room, id, digest) \
         SELECT $1, $2, $3 WHERE (SELECT count(*) FROM croffle.people_sent \
         WHERE room = $1 AND id <> $2) < $4 \
         ON CONFLICT (workspace_id, room, id) DO UPDATE SET digest = excluded.digest WHERE s.digest = excluded.digest",
    )
    .bind(room)
    .bind(&message.id)
    .bind(digest(message)?.as_slice())
    .bind(policy::MAX_MESSAGES as i64)
    .execute(db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    Ok(())
}

pub(super) async fn send(state: &AppState, room: &str, message: Message) -> Result<(), Fault> {
    let peer = Upstream::get(state, room).await?.ok_or(Fault::Invalid)?;
    if peer.status != "active" {
        return Err(Fault::Conflict);
    }
    let op = Exchange::Post {
        room: room.into(),
        message,
    };
    let timeline = peer.request(room, &op).await?.ok_or(Fault::Invalid)?;
    if !matches!(&op, Exchange::Post { message, .. } if timeline.messages.contains(message)) {
        return Err(Fault::Conflict);
    }
    merge(state, room, timeline).await
}

/// Compare against the latest committed prefix, never the copy read before
/// the network call. A delayed pull cannot undo a post or reopen a room.
async fn merge(state: &AppState, room: &str, new: Timeline) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    let local = super::locked(&mut tx, room).await?;
    let old = local.room;
    if !extends(&old, &new)? {
        return Ok(());
    }
    // A compromised host must not be able to invent this guest's offer,
    // confirmation, owner decision, or outbound message. Retire the local
    // proofs atomically with accepting those messages into the prefix.
    let proofs: Vec<Vec<u8>> = new.messages[old.messages.len()..]
        .iter()
        .filter(|m| m.author == local.me)
        .map(|msg| digest(msg).map(Vec::from))
        .collect::<Result<_, _>>()?;
    if !proofs.is_empty() {
        let found =
            sqlx::query("DELETE FROM croffle.people_sent WHERE room = $1 AND digest = ANY($2)")
                .bind(room)
                .bind(&proofs)
                .execute(&mut *tx)
                .await?;
        if found.rows_affected() != proofs.len() as u64 {
            return Err(Fault::Forbidden);
        }
    }
    super::save(&mut tx, &new).await?;
    tx.commit().await?;
    state
        .changes
        .publish(croffle_proto::v1::RpcMethod::PeopleChange);
    Ok(())
}

/// Whether a valid incoming snapshot adds anything to this room. Unrelated
/// histories, changed audiences after start and all edits are conflicts.
fn extends(old: &Timeline, new: &Timeline) -> Result<bool, Fault> {
    if old.direct
        || new.direct
        || new.id != old.id
        || new.host != old.host
        || new.title != old.title
    {
        return Err(Fault::Conflict);
    }
    // A poll can commit this post (and further posts) before its own ack
    // arrives. An exact, already accepted prefix needs no write.
    if new.members == old.members
        && (new.status == old.status || (old.status == "closed" && new.status == "active"))
        && old.messages.starts_with(&new.messages)
    {
        return Ok(false);
    }
    if old.status == "closed"
        || !new.members.starts_with(&old.members)
        || !new.messages.starts_with(&old.messages)
        || (old.status != "open"
            && (new.members.len() != old.members.len() || new.status == "open"))
    {
        return Err(Fault::Conflict);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::Member;

    #[test]
    fn invitations_cannot_change_the_destination_or_reach_private_services() {
        for origin in [
            "https://localhost",
            "https://example.com@localhost",
            "https://engine.example.com/../",
            "https://engine.example.com?next=1",
            "https://engine.example.com#extra",
            "https://engine.example.com:0",
            "https://[::ffff:127.0.0.1]",
            "http://127.1:3000",
            "http://localhost.example.com:3000",
        ] {
            assert!(endpoint(origin, true).is_err(), "{origin}");
        }
        assert!(endpoint("http://localhost:3000", false).is_err());
        assert_eq!(
            endpoint("http://[::1]:3000", true)
                .expect("local client")
                .as_str(),
            "http://[::1]:3000/api/people/exchange"
        );
        assert_eq!(
            endpoint("https://engine.example.com", false)
                .expect("public origin")
                .as_str(),
            "https://engine.example.com/api/people/exchange"
        );
    }

    #[test]
    fn later_pulls_cannot_change_the_audience_or_edit_or_restore_history() {
        let member = |id: &str| Member {
            id: id.repeat(32),
            name: id.to_owned(),
            joined_after: 0,
            left_after: None,
            bot: None,
            allow_bots: false,
            bots: Vec::new(),
        };
        let room = Timeline {
            id: "0".repeat(32),
            title: "Meeting".into(),
            direct: false,
            host: "1".repeat(32),
            status: "active".into(),
            members: vec![member("1"), member("2")],
            messages: vec![Message {
                id: "a".repeat(32),
                author: "1".repeat(32),
                kind: "message".into(),
                target: None,
                reply_to: None,
                text: "First post".into(),
                via_bot: false,
                target_bot: None,
                author_bot: None,
                batch: None,
            }],
        };
        let mut incoming = room.clone();
        incoming.members.push(member("3"));
        assert_eq!(extends(&room, &incoming), Err(Fault::Conflict));
        incoming.members.pop();
        incoming.messages[0].text = "Edited".into();
        assert_eq!(extends(&room, &incoming), Err(Fault::Conflict));
        incoming.messages.clear();
        assert_eq!(extends(&room, &incoming), Ok(false));
        assert_eq!(extends(&incoming, &room), Ok(true));
        incoming.status = "closed".into();
        assert_eq!(extends(&incoming, &room), Err(Fault::Conflict));
    }
}
