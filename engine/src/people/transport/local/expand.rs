//! Grow a local audience without changing the room or copying its history.

use sqlx::types::Json;
use sqlx::{Postgres, Transaction};

use super::{
    AppState, Audience, Fault, Member, Message, Period, RoomBot, Timeline, admit, capacity,
    default_title, dm_key, federated, grant_missing, lock_users, policy,
};

/// A snapshot for review, not admission. The owner of a private Ask has a
/// delivery seat for the worker but no right to inspect the conversation.
pub(crate) async fn roster(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    me: &str,
) -> Result<Vec<(String, Vec<i64>)>, Fault> {
    if !policy::valid_id(room) {
        return Err(Fault::Invalid);
    }
    let members = sqlx::query_as(
        "SELECT m.user_id, m.bot_ids FROM croffle.local_rooms r \
         JOIN croffle.local_members actor ON actor.room = r.id AND actor.user_id = $2 \
         JOIN croffle.local_members m ON m.room = r.id \
         WHERE r.id = $1 AND r.status = 'active' AND NOT actor.departed AND NOT m.departed \
           AND (actor.bot_id IS NULL OR r.timeline->>'direct' IS NULL) \
         ORDER BY m.user_id COLLATE \"C\"",
    )
    .bind(room)
    .bind(me)
    .fetch_all(&mut **tx)
    .await?;
    if members.is_empty() {
        return Err(Fault::Forbidden);
    }
    Ok(members)
}

fn selection<'a>(members: &'a [(String, Vec<i64>)], user: &str) -> Option<&'a [i64]> {
    members
        .iter()
        .find(|(id, _)| id == user)
        .map(|(_, ids)| ids.as_slice())
}

/// The social endpoint normalizes both full selections. Recheck the
/// reviewed audience under the publication lock before admitting additions.
pub(crate) async fn expand(
    state: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    known: Vec<(String, Vec<i64>)>,
    members: Vec<(String, Vec<i64>)>,
    owned: Vec<(i64, String)>,
) -> Result<(), Fault> {
    let me = state.accounts.id().await?;
    expand_as(tx, room, &me, known, members, owned).await
}

/// A peer can propose additions only on a room hosted here and only on
/// behalf of its own authenticated member. Both paths recheck admission.
pub(super) async fn expand_as(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    me: &str,
    known: Vec<(String, Vec<i64>)>,
    members: Vec<(String, Vec<i64>)>,
    owned: Vec<(i64, String)>,
) -> Result<(), Fault> {
    let audience = Audience::new(&members);
    let names = lock_users(tx, &audience.users).await?;
    // Scope the lock itself to a reader. Neither an outsider nor a private
    // Ask owner should be able to probe whether a conversation is still live.
    let (Json(mut timeline), origin): (Json<Timeline>, Option<String>) = sqlx::query_as(
        "SELECT croffle.room_document(r.timeline, r.past), r.origin FROM croffle.local_rooms r \
         JOIN croffle.local_members actor ON actor.room = r.id AND actor.user_id = $2 \
         WHERE r.id = $1 AND r.status = 'active' AND NOT actor.departed \
           AND (r.origin IS NULL OR EXISTS (SELECT FROM croffle.users WHERE id = $2)) \
           AND (actor.bot_id IS NULL OR r.timeline->>'direct' IS NULL) FOR UPDATE OF r",
    )
    .bind(room)
    .bind(me)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Forbidden)?;
    if roster(tx, room, me).await? != known {
        return Err(Fault::Conflict);
    }
    if timeline.direct
        && (members.len() != 2 || selection(&members, me) != Some(&[]) || !owned.is_empty())
    {
        return Err(Fault::Forbidden);
    }
    if known == members
        || known.iter().any(|(user, ids)| {
            selection(&members, user).is_none_or(|next| !ids.iter().all(|id| next.contains(id)))
        })
    {
        return Err(Fault::Invalid);
    }
    let (next, missing) = admit(tx, &audience, names, me, &owned, Some(&timeline)).await?;
    let mut joined = Vec::new();
    let mut changed = Vec::new();
    for (user, ids) in &members {
        match selection(&known, user) {
            Some(old) if old == ids => continue,
            None => joined.push(user.as_str()),
            _ => {}
        }
        changed.push(user.as_str());
    }
    if !joined.is_empty() {
        capacity(tx, &joined).await?;
    }
    let former = former(tx, room).await?;
    // Another ordering engine builds the new audience itself. This one may not
    // know the bot of someone who left before it got the room.
    if origin.is_none() || timeline.members.iter().all(|m| ended(m, &former).is_ok()) {
        merge(&mut timeline, &known, &former, next)?;
        policy::validate_local(&timeline)?;
    }
    if let Some(origin) = origin {
        return federated::expand(tx, &origin, room, me, &known, &members, &owned).await;
    }

    // Never reuse an expanded ordinary room as a DM. The first private Ask
    // remains keyed by its exact selection, and those beside it by none; a
    // collision must not merge two histories.
    let dm = timeline
        .direct
        .then(|| dm_key(&members, true))
        .transpose()?;
    replace_seats(tx, room, &audience, &changed).await?;
    grant_missing(tx, room, me, &missing).await?;
    sqlx::query(
        "UPDATE croffle.local_rooms SET dm = CASE WHEN dm IS NOT NULL THEN $2 END, \
             timeline = $3, past = '[]', past_count = 0 WHERE id = $1",
    )
    .bind(room)
    .bind(dm)
    .bind(Json(&timeline))
    .execute(&mut **tx)
    .await
    .map_err(|err| match err.as_database_error() {
        Some(error) if error.is_unique_violation() => Fault::Conflict,
        _ => Fault::from(err),
    })?;
    federated::audience(tx, room, me).await
}

