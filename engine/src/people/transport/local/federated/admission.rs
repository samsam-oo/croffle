//! A proposal carries the frozen public labels and the exact bot numbers
//! (including single-bot seats), not user records or permission claims.
//! Reconstruct expansion from our own prefix, never from a replacement log.

use super::super::{
    Audience, MAX_ROOMS, Member, admit, capacity, dm_key, expand, grant_missing, lock_users,
};
use super::{
    Fault, Json, Message, PAGE, Postgres, Proposal, Selection, Timeline, Transaction, files, json,
    normalize_roster, normalize_seats, pending, policy, posts, send,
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
            || policy::former(member).is_err()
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
    /// The closed copy of a room that everyone here had left.
    vacated: Option<Timeline>,
    locals: Vec<String>,
}

/// Whether nobody of this engine is left in `room`, so that its copy ended
/// with them and not with the room.
async fn deserted(tx: &mut Transaction<'_, Postgres>, room: &str) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT FROM croffle.local_members m \
         JOIN croffle.users u ON u.id = m.user_id WHERE m.room = $1 AND NOT m.departed)",
    )
    .bind(room)
    .fetch_one(&mut **tx)
    .await?)
}

/// What the host says of the people of this engine who are still away is what
/// they left with. Whoever comes back is checked with the new audience.
async fn still_away(
    tx: &mut Transaction<'_, Postgres>,
    old: &Timeline,
    header: &Timeline,
    returning: &[String],
) -> Result<(), Fault> {
    let both = header.members.iter().chain(&old.members);
    let ids: Vec<&str> = both.map(|m| m.id.as_str()).collect();
    let own: Vec<String> = sqlx::query_scalar("SELECT id FROM croffle.users WHERE id = ANY($1)")
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await?;
    let known = |member: &&Member| own.contains(&member.id) && !returning.contains(&member.id);
    let away =
        |room: &Timeline| -> Vec<Member> { room.members.iter().filter(known).cloned().collect() };
    if away(header) != away(old) {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

/// The posts that this engine had before everyone here left stay as they are.
/// Only the number of a bot may be added, which the roster left out then: a
/// person of this engine has the bot `seats` says.
fn resume(
    old: Vec<Message>,
    mut history: Vec<Message>,
    seats: &[(String, Vec<i64>)],
) -> Result<Vec<Message>, Fault> {
    if old.len() > history.len() {
        return Err(Fault::Conflict);
    }
    let bot = |owner: Option<&str>, had: Option<i64>, has: Option<i64>| {
        let own = seats.iter().find(|(id, _)| Some(id.as_str()) == owner);
        match (had, has) {
            (None, Some(bot)) => own.is_none_or(|(_, ids)| *ids == [bot]),
            _ => had == has,
        }
    };
    for (had, has) in old.into_iter().zip(&mut history) {
        if had.id != has.id
            || !bot(Some(&had.author), had.author_bot, has.author_bot)
            || !bot(had.target.as_deref(), had.target_bot, has.target_bot)
        {
            return Err(Fault::Forbidden);
        }
        *has = Message {
            author_bot: has.author_bot,
            target_bot: has.target_bot,
            ..had
        };
    }
    Ok(history)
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
        "SELECT origin, federation_epoch, croffle.room_document(timeline, past) AS timeline FROM croffle.local_rooms WHERE id = $1 FOR UPDATE",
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
    let mut vacated = None;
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
        Some(old)
            if old.origin.as_deref() == Some(domain)
                && old.timeline.status == "closed"
                && old.timeline.messages.len() <= proposal.prior
                && !header.direct
                && old.timeline.host == header.host
                && deserted(tx, room).await? =>
        {
            still_away(tx, &old.timeline, header, &locals).await?;
            vacated = Some(old.timeline);
            None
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
    let mut former = expand::former(tx, room).await?;
    let mut added = Vec::new();
    for member in &mut next {
        let previous = (current.as_ref().or(vacated.as_ref()))
            .and_then(|r| r.members.iter().find(|old| old.id == member.id));
        let left = previous.is_some_and(|old| old.left_after.is_some());
        if previous.is_none() || left || vacated.is_some() {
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
                if let Some(old) = previous {
                    member.earlier.clone_from(&old.earlier);
                    member.earlier.extend(expand::ended(old, &former)?);
                }
            } else {
                // Previously admitted contacts can have frozen names.
                member.name.clone_from(&proposed.name);
                // Whoever left before this engine got the room has no seat
                // here, and the host alone knows which bot was theirs.
                if left
                    && !former.iter().any(|(id, _)| *id == member.id)
                    && let Some(period) = proposed.earlier.last()
                {
                    let ids = period.bots.iter().map(|bot| bot.id).collect();
                    former.push((member.id.clone(), ids));
                }
                member.earlier.clone_from(&proposed.earlier);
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
        expand::merge(old, &known, &former, next)?;
        if old.members != header.members || old.title != header.title {
            return Err(Fault::Conflict);
        }
        policy::validate_local(old)?;
    }
    Ok(Admission {
        active: members,
        missing,
        current,
        vacated,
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
    normalize_seats(&mut proposal.seats)?;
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
         EXISTS (SELECT FROM croffle.local_rooms WHERE id = o.room AND status = 'active') AS existing \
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
    let needed = super::needs(&json!(messages));
    let users: Vec<&str> = proposal
        .header
        .members
        .iter()
        .filter(|member| member.left_after.is_none())
        .map(|member| member.id.as_str())
        .collect();
    if !super::behind(tx, &users, &needed).await?.is_empty() {
        return Err(Fault::Forbidden);
    }
    for feature in needed {
        if !super::supports(tx, domain, feature).await? {
            return Err(Fault::Forbidden);
        }
    }
    if !messages.is_empty() {
        for msg in &mut messages {
            posts::withhold(msg);
            if !msg.text.is_empty()
                || (msg.files.is_none() && msg.batch.is_none() && msg.of.is_none())
            {
                crate::people::check_text(&msg.text, crate::people::MAX_TEXT)?;
            }
            if !policy::valid_id(&msg.id)
                || !policy::valid_id(&msg.author)
                || msg.kind.len() > 8
                || [
                    msg.batch.as_deref(),
                    msg.reply_to.as_deref(),
                    msg.target.as_deref(),
                    msg.of.as_deref(),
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
            "UPDATE croffle.local_rooms SET timeline = $2, past = '[]', past_count = 0, \
             dm = CASE WHEN dm IS NOT NULL THEN $3 END, federation_epoch = $4 WHERE id = $1",
        )
        .bind(room)
        .bind(Json(&timeline))
        .bind(dm)
        .bind(token)
        .execute(&mut **tx)
        .await
        .map_err(conflict)?;
    } else if let Some(old) = approved.vacated {
        let mut timeline = proposal.header;
        let seats: Selection = sqlx::query_as(
            "SELECT m.user_id, m.bot_ids FROM croffle.local_members m \
             JOIN croffle.users u ON u.id = m.user_id WHERE m.room = $1",
        )
        .bind(room)
        .fetch_all(&mut **tx)
        .await?;
        timeline.messages = resume(old.messages, history, &seats)?;
        policy::validate_local(&timeline)?;
        crate::people::edits::check_seats(&timeline, &timeline.messages, &proposal.seats, 0)?;
        reseat(tx, room, &proposal.seats, &approved.active).await?;
        sqlx::query(
            "UPDATE croffle.local_rooms SET timeline = $2, past = '[]', past_count = 0, dm = NULL, federation_epoch = $3 \
             WHERE id = $1",
        )
        .bind(room)
        .bind(Json(&timeline))
        .bind(token)
        .execute(&mut **tx)
        .await?;
        files::expect(tx, room, &timeline.messages, 0).await?;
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
        crate::people::edits::check_seats(&timeline, &timeline.messages, &proposal.seats, 0)?;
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
        files::expect(tx, room, &timeline.messages, 0).await?;
    }
    grant_missing(tx, room, &proposal.actor, &approved.missing).await?;
    pending::strand(tx, Some(room), Some(token)).await
}

/// The seats of a room that goes on here: of everyone in it, and of the people
/// of other engines whom this one knew, with the bots they had last. The
/// document then tells who of them has left since.
async fn reseat(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    seats: &Selection,
    active: &Selection,
) -> Result<(), Fault> {
    let known: Vec<String> = sqlx::query_scalar(
        "SELECT m.user_id FROM croffle.local_members m \
         JOIN croffle.remote_people p ON p.id = m.user_id WHERE m.room = $1",
    )
    .bind(room)
    .fetch_all(&mut **tx)
    .await?;
    let seats: Selection = seats
        .iter()
        .filter(|(user, _)| known.contains(user) || active.iter().any(|(id, _)| id == user))
        .cloned()
        .collect();
    let audience = Audience::new(&seats);
    expand::replace_seats(tx, room, &audience, &audience.users).await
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
