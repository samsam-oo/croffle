//! Host cursors advance with the durable outbox, never on an HTTP response.
//! An admission barrier protects existing history, including an expansion
//! adding users on a domain that already has a copy.

use super::{
    Fault, Json, Message, PAGE, PgConnection, Proposal, Selection, Timeline, Value, id, json,
    outdated, pending, send, settings,
};
use crate::people::edits;

#[derive(sqlx::FromRow)]
struct Peer {
    domain: String,
    queued: i32,
    history: i32,
    ready: bool,
}

async fn peers(db: &mut PgConnection, room: &str) -> Result<Vec<Peer>, Fault> {
    Ok(sqlx::query_as(
        "SELECT domain, queued, history, ready FROM croffle.room_peers WHERE room = $1 ORDER BY domain",
    ).bind(room).fetch_all(db).await?)
}

async fn check(db: &mut PgConnection, peers: &[Peer]) -> Result<(), Fault> {
    for peer in peers {
        settings::check(db, &peer.domain).await?;
    }
    Ok(())
}

fn pending(peers: &[Peer]) -> bool {
    peers.iter().any(|p| !p.ready || p.queued < p.history)
}

pub(in super::super) async fn audience(
    db: &mut PgConnection,
    room: &str,
    actor: &str,
) -> Result<(), Fault> {
    let domains: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT p.domain FROM croffle.local_members m JOIN croffle.remote_people p ON p.id = m.user_id \
         WHERE m.room = $1 AND NOT m.departed ORDER BY p.domain",
    ).bind(room).fetch_all(&mut *db).await?;
    if domains.is_empty() {
        return Ok(());
    }
    if pending(&peers(db, room).await?) {
        return Err(Fault::Conflict);
    }
    let token = id()?;
    let Json(mut header): Json<Timeline> = sqlx::query_scalar(
        "UPDATE croffle.local_rooms SET federation_epoch = $2 WHERE id = $1 AND origin IS NULL \
         AND status = 'active' RETURNING croffle.room_document(timeline, past)",
    )
    .bind(room)
    .bind(&token)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Fault::Forbidden)?;
    let guests: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM croffle.local_members WHERE room = $1 AND NOT departed",
    )
    .bind(room)
    .fetch_all(&mut *db)
    .await?;
    let guests: Vec<&str> = guests.iter().map(String::as_str).collect();
    if !outdated(db, &header, &guests).await?.is_empty() {
        return Err(Fault::Forbidden);
    }
    let prior = header.messages.len();
    header.messages = Vec::new();
    let seats: Selection = sqlx::query_as(
        "SELECT user_id, bot_ids FROM croffle.local_members WHERE room = $1 ORDER BY user_id COLLATE \"C\"",
    ).bind(room).fetch_all(&mut *db).await?;
    let proposal = Proposal {
        actor: actor.into(),
        header,
        seats,
        prior,
    };
    for domain in domains {
        settings::check(db, &domain).await?;
        sqlx::query(
            "INSERT INTO croffle.room_peers (room, domain, history) VALUES ($1, $2, $3) \
             ON CONFLICT (workspace_id, room, domain) DO UPDATE SET ready = false, history = excluded.history",
        )
        .bind(room)
        .bind(&domain)
        .bind(i32::try_from(prior).map_err(|_| Fault::Limited)?)
        .execute(&mut *db)
        .await?;
        send(
            db,
            &domain,
            room,
            &token,
            json!({"op":"offer", "proposal":proposal}),
        )
        .await?;
    }
    Ok(())
}

async fn cursor(db: &mut PgConnection, room: &str, domain: &str, at: usize) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.room_peers SET queued = $3 WHERE room = $1 AND domain = $2")
        .bind(room)
        .bind(domain)
        .bind(i32::try_from(at).map_err(|_| Fault::Limited)?)
        .execute(db)
        .await?;
    Ok(())
}

