//! A forwarded post is not a local append. Its exact authorization remains
//! until the ordered echo arrives. In a room spanning three or more engines
//! the author sends the other guests a commitment directly: the ordering
//! host alone cannot speak for another engine's participants.

use super::super::{Publication, append_remote, current, extend, header, recent, repeats};
use super::{
    Fault, Json, Message, PAGE, PgConnection, epoch, files, json, pending, policy, remote, send,
    settings,
};
use crate::events::posts::RoomFile;
use crate::guard;
use crate::people::Renamed;
use serde::Serialize;

/// Stands for a text only this server takes for a credential. The others have
/// the original under the same number, so the room can go on.
const WITHHELD: &str = "[withheld: credential-shaped text]";

pub(super) fn withhold(message: &mut Message) {
    for file in message.files.iter_mut().flatten() {
        file.withhold();
    }
    if guard::check(&message.text).is_ok() {
        return;
    }
    if message.kind == policy::NOTE
        && let Ok(Renamed { from, .. }) = serde_json::from_str(&message.text)
        && guard::check(&from).is_ok()
        && let Ok(text) = serde_json::to_string(&Renamed {
            from,
            to: WITHHELD.to_owned(),
        })
    {
        message.text = text;
        return;
    }
    WITHHELD.clone_into(&mut message.text);
}

/// What the author's engine sent and vouches for: the ordering engine adds
/// the time.
fn as_sent(messages: &[Message]) -> Vec<Message> {
    let undated = |message: &Message| Message {
        sent_at: None,
        ..message.clone()
    };
    messages.iter().map(undated).collect()
}

pub(super) fn digest<T: Serialize + ?Sized>(value: &T) -> Result<String, Fault> {
    let bytes = serde_json::to_vec(value).map_err(|_| Fault::Invalid)?;
    Ok(hex::encode(crate::auth::digest(&bytes)))
}

async fn guest(db: &mut PgConnection, host: &str, room: &str) -> Result<String, Fault> {
    settings::check(db, host).await?;
    let token = epoch(db, room, Some(host)).await?;
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT FROM croffle.room_offers WHERE room = $1)",
    )
    .bind(room)
    .fetch_one(db)
    .await?
    {
        return Err(Fault::Conflict);
    }
    Ok(token)
}

async fn witness(
    db: &mut PgConnection,
    host: &str,
    room: &str,
    token: &str,
    author: &str,
    item: &str,
    digest: &str,
) -> Result<(), Fault> {
    let others: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT p.domain FROM croffle.local_members m JOIN croffle.remote_people p ON p.id = m.user_id \
         WHERE m.room = $1 AND NOT m.departed AND p.domain <> $2 ORDER BY p.domain",
    ).bind(room).bind(host).fetch_all(&mut *db).await?;
    for domain in others {
        settings::check(db, &domain).await?;
        send(
            db,
            &domain,
            room,
            token,
            json!({"op":"proof","author":author,"item":item,"digest":digest}),
        )
        .await?;
    }
    Ok(())
}

pub(in super::super) async fn submit(
    db: &mut PgConnection,
    host: &str,
    timeline: &super::Timeline,
    before: usize,
) -> Result<(), Fault> {
    let room = &timeline.id;
    let token = guest(db, host, room).await?;
    let messages = &timeline.messages[before..];
    let first = messages.first().ok_or(Fault::Invalid)?;
    let action = json!({"op":"submit","messages":messages});
    let hash = digest(messages)?;
    // Worker retries of the same response must not keep extending the queue
    // while the ordering engine is offline.
    let result = sqlx::query(
        "INSERT INTO croffle.room_approvals (room, epoch, author, item, digest, policy, post) \
         SELECT room, $2, user_id, $4, $5, CASE WHEN $6 THEN policy END, $7 FROM croffle.local_members \
         WHERE room = $1 AND user_id = $3 AND NOT departed ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(&token)
    .bind(&first.author)
    .bind(&first.id)
    .bind(&hash)
    .bind(first.via_bot)
    .bind(pending::kept(db, room, messages).await?.map(Json))
    .execute(&mut *db)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(());
    }
    witness(db, host, room, &token, &first.author, &first.id, &hash).await?;
    send(db, host, room, &token, action).await
}

