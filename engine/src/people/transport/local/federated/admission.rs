//! A proposal carries the frozen public labels and the exact bot numbers
//! (including single-bot seats), not user records or permission claims.
//! Reconstruct expansion from our own prefix, never from a replacement log.

use super::super::{
    Audience, MAX_ROOMS, Member, admit, capacity, dm_key, expand, grant_missing, lock_users,
};
use super::{
    Fault, Json, Message, PAGE, Postgres, Proposal, Selection, Timeline, Transaction, files, json,
    normalize_roster, pending, policy, posts, send,
};

fn active(proposal: &Proposal) -> Result<Selection, Fault> {
    let timeline = &proposal.header;
    if !timeline.messages.is_empty()
        || timeline.status != "active"
        || timeline.members.len() != proposal.seats.len()
        || timeline
            .members
            .first()
            .is_none_or(|m| m.id != timeline.host)
        || proposal.prior > i32::MAX as usize
    {
        return Err(Fault::Invalid);
    }
    policy::label(&timeline.title, 120)?;
    let mut active = Vec::new();
    for (index, member) in timeline.members.iter().enumerate() {
        let (_, ids) = proposal
            .seats
            .iter()
            .find(|(id, _)| *id == member.id)
            .ok_or(Fault::Invalid)?;
        if timeline.members[..index].iter().any(|m| m.id == member.id)
            || member.joined_after > proposal.prior
            || member
                .left_after
                .is_some_and(|n| n < member.joined_after || n > proposal.prior)
            || member.allow_bots
            || member.bots.iter().any(|b| b.allow_bots)
            || (ids.len() == 1) != member.bot.is_some()
            || (ids.len() == 1 && !member.bots.is_empty())
            || (ids.len() != 1 && !member.bots.iter().map(|b| b.id).eq(ids.iter().copied()))
        {
            return Err(Fault::Invalid);
        }
        policy::label(&member.name, 80)?;
        for label in member.bot.iter().chain(member.bots.iter().map(|b| &b.name)) {
            policy::label(label, 256)?;
            if label.chars().count() > 64 {
                return Err(Fault::Invalid);
            }
        }
        if member.left_after.is_none() {
            active.push((member.id.clone(), ids.clone()));
        }
    }
    normalize_roster(&mut active)?;
    Ok(active)
}

fn labels(actor: &Member, ids: &[i64]) -> Vec<(i64, String)> {
    if let (Some(name), [id]) = (&actor.bot, ids) {
        vec![(*id, name.clone())]
    } else {
        actor.bots.iter().map(|b| (b.id, b.name.clone())).collect()
    }
}

#[derive(sqlx::FromRow)]
struct Existing {
    origin: Option<String>,
    federation_epoch: Option<String>,
    #[sqlx(json)]
    timeline: Timeline,
}

struct Admission {
    active: Selection,
    missing: Vec<i64>,
    current: Option<Timeline>,
    locals: Vec<String>,
}