// Existing recipients keep the exact log they have already checked. New
// recipients acknowledge each page before the host queues the next one.
async fn page(
    db: &mut PgConnection,
    timeline: &Timeline,
    peer: &Peer,
    token: &str,
) -> Result<(), Fault> {
    let at = peer.queued as usize;
    let end = (at + PAGE).min(peer.history as usize);
    let messages = edits::withheld(&timeline.messages, at, end).ok_or(Fault::Conflict)?;
    send(
        db,
        &peer.domain,
        &timeline.id,
        token,
        json!({"op":"install", "at":at, "messages":messages}),
    )
    .await?;
    cursor(db, &timeline.id, &peer.domain, end).await
}

pub(super) async fn ready(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    token: &str,
) -> Result<(), Fault> {
    let changed = sqlx::query(
        "UPDATE croffle.room_peers SET ready = true WHERE room = $1 AND domain = $2 AND NOT ready",
    )
    .bind(room)
    .bind(domain)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    let all = peers(db, room).await?;
    if all.iter().all(|p| p.ready) {
        check(db, &all).await?;
        let (Json(timeline), _) = super::super::current(db, room).await?;
        for peer in &all {
            page(db, &timeline, peer, token).await?;
        }
        broadcast(db, room).await?;
    }
    Ok(())
}

pub(super) async fn more(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    token: &str,
    at: usize,
) -> Result<(), Fault> {
    let all = peers(db, room).await?;
    if all.iter().any(|p| !p.ready) {
        return Err(Fault::Conflict);
    }
    let peer = all
        .iter()
        .find(|p| p.domain == domain && p.queued as usize == at && p.queued < p.history)
        .ok_or(Fault::Conflict)?;
    check(db, &all).await?;
    let (Json(timeline), _) = super::super::current(db, room).await?;
    page(db, &timeline, peer, token).await?;
    broadcast(db, room).await
}

pub(in super::super) async fn broadcast(db: &mut PgConnection, room: &str) -> Result<(), Fault> {
    let all = peers(db, room).await?;
    if all.is_empty() {
        return Ok(());
    }
    check(db, &all).await?;
    if all.iter().any(|p| !p.ready) {
        return Ok(());
    }
    let waiting = || all.iter().filter(|p| p.queued >= p.history);
    let Some(from) = waiting().map(|p| p.queued).min() else {
        return Ok(());
    };
    let (token, Json(log)): (String, Json<Vec<Message>>) = sqlx::query_as(
        "SELECT federation_epoch, (SELECT coalesce(jsonb_agg(msg ORDER BY n), '[]') \
             FROM croffle.room_messages(timeline, past, past_count, $2)) \
         FROM croffle.local_rooms WHERE id = $1 AND origin IS NULL AND status = 'active'",
    )
    .bind(room)
    .bind(i64::from(from))
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Fault::Conflict)?;
    for peer in waiting() {
        let mut at = (peer.queued - from) as usize;
        if at >= log.len() {
            continue;
        }
        while at < log.len() {
            // Never split an atomic multi-target question across deliveries.
            let mut end = (at + PAGE).min(log.len());
            while end < log.len()
                && log[end].batch.is_some()
                && log[end].batch == log[end - 1].batch
            {
                end -= 1;
            }
            send(
                db,
                &peer.domain,
                room,
                &token,
                json!({"op":"append", "at":from as usize + at, "messages":&log[at..end]}),
            )
            .await?;
            at = end;
        }
        cursor(db, room, &peer.domain, from as usize + at).await?;
    }
    Ok(())
}