/// The seats of whoever left, with the bots they had then.
pub(super) async fn former(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
) -> Result<Vec<(String, Vec<i64>)>, Fault> {
    Ok(sqlx::query_as(
        "SELECT user_id, bot_ids FROM croffle.local_members WHERE room = $1 AND departed",
    )
    .bind(room)
    .fetch_all(&mut **tx)
    .await?)
}

/// The membership of `member` that ended, once they are invited again. `former`
/// has the number of a bot that the roster names without one.
pub(super) fn ended(
    member: &Member,
    former: &[(String, Vec<i64>)],
) -> Result<Option<Period>, Fault> {
    let Some(left_after) = member.left_after else {
        return Ok(None);
    };
    let bots = match &member.bot {
        None => member.bots.clone(),
        Some(name) => {
            let Some(&[id]) = selection(former, &member.id) else {
                return Err(Fault::Conflict);
            };
            vec![RoomBot {
                id,
                name: name.clone(),
                allow_bots: false,
            }]
        }
    };
    Ok(Some(Period {
        joined_after: member.joined_after,
        left_after,
        bots,
    }))
}

/// Writes the number of the only bot of `owner` into the messages that leave
/// it out, before that can mean another one.
fn number(messages: &mut [Message], owner: &str, bot: i64) {
    for message in messages {
        if message.via_bot && message.author == owner {
            message.author_bot.get_or_insert(bot);
        }
        if message.kind == "message" && message.target.as_deref() == Some(owner) {
            message.target_bot.get_or_insert(bot);
        }
    }
}

/// Keep existing names, order (including the host) and custom titles. Only
/// newly admitted identities take their labels from the directory or owner,
/// and those who come back, with whatever bots they bring now.
pub(super) fn merge(
    timeline: &mut Timeline,
    known: &[(String, Vec<i64>)],
    former: &[(String, Vec<i64>)],
    mut next: Vec<Member>,
) -> Result<(), Fault> {
    let retitle = !policy::noted(timeline)
        && (timeline.direct
            || (next.len() > known.len()
                && timeline.title == default_title(&timeline.members, false)?));
    for member in &mut timeline.members {
        let index = next.iter().position(|m| m.id == member.id);
        if let Some(ended) = ended(member, former)? {
            let Some(index) = index else { continue };
            if member.bot.is_some()
                && let [bot] = ended.bots.as_slice()
            {
                number(&mut timeline.messages, &member.id, bot.id);
            }
            let mut earlier = std::mem::take(&mut member.earlier);
            earlier.push(ended);
            *member = Member {
                joined_after: timeline.messages.len(),
                earlier,
                ..next.remove(index)
            };
            continue;
        }
        let added = next.remove(index.ok_or(Fault::Conflict)?);
        if !member.has_bots() {
            member.bot = added.bot;
            member.bots = added.bots;
            continue;
        }
        if added.bots.is_empty() {
            continue;
        }
        // The old scalar address meant this exact bot, not whichever bot
        // sorts first now. Follow-ups have an author but never a target.
        if let Some(name) = member.bot.take() {
            let Some(&[id]) = selection(known, &member.id) else {
                return Err(Fault::Conflict);
            };
            member.bots.push(RoomBot {
                id,
                name,
                allow_bots: false,
            });
            number(&mut timeline.messages, &member.id, id);
        }
        for bot in added.bots {
            if !member.bots.iter().any(|old| old.id == bot.id) {
                member.bots.push(bot);
            }
        }
        member.bots.sort_unstable_by_key(|bot| bot.id);
    }
    // Record the boundary in the log, not in the delivery cursor: a later
    // expansion or a delayed delivery must not move it past new messages.
    for member in &mut next {
        member.joined_after = timeline.messages.len();
    }
    timeline.members.extend(next);
    if retitle {
        timeline.title = default_title(&timeline.members, timeline.direct)?;
    }
    Ok(())
}

/// Selections are immutable per row. Only new seats start at version zero;
/// changed seats keep every counter from the previous row. Those of people who
/// come back had no delivery of the present membership, like new ones.
pub(super) async fn replace_seats(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    audience: &Audience<'_>,
    changed: &[&str],
) -> Result<(), Fault> {
    sqlx::query(
        "WITH prior AS (DELETE FROM croffle.local_members WHERE room = $1 AND user_id = ANY($2) \
             RETURNING user_id, version, CASE WHEN departed THEN -1 ELSE delivered END AS delivered, policy, read_seq), \
         seats AS (SELECT user_id, ARRAY(SELECT bot_id FROM \
                      unnest($3::text[], $4::bigint[]) AS chosen(owner_id, bot_id) \
                      WHERE owner_id = user_id ORDER BY bot_id) AS ids \
                   FROM unnest($2::text[]) AS changed(user_id)) \
         INSERT INTO croffle.local_members (room, user_id, bot_id, bot_ids, version, delivered, policy, read_seq) \
         SELECT $1, user_id, ids[1], ids, coalesce(version, 0), coalesce(delivered, -1), coalesce(policy, 0), \
                coalesce(read_seq, 0) \
         FROM seats LEFT JOIN prior USING (user_id)",
    )
    .bind(room)
    .bind(changed)
    .bind(&audience.owners)
    .bind(&audience.bots)
    .execute(&mut **tx)
    .await?;
    // Invalidate work authorized for the old audience. Updating the timeline
    // then advances every seat's delivery version via local_advance.
    sqlx::query(
        "UPDATE croffle.local_members SET policy = policy + 1 WHERE room = $1 AND NOT departed",
    )
    .bind(room)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