async fn review(
    tx: &mut Transaction<'_, Postgres>,
    domain: &str,
    proposal: &Proposal,
) -> Result<Admission, Fault> {
    let header = &proposal.header;
    let room = &header.id;
    let members = active(proposal)?;
    let audience = Audience::new(&members);
    let names = lock_users(tx, &audience.users).await?;
    let locals: Vec<String> = sqlx::query_scalar("SELECT id FROM croffle.users WHERE id = ANY($1)")
        .bind(&audience.users)
        .fetch_all(&mut **tx)
        .await?;
    if locals.is_empty() {
        return Err(Fault::Forbidden);
    }
    let existing: Option<Existing> = sqlx::query_as(
        "SELECT origin, federation_epoch, timeline FROM croffle.local_rooms WHERE id = $1 FOR UPDATE",
    ).bind(room).fetch_optional(&mut **tx).await?;
    let actor = header
        .members
        .iter()
        .find(|m| m.id == proposal.actor && m.left_after.is_none())
        .ok_or(Fault::Forbidden)?;
    if header.direct && (actor.has_bots() || header.members.len() != 2) {
        return Err(Fault::Forbidden);
    }
    let ids = members
        .iter()
        .find(|(user, _)| *user == actor.id)
        .ok_or(Fault::Invalid)?;
    let owned = if locals.contains(&actor.id) {
        // Only a receipt for our exact reviewed expansion can bring a local
        // owner's bots without standing shares. Ignore wire-supplied labels.
        let token = existing
            .as_ref()
            .and_then(|r| r.federation_epoch.as_deref())
            .ok_or(Fault::Forbidden)?;
        let Json(owned): Json<Vec<(i64, String)>> = sqlx::query_scalar(
            "SELECT owned FROM croffle.room_approvals WHERE room = $1 AND epoch = $2 \
             AND author = $3 AND item = 'expand' AND digest = $4",
        )
        .bind(room)
        .bind(token)
        .bind(&actor.id)
        .bind(posts::digest(&members)?)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Forbidden)?;
        owned
    } else {
        labels(actor, &ids.1)
    };
    let mut current = match existing {
        Some(old)
            if old.origin.as_deref() == Some(domain)
                && old.timeline.status == "active"
                && old.timeline.messages.len() == proposal.prior
                && old.timeline.direct == header.direct
                && old.timeline.host == header.host =>
        {
            Some(old.timeline)
        }
        Some(_) => return Err(Fault::Conflict),
        None => {
            // An unrelated domain knowing IDs is not a room host. A new
            // replica cannot supply a local speaker, former seat or private
            // requester's consent, even in pre-admission history.
            let trusted: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM croffle.remote_people WHERE id = ANY($1) AND domain = $2) \
                 AND NOT EXISTS (SELECT FROM croffle.people_hosts WHERE room = $3) \
                 AND NOT EXISTS (SELECT FROM croffle.people_rooms WHERE id = $3)",
            ).bind(&audience.users).bind(domain).bind(room).fetch_one(&mut **tx).await?;
            let departed: Vec<&str> = header
                .members
                .iter()
                .filter(|m| m.left_after.is_some())
                .map(|m| m.id.as_str())
                .collect();
            if !trusted
                || header.direct && proposal.prior != 0
                || sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT FROM croffle.users WHERE id = ANY($1))",
                )
                .bind(&departed)
                .fetch_one(&mut **tx)
                .await?
            {
                return Err(Fault::Forbidden);
            }
            None
        }
    };
    let (mut next, missing) =
        admit(tx, &audience, names, &actor.id, &owned, current.as_ref()).await?;
    let mut added = Vec::new();
    for member in &mut next {
        let previous = current
            .as_ref()
            .and_then(|r| r.members.iter().find(|old| old.id == member.id));
        if previous.is_some_and(|old| old.left_after.is_some()) {
            return Err(Fault::Forbidden);
        }
        if previous.is_none() {
            let proposed = header
                .members
                .iter()
                .find(|m| m.id == member.id)
                .ok_or(Fault::Invalid)?;
            if locals.contains(&member.id) {
                if proposed.joined_after != proposal.prior {
                    return Err(Fault::Forbidden);
                }
                added.push(member.id.as_str());
            } else {
                // Previously admitted contacts can have frozen names.
                member.name.clone_from(&proposed.name);
            }
            member.joined_after = proposed.joined_after;
            if *member != *proposed {
                return Err(Fault::Forbidden);
            }
        }
    }
    if !added.is_empty() {
        capacity(tx, &added).await.map_err(|e| {
            if e == Fault::Limited {
                Fault::Conflict
            } else {
                e
            }
        })?;
    }
    if let Some(old) = current.as_mut() {
        let known = expand::roster(tx, room, &actor.id).await?;
        if known == members
            || known.iter().any(|(id, bots)| {
                !members
                    .iter()
                    .any(|(user, ids)| user == id && bots.iter().all(|b| ids.contains(b)))
            })
        {
            return Err(Fault::Invalid);
        }
        expand::merge(old, &known, next)?;
        if old.members != header.members || old.title != header.title {
            return Err(Fault::Conflict);
        }
        policy::validate_local(old)?;
    }
    Ok(Admission {
        active: members,
        missing,
        current,
        locals,
    })
}