pub(in super::super) async fn departure(
    db: &mut PgConnection,
    room: &str,
    actor: &str,
) -> Result<(), Fault> {
    let all = peers(db, room).await?;
    if all.is_empty() {
        return Ok(());
    }
    let (token, status): (String, String) = sqlx::query_as(
        "SELECT federation_epoch, status FROM croffle.local_rooms WHERE id = $1 AND origin IS NULL",
    )
    .bind(room)
    .fetch_one(&mut *db)
    .await?;
    if status == "closed" {
        return close(db, room).await;
    }
    if pending(&all) {
        return Err(Fault::Conflict);
    }
    let next = id()?;
    for peer in all {
        send(
            db,
            &peer.domain,
            room,
            &token,
            json!({"op":"left", "actor":actor, "next":next}),
        )
        .await?;
    }
    sqlx::query(
        "DELETE FROM croffle.room_peers p WHERE room = $1 AND NOT EXISTS ( \
         SELECT FROM croffle.local_members m JOIN croffle.remote_people u ON u.id = m.user_id \
         WHERE m.room = p.room AND NOT m.departed AND u.domain = p.domain)",
    )
    .bind(room)
    .execute(&mut *db)
    .await?;
    sqlx::query("UPDATE croffle.local_rooms SET federation_epoch = $2 WHERE id = $1")
        .bind(room)
        .bind(next)
        .execute(db)
        .await?;
    Ok(())
}

async fn clear(db: &mut PgConnection, room: &str) -> Result<(), Fault> {
    pending::strand(db, Some(room), None).await?;
    sqlx::query("DELETE FROM croffle.room_offers WHERE room = $1")
        .bind(room)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM croffle.room_closures WHERE room = $1")
        .bind(room)
        .execute(db)
        .await?;
    Ok(())
}