pub(super) async fn proof(
    db: &mut PgConnection,
    room: &str,
    token: &str,
    author: &str,
    item: &str,
    hash: &str,
) -> Result<(), Fault> {
    if !(policy::valid_id(item) || item == "leave")
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Fault::Invalid);
    }
    // Cross-domain delivery can race installation of the approved roster.
    let inserted = sqlx::query(
        "INSERT INTO croffle.room_approvals (room, epoch, author, item, digest) \
         SELECT $1, $2, $3, $4, $5 WHERE EXISTS ( \
            SELECT FROM croffle.local_rooms r JOIN croffle.local_members m ON m.room = r.id \
            WHERE r.id = $1 AND r.origin IS NOT NULL AND r.status = 'active' \
              AND r.federation_epoch = $2 AND m.user_id = $3 AND NOT m.departed \
            UNION ALL SELECT FROM croffle.room_offers o, jsonb_array_elements(o.proposal->'header'->'members') m \
            WHERE o.room = $1 AND o.epoch = $2 AND m->>'id' = $3 AND NOT (m ? 'left_after')) \
         ON CONFLICT DO NOTHING",
    ).bind(room).bind(token).bind(author).bind(item).bind(hash).execute(db).await?;
    if inserted.rows_affected() != 1 {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

pub(super) async fn post(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    mut messages: Vec<Message>,
) -> Result<(), Fault> {
    let author = messages.first().ok_or(Fault::Invalid)?.author.clone();
    remote(db, domain, &author).await?;
    let publication = if messages.len() == 1 {
        Publication::Single(messages.pop().ok_or(Fault::Invalid)?.into())
    } else {
        Publication::Batch(messages)
    };
    append_remote(db, room, &author, publication).await
}

async fn verify<T: Serialize + Sync + ?Sized>(
    db: &mut PgConnection,
    room: &str,
    token: &str,
    author: &str,
    item: &str,
    payload: &T,
) -> Result<(), Fault> {
    let (origin, remote): (String, Option<String>) = sqlx::query_as(
        "SELECT r.origin, p.domain FROM croffle.local_rooms r JOIN croffle.local_members m ON m.room = r.id \
         LEFT JOIN croffle.remote_people p ON p.id = m.user_id WHERE r.id = $1 AND m.user_id = $2 AND NOT m.departed",
    ).bind(room).bind(author).fetch_optional(&mut *db).await?.ok_or(Fault::Forbidden)?;
    if let Some(domain) = &remote {
        settings::check(db, domain).await?;
        if domain == &origin {
            return Ok(());
        }
    }
    let hash: Option<String> = sqlx::query_scalar(
        "DELETE FROM croffle.room_approvals WHERE room = $1 AND epoch = $2 AND author = $3 AND item = $4 RETURNING digest",
    ).bind(room).bind(token).bind(author).bind(item).fetch_optional(db).await?;
    match hash {
        Some(hash) if hash == digest(payload)? => Ok(()),
        // The host and author have independent queues. Keep the host cursor
        // behind this event until the authenticated author proof arrives.
        None if remote.is_some() => Err(Fault::Limited),
        _ => Err(Fault::Forbidden),
    }
}

pub(super) async fn append(
    db: &mut PgConnection,
    domain: &str,
    room: &str,
    token: &str,
    at: usize,
    messages: Vec<Message>,
) -> Result<(), Fault> {
    let (mut timeline, _) = recent(db, room).await?;
    if at != timeline.count() || !(1..=PAGE).contains(&messages.len()) {
        return Err(Fault::Conflict);
    }
    // A name of the room can be withheld here, and the next one tells of it.
    let latest = timeline.past > 0
        && messages
            .iter()
            .all(|m| m.kind == "message" && m.batch.is_none())
        && policy::recent(&timeline, &messages, None)
        && !repeats(db, room, &messages).await?;
    if !latest {
        (Json(timeline), _) = current(db, room).await?;
    }
    let (from, sent_count) = (timeline.messages.len(), messages.len());
    super::super::check_reactions(db, &timeline, &messages, timeline.count(), false).await?;
    // The author's proof is about the original, whatever is stored here.
    let original = messages
        .iter()
        .any(|m| {
            m.sent_at.is_some()
                || guard::check(&m.text).is_err()
                || m.files.iter().flatten().any(RoomFile::exposed)
        })
        .then(|| as_sent(&messages));
    if latest {
        for mut message in messages {
            withhold(&mut message);
            policy::append_local(&mut timeline, message)?;
        }
        // One that repeats another of these is not a new one.
        if timeline.messages.len() != from + sent_count {
            return Err(Fault::Conflict);
        }
    } else {
        timeline.messages.extend(messages);
        timeline.messages[from..].iter_mut().for_each(withhold);
        policy::retitle(&mut timeline, from);
        policy::validate_local(&timeline)?;
    }
    let sent = original.as_deref().unwrap_or(&timeline.messages[from..]);
    for group in sent.chunk_by(|a, b| a.batch.is_some() && a.batch == b.batch) {
        let first = &group[0];
        verify(db, room, token, &first.author, &first.id, group).await?;
        // Check access at the target's home, even when neither the author
        // nor the ordering host is local. Room-only access stops here.
        if first.via_bot && first.kind == "message" {
            let denied: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM croffle.local_members m JOIN croffle.users u ON u.id = m.user_id \
                 WHERE m.room = $1 AND m.user_id = $2 AND NOT EXISTS (SELECT FROM croffle.local_grants($1) s \
                 WHERE s.owner_id = m.user_id AND s.friend_id = $3 AND s.bot_id = coalesce($4, m.bot_id)))",
            ).bind(room).bind(&first.target).bind(&first.author).bind(first.target_bot).fetch_one(&mut *db).await?;
            if denied {
                return Err(Fault::Forbidden);
            }
        }
    }
    extend(db, &timeline, from, Some(domain), None).await?;
    files::expect(db, room, &timeline.messages, from).await
}