pub(super) async fn offer(
    tx: &mut Transaction<'_, Postgres>,
    domain: &str,
    room: &str,
    token: &str,
    mut proposal: Proposal,
) -> Result<(), Fault> {
    if proposal.header.id != room {
        return Err(Fault::Invalid);
    }
    normalize_roster(&mut proposal.seats)?;
    review(tx, domain, &proposal).await?;
    let inserted = sqlx::query(
        "INSERT INTO croffle.room_offers (room, origin, epoch, proposal) SELECT $1, $2, $3, $4 \
         WHERE (SELECT count(*) FROM croffle.room_offers WHERE origin = $2) < $5 \
         AND NOT EXISTS (SELECT FROM croffle.local_rooms WHERE id = $1 AND federation_epoch = $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(room)
    .bind(domain)
    .bind(token)
    .bind(Json(&proposal))
    .bind(MAX_ROOMS)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    send(tx, domain, room, token, json!({"op":"ready"})).await
}

#[derive(sqlx::FromRow)]
struct Stage {
    #[sqlx(json)]
    proposal: Proposal,
    received: i32,
    existing: bool,
}

pub(super) async fn install(
    tx: &mut Transaction<'_, Postgres>,
    domain: &str,
    room: &str,
    token: &str,
    at: usize,
    mut messages: Vec<Message>,
) -> Result<(), Fault> {
    let stage: Stage = sqlx::query_as(
        "SELECT o.proposal, jsonb_array_length(o.messages) AS received, \
         EXISTS (SELECT FROM croffle.local_rooms WHERE id = o.room) AS existing \
         FROM croffle.room_offers o WHERE o.room = $1 AND o.origin = $2 AND o.epoch = $3 FOR UPDATE",
    ).bind(room).bind(domain).bind(token).fetch_optional(&mut **tx).await?.ok_or(Fault::Conflict)?;
    let proposal = stage.proposal;
    let expected = if stage.existing {
        proposal.prior
    } else {
        stage.received as usize
    };
    if at != expected
        || expected > proposal.prior
        || messages.len() != (proposal.prior - expected).min(PAGE)
    {
        return Err(Fault::Conflict);
    }
    let end = at + messages.len();
    if !messages.is_empty() {
        for msg in &mut messages {
            posts::withhold(msg);
            if !msg.text.is_empty() || (msg.files.is_none() && msg.batch.is_none()) {
                crate::people::check_text(&msg.text, crate::people::MAX_TEXT)?;
            }
            if !policy::valid_id(&msg.id)
                || !policy::valid_id(&msg.author)
                || msg.kind.len() > 8
                || [
                    msg.batch.as_deref(),
                    msg.reply_to.as_deref(),
                    msg.target.as_deref(),
                ]
                .into_iter()
                .flatten()
                .any(|id| !policy::valid_id(id))
            {
                return Err(Fault::Invalid);
            }
            policy::label(&msg.kind, 8)?;
        }
        sqlx::query("UPDATE croffle.room_offers SET messages = messages || $2 WHERE room = $1")
            .bind(room)
            .bind(Json(messages))
            .execute(&mut **tx)
            .await?;
    }
    if end < proposal.prior {
        return send(tx, domain, room, token, json!({"op":"more","at":end})).await;
    }
    let approved = review(tx, domain, &proposal).await?;
    let Json(history): Json<Vec<Message>> =
        sqlx::query_scalar("DELETE FROM croffle.room_offers WHERE room = $1 RETURNING messages")
            .bind(room)
            .fetch_one(&mut **tx)
            .await?;
    let audience = Audience::new(&approved.active);
    let direct = proposal.header.direct;
    let dm = (direct || (approved.current.is_none() && proposal.header.members.len() == 2))
        .then(|| dm_key(&approved.active, direct))
        .transpose()?;
    if let Some(timeline) = approved.current {
        expand::replace_seats(tx, room, &audience, &audience.users).await?;
        sqlx::query(
            "UPDATE croffle.local_rooms SET timeline = $2, \
             dm = CASE WHEN dm IS NOT NULL THEN $3 END, federation_epoch = $4 WHERE id = $1",
        )
        .bind(room)
        .bind(Json(&timeline))
        .bind(dm)
        .bind(token)
        .execute(&mut **tx)
        .await
        .map_err(conflict)?;
        files::expect(tx, room, &timeline.messages).await?;
    } else {
        let mut timeline = proposal.header;
        if history.iter().any(|m| {
            approved.locals.contains(&m.author)
                || m.target
                    .as_ref()
                    .is_some_and(|t| approved.locals.contains(t))
        }) {
            return Err(Fault::Forbidden);
        }
        timeline.messages = history;
        policy::validate_local(&timeline)?;
        let inserted = sqlx::query(
            "INSERT INTO croffle.local_rooms (id, origin, federation_epoch, timeline, dm) \
             SELECT $1, $2, $3, $4, CASE WHEN NOT EXISTS ( \
                SELECT FROM croffle.local_rooms WHERE dm = $5 AND status = 'active') THEN $5 END \
             ON CONFLICT DO NOTHING",
        )
        .bind(room)
        .bind(domain)
        .bind(token)
        .bind(Json(&timeline))
        .bind(dm)
        .execute(&mut **tx)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(Fault::Conflict);
        }
        expand::replace_seats(tx, room, &audience, &audience.users).await?;
        files::expect(tx, room, &timeline.messages).await?;
    }
    grant_missing(tx, room, &proposal.actor, &approved.missing).await?;
    pending::strand(tx, Some(room), Some(token)).await
}

fn conflict(error: sqlx::Error) -> Fault {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        Fault::Conflict
    } else {
        Fault::from(error)
    }
}