async fn close(db: &mut PgConnection, room: &str) -> Result<(), Fault> {
    let (token, origin): (String, Option<String>) =
        sqlx::query_as("SELECT federation_epoch, origin FROM croffle.local_rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&mut *db)
            .await?;
    if let Some(host) = origin {
        send(db, &host, room, &token, json!({"op":"end"})).await?;
    } else {
        for peer in peers(db, room).await? {
            send(db, &peer.domain, room, &token, json!({"op":"end"})).await?;
        }
    }
    clear(db, room).await
}

pub(crate) async fn closures(db: &mut PgConnection) -> Result<(), Fault> {
    let rooms: Vec<String> = sqlx::query_scalar(
        "SELECT room FROM croffle.room_closures ORDER BY room LIMIT 32 FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *db)
    .await?;
    for room in rooms {
        close(db, &room).await?;
    }
    Ok(())
}

/// For another domain of ours. Ending the friendships already closed every
/// chat with a remote member. A copy whose remote members have all left still
/// needs its ordering engine, which knows only the old name.
pub(crate) async fn sever(db: &mut PgConnection) -> Result<(), Fault> {
    for sql in [
        "UPDATE croffle.local_rooms SET timeline = jsonb_set(timeline, '{status}', '\"closed\"') \
         WHERE origin IS NOT NULL AND status = 'active'",
        "DELETE FROM croffle.room_offers",
        "DELETE FROM croffle.room_closures",
    ] {
        sqlx::query(sql).execute(&mut *db).await?;
    }
    pending::strand(db, None, None).await
}

pub(super) async fn end(db: &mut PgConnection, room: &str, domain: &str) -> Result<(), Fault> {
    let guest: Option<bool> = sqlx::query_scalar(
        "UPDATE croffle.local_rooms r SET timeline = jsonb_set(timeline, '{status}', '\"closed\"') \
         WHERE id = $1 AND status = 'active' AND (origin = $2 OR (origin IS NULL AND EXISTS ( \
           SELECT FROM croffle.room_peers WHERE room = r.id AND domain = $2))) \
         RETURNING origin IS NOT NULL",
    )
    .bind(room)
    .bind(domain)
    .fetch_optional(&mut *db)
    .await?;
    match guest {
        Some(true) => clear(db, room).await,
        Some(false) => close(db, room).await,
        None => {
            sqlx::query("DELETE FROM croffle.room_offers WHERE room = $1 AND origin = $2")
                .bind(room)
                .bind(domain)
                .execute(db)
                .await?;
            Ok(())
        }
    }
}

/// The other server refused a delivery. Returns the room it was about.
pub(crate) async fn rejected(
    db: &mut PgConnection,
    domain: &str,
    body: &Value,
) -> Result<String, Fault> {
    let room = body["room"].as_str().ok_or(Fault::Invalid)?;
    match body["action"]["op"].as_str() {
        Some("end" | "proof") => {}
        // A concurrent roster change may have won the host lock. Reject
        // the stale action, not the new audience or the earlier history.
        Some("submit") => pending::refuse(db, room, body).await?,
        Some(op @ ("expand" | "leave")) => {
            sqlx::query("DELETE FROM croffle.room_approvals WHERE room = $1 AND epoch = $2 AND author = $3 AND item = $4")
                .bind(room).bind(body["epoch"].as_str().ok_or(Fault::Invalid)?)
                .bind(body["action"]["actor"].as_str().ok_or(Fault::Invalid)?).bind(op).execute(db).await?;
        }
        _ => end(db, room, domain).await?,
    }
    Ok(room.to_owned())
}

/// A delivery no longer applied before it was sent. A post in it stays with
/// its author; then the room is returned.
pub(crate) async fn withdrawn(
    db: &mut PgConnection,
    body: &Value,
) -> Result<Option<String>, Fault> {
    if body["action"]["op"] != "submit" {
        return Ok(None);
    }
    let room = body["room"].as_str().ok_or(Fault::Invalid)?;
    pending::refuse(db, room, body).await?;
    Ok(Some(room.to_owned()))
}

pub(crate) async fn deliverable(
    db: &mut PgConnection,
    domain: &str,
    body: &Value,
) -> Result<bool, Fault> {
    let room = body["room"].as_str().ok_or(Fault::Invalid)?;
    let token = body["epoch"].as_str().ok_or(Fault::Invalid)?;
    match body["action"]["op"].as_str() {
        Some("end" | "left" | "proof") => Ok(true),
        Some("submit") => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.room_approvals a JOIN croffle.local_rooms r ON r.id = a.room \
             JOIN croffle.local_members m ON m.room = a.room AND m.user_id = a.author \
             WHERE a.room = $1 AND a.epoch = $2 AND a.item = $3 AND r.origin = $4 AND r.status = 'active' \
             AND r.federation_epoch = a.epoch AND NOT m.departed AND (a.policy IS NULL OR a.policy = m.policy))",
        ).bind(room).bind(token).bind(body["action"]["messages"][0]["id"].as_str().ok_or(Fault::Invalid)?)
        .bind(domain).fetch_one(db).await?),
        // Before the host seats a guest's newly selected bot, the owner
        // can delete it. Don't forward a withdrawn expansion to the host.
        Some("expand") => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.room_approvals a JOIN croffle.local_rooms r ON r.id = a.room \
             WHERE a.room = $1 AND a.epoch = $2 AND a.author = $3 AND a.item = 'expand' AND a.owned = $4 \
             AND r.origin = $5 AND r.status = 'active' AND r.federation_epoch = a.epoch)",
        ).bind(room).bind(token).bind(body["action"]["actor"].as_str().ok_or(Fault::Invalid)?)
        .bind(&body["action"]["owned"]).bind(domain).fetch_one(db).await?),
        Some("ready" | "more") => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.room_offers o WHERE o.room = $1 AND o.origin = $2 AND o.epoch = $3 \
             AND NOT EXISTS (SELECT FROM croffle.local_rooms r WHERE r.id = o.room AND r.status = 'closed' \
                 AND EXISTS (SELECT FROM croffle.local_members m JOIN croffle.users u ON u.id = m.user_id \
                     WHERE m.room = r.id AND NOT m.departed)))",
        ).bind(room).bind(domain).bind(token).fetch_one(db).await?),
        _ => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.local_rooms WHERE id = $1 AND status = 'active' \
             AND (origin IS NULL OR federation_epoch = $2))",
        ).bind(room).bind(token).fetch_one(db).await?),
    }
}