pub(super) fn check_owned(
    members: &[(String, Vec<i64>)],
    actor: &str,
    owned: &[(i64, String)],
) -> Result<(), Fault> {
    let ids = members
        .iter()
        .find(|(user, _)| user == actor)
        .ok_or(Fault::Invalid)?;
    for (index, (id, name)) in owned.iter().enumerate() {
        if !ids.1.contains(id)
            || owned[..index].iter().any(|(bot, _)| bot == id)
            || name.chars().count() > 64
        {
            return Err(Fault::Invalid);
        }
        policy::label(name, 256)?;
    }
    Ok(())
}

pub(in super::super) async fn expand(
    db: &mut PgConnection,
    host: &str,
    room: &str,
    actor: &str,
    known: &[(String, Vec<i64>)],
    members: &[(String, Vec<i64>)],
    owned: &[(i64, String)],
) -> Result<(), Fault> {
    let token = guest(db, host, room).await?;
    let result = sqlx::query(
        "INSERT INTO croffle.room_approvals (room, epoch, author, item, digest, owned) \
         VALUES ($1,$2,$3,'expand',$4,$5) ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(&token)
    .bind(actor)
    .bind(digest(members)?)
    .bind(Json(owned))
    .execute(&mut *db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    send(
        db,
        host,
        room,
        &token,
        json!({"op":"expand","actor":actor,"known":known,"members":members,"owned":owned}),
    )
    .await
}

pub(in super::super) async fn leave(
    db: &mut PgConnection,
    host: &str,
    room: &str,
    actor: &str,
) -> Result<(), Fault> {
    let token = guest(db, host, room).await?;
    let hash = digest(actor)?;
    let result = sqlx::query(
        "INSERT INTO croffle.room_approvals (room, epoch, author, item, digest) \
         VALUES ($1,$2,$3,'leave',$4) ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(&token)
    .bind(actor)
    .bind(&hash)
    .execute(&mut *db)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(());
    }
    witness(db, host, room, &token, actor, "leave", &hash).await?;
    send(db, host, room, &token, json!({"op":"leave","actor":actor})).await
}

pub(super) async fn left(
    db: &mut PgConnection,
    room: &str,
    token: &str,
    actor: &str,
    next: &str,
) -> Result<(), Fault> {
    verify(db, room, token, actor, "leave", actor).await?;
    let (mut timeline, _) = recent(db, room).await?;
    if timeline.direct
        || timeline
            .members
            .iter()
            .filter(|m| m.left_after.is_none())
            .count()
            < 3
    {
        return Err(Fault::Conflict);
    }
    let count = timeline.count();
    let member = timeline
        .members
        .iter_mut()
        .find(|m| m.id == actor)
        .ok_or(Fault::Forbidden)?;
    member.left_after = Some(count);
    let remaining: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.local_members m JOIN croffle.users u ON u.id = m.user_id \
         WHERE m.room = $1 AND NOT m.departed AND m.user_id <> $2)",
    ).bind(room).bind(actor).fetch_one(&mut *db).await?;
    if !remaining {
        timeline.status = "closed".into();
    }
    sqlx::query(
        "UPDATE croffle.local_rooms SET federation_epoch = $3, \
             timeline = jsonb_set($2, '{messages}', timeline->'messages') WHERE id = $1",
    )
    .bind(room)
    .bind(Json(header(timeline)))
    .bind(next)
    .execute(&mut *db)
    .await?;
    pending::strand(db, Some(room), Some(next)).await?;
    if !remaining {
        // A final local departure is not an all-room revocation.
        sqlx::query("DELETE FROM croffle.room_closures WHERE room = $1")
            .bind(room)
            .execute(db)
            .await?;
    }
    Ok(())
}
