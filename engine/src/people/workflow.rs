//! The answering engine's private side of a room. Claim before spending an
//! AI call, and commit the exact public message before attempting delivery.
//! Neither a database transaction nor a model waits for a human or a peer.

use std::time::Duration;

use sqlx::PgConnection;
use sqlx::types::Json;
use tokio::time::{self, MissedTickBehavior};

use super::edits::Latest;
use super::parts::Parts;
use super::{
    Local, MAX_TEXT, Message, Notice, Pending, ai, check_text, id, locked, transport, turn,
};
use crate::Fault;
use crate::http::AppState;

/// How long a claim lasts unless renewed, and how often it is.
const CLAIM: Duration = Duration::from_secs(30);
const RENEW: Duration = Duration::from_secs(2);

fn child<'a>(local: &'a Local, parent: &str) -> Option<&'a Message> {
    local
        .room
        .messages
        .iter()
        .find(|m| m.reply_to.as_deref() == Some(parent))
}

fn addressed(local: &Local, question: &Message) -> bool {
    question.kind == "message"
        && question.target.as_ref() == Some(&local.me)
        && local.room.stayed(question, &[&question.author, &local.me])
}

fn active_question(local: &Local, question: &Message) -> bool {
    local.room.status == "active"
        && addressed(local, question)
        && local.acting(question.target_bot).is_ok()
        && local.room.messages.contains(question)
        && !Latest::of(&local.room.messages).deleted(question)
}

fn unanswered(local: &Local, question: &Message) -> bool {
    active_question(local, question) && child(local, &question.id).is_none()
}

fn author_bot(question: &Message, via_bot: bool) -> Option<i64> {
    if via_bot { question.target_bot } else { None }
}

fn message(
    local: &Local,
    question: &Message,
    parent: &str,
    kind: &str,
    text: String,
    via_bot: bool,
) -> Result<Message, Fault> {
    Ok(Message {
        id: id()?,
        author: local.me.clone(),
        author_bot: author_bot(question, via_bot),
        kind: kind.to_owned(),
        target: None,
        target_bot: None,
        batch: None,
        reply_to: Some(parent.to_owned()),
        text,
        via_bot,
        quote: None,
        sent_at: None,
        files: None,
        of: None,
        emoji: None,
        on: None,
    })
}

/// Delivers what is due and returns the questions to [`answer`], the oldest
/// of each bot. Never waits for a model.
pub(super) async fn advance(state: &AppState, local: Local) -> Result<Vec<Message>, Fault> {
    if let Some(decision) = reconcile(state, &local).await? {
        transport::post(state, &local.room.id, decision).await?;
        return Ok(Vec::new());
    }
    let latest = Latest::of(&local.room.messages);
    let mut questions: Vec<Message> = Vec::new();
    for message in &local.room.messages {
        if addressed(&local, message)
            && !latest.deleted(message)
            && child(&local, &message.id).is_none()
            && !questions.iter().any(|q| q.target_bot == message.target_bot)
        {
            questions.push(message.clone());
        }
    }
    Ok(questions)
}

#[derive(sqlx::FromRow)]
struct Claim {
    revision: i64,
    response: Option<Json<Message>>,
    expired: bool,
}

/// Whether another question to the same bot is being answered: they share a
/// chat, and the later one should see the earlier answer.
async fn busy(db: &mut PgConnection, room: &str, question: &Message) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.people_requests \
         WHERE room = $1 AND question_id <> $2 AND response IS NULL AND alive_until > now() \
           AND (question->>'target_bot')::bigint IS NOT DISTINCT FROM $3)",
    )
    .bind(room)
    .bind(&question.id)
    .bind(question.target_bot)
    .fetch_one(db)
    .await?)
}

/// Renews the claim of `question` and returns why it ended: the room closed,
/// its audience changed, or the requester left or deleted the question. That
/// ends the turn.
async fn lapsed(state: &AppState, local: &Local, question: &Message) -> Fault {
    let mut tick = time::interval(RENEW);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let renewed = async {
            if local.local_policy.is_some() {
                transport::refresh(state).await?;
            }
            let claims = sqlx::query(
                "UPDATE croffle.people_requests p \
                 SET alive_until = clock_timestamp() + make_interval(secs => $4) \
                 FROM croffle.people_rooms r \
                 WHERE p.room = $1 AND p.question_id = $2 AND p.revision = $3 \
                   AND p.response IS NULL \
                   AND r.id = p.room AND r.status = 'active' AND r.revision = $3",
            )
            .bind(&local.room.id)
            .bind(&question.id)
            .bind(local.revision)
            .bind(CLAIM.as_secs_f64())
            .execute(&state.pool)
            .await?;
            Ok(claims.rows_affected() == 1)
        };
        match renewed.await {
            Ok(true) => {}
            Ok(false) => return Fault::Conflict,
            Err(fault) => return fault,
        }
    }
}

/// Answers `question` unless somebody does or did. Its turn runs once at
/// most: an interrupted one gets the same neutral reply as a failed one, not
/// a fresh charge, and what it did is not done again.
pub(super) async fn answer(state: &AppState, room: &str, question: &Message) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    let mut local = locked(&mut tx, room).await?;
    // A stale worker snapshot must not start another turn after delivery.
    if !unanswered(&local, question) {
        return Ok(());
    }
    let claim: Option<Claim> = sqlx::query_as(
        "SELECT revision, response, alive_until < now() AS expired \
         FROM croffle.people_requests WHERE room = $1 AND question_id = $2",
    )
    .bind(room)
    .bind(&question.id)
    .fetch_optional(&mut *tx)
    .await?;
    // Dropped before the answer is posted, they take back what is shown.
    let mut parts = None;
    let answer = if let Some(claim) = claim {
        if let Some(Json(response)) = claim.response {
            if !response.via_bot || response.author_bot != question.target_bot {
                return Err(Fault::Conflict);
            }
            if claim.revision == local.revision {
                tx.commit().await?;
                return deliver(state, &local, question, response).await;
            }
        } else if !claim.expired
            && (local.local_policy.is_none() || claim.revision == local.revision)
        {
            // Promotion can change the exact question under a running
            // worker. Its stale claim need not block the room until expiry.
            return Ok(());
        }
        // An undelivered answer for an earlier roster is stale. Use a fresh
        // ID: the previous attempt may have reached the host already.
        None
    } else {
        if busy(&mut tx, room, question).await? {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO croffle.people_requests (room, question, revision, alive_until) \
             VALUES ($1, $2, $3, clock_timestamp() + make_interval(secs => $4))",
        )
        .bind(room)
        .bind(Json(question))
        .bind(local.revision)
        .bind(CLAIM.as_secs_f64())
        .execute(&mut *tx)
        .await?;
        let admitted = turn::admit(&mut tx, room).await?;
        tx.commit().await?;
        let bot = local.acting(question.target_bot)?;
        let shown = parts.insert(Parts::new(state, &local, question, bot));
        let result = if admitted {
            tokio::select! {
                result = ai::answer(state, &local, question, bot, shown) => result,
                fault = lapsed(state, &local, question) => Err(fault),
            }
        } else {
            Err(Fault::Limited)
        };
        if let Err(fault) = &result {
            tracing::warn!(people.fault = fault.code(), "shared room answer failed");
            shown.gone();
        }
        if local.local_policy.is_some() {
            transport::refresh(state).await?;
        }
        let revision = local.revision;
        tx = state.pool.begin().await?;
        local = locked(&mut tx, room).await?;
        if !unanswered(&local, question) {
            return Ok(());
        }
        result.ok().filter(|_| local.revision == revision)
    };
    if answer.is_none() {
        parts = None;
    }
    let ai::Answer { text, offer } = answer.unwrap_or_else(|| ai::Answer {
        text: ai::DECLINE.to_owned(),
        offer: None,
    });
    let kind = if offer.is_some() { "offer" } else { "reply" };
    // A direct answer sees prior turns. Consent covers only this question,
    // so never pass a draft from that conversation to the owner.
    let proposal = offer.filter(|_| !local.room.direct);
    let response = message(&local, question, &question.id, kind, text, true)?;
    let saved = sqlx::query(
        "UPDATE croffle.people_requests SET response = $3, draft = $4, revision = $5 \
         WHERE room = $1 AND question_id = $2 AND (response IS NULL OR revision <> $5)",
    )
    .bind(room)
    .bind(&question.id)
    .bind(Json(&response))
    .bind(proposal.as_ref().map_or("", |p| p.draft.as_str()))
    .bind(local.revision)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if saved.rows_affected() == 1 {
        deliver(state, &local, question, response).await?;
        if let Some(parts) = parts {
            parts.posted();
        }
    }
    Ok(())
}

/// Posts the `response` to `question` that was made for `local`. Meanwhile the
/// owner of the bot can have left, the room closed or the question been deleted.
/// Then nobody waits for it, which is no failure.
async fn deliver(
    state: &AppState,
    local: &Local,
    question: &Message,
    response: Message,
) -> Result<(), Fault> {
    let room = &local.room.id;
    let posted = transport::post_at_revision(state, room, response, Some(local.revision)).await;
    if posted != Err(Fault::Conflict) || local.local_policy.is_none() {
        return posted;
    }
    transport::refresh(state).await?;
    if unanswered(&super::local(state, room).await?, question) {
        posted
    } else {
        Ok(())
    }
}

/// A room message alone cannot create a private request. Both ends of the
/// link must equal what this engine recorded, including the original sender,
/// bot attribution, text and the locally generated offer ID.
#[derive(sqlx::FromRow)]
struct Sent {
    question: Json<Message>,
    response: Json<Message>,
}

impl Sent {
    fn matches(&self, local: &Local) -> bool {
        active_question(local, &self.question)
            && self.response.author == local.me
            && self.response.via_bot
            && self.response.author_bot == self.question.target_bot
            && child(local, &self.question.id).is_some_and(|m| m.numbered(&self.response))
    }

    fn consent<'a>(&self, local: &'a Local) -> Option<&'a Message> {
        let consent = child(local, &self.response.id)?;
        (self.response.kind == "offer"
            && consent.author == self.question.author
            && !consent.via_bot
            && consent.author_bot.is_none())
        .then_some(consent)
    }

    fn pending(&self, local: &Local, request: &str) -> bool {
        self.matches(local)
            && self
                .consent(local)
                .is_some_and(|m| m.kind == "confirm" && m.id == request)
            && child(local, request).is_none()
    }
}

#[derive(sqlx::FromRow)]
struct Outbox {
    #[sqlx(flatten)]
    sent: Sent,
    decision: Option<Json<Message>>,
}

/// Only outstanding sends and unconfirmed offers need attention. The
/// append-only timeline itself remembers completed or cancelled exchanges.
async fn reconcile(state: &AppState, local: &Local) -> Result<Option<Message>, Fault> {
    // Leave unaccepted proposals on disk. In a quiet room there may be
    // many of them and no work at all.
    let completed: Vec<&str> = local
        .room
        .messages
        .iter()
        .filter(|m| {
            m.author == local.me
                && (m.kind == "reply" || (m.kind == "offer" && child(local, &m.id).is_some()))
        })
        .filter_map(|m| m.reply_to.as_deref())
        .collect();
    if completed.is_empty() {
        return Ok(None);
    }
    let room = &local.room.id;
    let rows: Vec<Outbox> = sqlx::query_as(
        "SELECT question, response, decision FROM croffle.people_requests \
         WHERE room = $1 AND question_id = ANY($2) AND response IS NOT NULL \
         AND (confirmation IS NULL OR decision IS NOT NULL)",
    )
    .bind(room)
    .bind(completed)
    .fetch_all(&state.pool)
    .await?;
    let mut outgoing = None;
    for Outbox { sent, decision } in rows {
        if !sent.matches(local) {
            continue;
        }
        if sent.response.kind == "offer" {
            let Some(consent) = sent.consent(local) else {
                continue;
            };
            if consent.kind == "confirm" {
                if let Some(Json(decision)) = decision {
                    if decision.reply_to.as_ref() != Some(&consent.id)
                        || decision.author != local.me
                        || decision.author_bot != author_bot(&sent.question, decision.via_bot)
                    {
                        continue;
                    }
                    let Some(delivered) = child(local, &consent.id) else {
                        outgoing.get_or_insert(decision);
                        continue;
                    };
                    if !delivered.numbered(&decision) {
                        return Err(Fault::Conflict);
                    }
                } else {
                    let updated = sqlx::query(
                        "UPDATE croffle.people_requests SET confirmation = $3 \
                         WHERE room = $1 AND question_id = $2 AND confirmation IS NULL AND response = $4",
                    )
                    .bind(room)
                    .bind(&sent.question.id)
                    .bind(&consent.id)
                    .bind(&sent.response)
                    .execute(&state.pool)
                    .await?;
                    if updated.rows_affected() != 0 {
                        state
                            .changes
                            .publish(croffle_proto::v1::RpcMethod::PeoplePending);
                    }
                    continue;
                }
            }
        }
        sqlx::query("DELETE FROM croffle.people_requests WHERE room = $1 AND question_id = $2")
            .bind(room)
            .bind(&sent.question.id)
            .execute(&state.pool)
            .await?;
    }
    Ok(outgoing)
}

/// Match Local::acting against the owner's seat without loading transcripts
/// or proposals into the lightweight notification list.
pub(super) async fn notices(state: &AppState) -> Result<Vec<Notice>, Fault> {
    transport::refresh(state).await?;
    Ok(sqlx::query_as(
        "SELECT p.room, coalesce((p.question->>'target_bot')::bigint, r.bot_id) AS bot_id \
         FROM croffle.people_requests p JOIN croffle.people_rooms r ON r.id = p.room \
         JOIN LATERAL jsonb_array_elements(r.timeline->'members') m ON m->>'id' = r.me \
         WHERE p.confirmation IS NOT NULL AND p.decision IS NULL \
         AND r.status = 'active' AND r.bot_id IS NOT NULL AND p.question->>'target' = r.me \
         AND p.response->>'author' = r.me AND p.response->>'via_bot' = 'true' \
         AND p.response->'author_bot' IS NOT DISTINCT FROM p.question->'target_bot' \
         AND ((m->>'bot' IS NOT NULL AND NOT (m ? 'bots') AND NOT (p.question ? 'target_bot')) \
              OR (r.local_policy IS NOT NULL AND m->>'bot' IS NULL \
                  AND m->'bots'->0->'id' = to_jsonb(r.bot_id) \
                  AND EXISTS (SELECT FROM jsonb_array_elements(m->'bots') b \
                              WHERE b->'id' = p.question->'target_bot'))) \
         ORDER BY p.started_at",
    )
    .fetch_all(&state.pool)
    .await?)
}

#[derive(sqlx::FromRow)]
struct Inbox {
    room: String,
    confirmation: String,
    revision: i64,
    draft: String,
    #[sqlx(flatten)]
    sent: Sent,
}

pub(super) async fn pending(state: &AppState, rooms: &[Local]) -> Result<Vec<Pending>, Fault> {
    let rows: Vec<Inbox> = sqlx::query_as(
        "SELECT p.room, p.confirmation, p.revision, p.draft, p.question, p.response \
         FROM croffle.people_requests p JOIN croffle.people_rooms r ON r.id = p.room \
         WHERE p.confirmation IS NOT NULL AND p.decision IS NULL AND r.status = 'active' \
         ORDER BY p.started_at",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut requests = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(local) = rooms.iter().find(|l| l.room.id == row.room) else {
            continue;
        };
        if !row.sent.pending(local, &row.confirmation) {
            continue;
        }
        // A roster change invalidates the draft, not the requester's question.
        let current = row.revision == local.revision;
        let Json(question) = row.sent.question;
        requests.push(Pending {
            files: super::files::of_question(&local.room.messages, &question).to_vec(),
            room: row.room,
            request: row.confirmation,
            question: Latest::of(&local.room.messages).text(&question).to_owned(),
            requester: question.author,
            via_bot: question.via_bot,
            author_bot: question.author_bot,
            target_bot: question.target_bot,
            draft: if current { row.draft } else { String::new() },
        });
    }
    Ok(requests)
}

async fn confirmed(db: &mut PgConnection, local: &Local, request: &str) -> Result<Message, Fault> {
    let sent: Sent = sqlx::query_as(
        "SELECT question, response FROM croffle.people_requests \
         WHERE room = $1 AND confirmation = $2 AND decision IS NULL",
    )
    .bind(&local.room.id)
    .bind(request)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Conflict)?;
    if !sent.pending(local, request) {
        return Err(Fault::Conflict);
    }
    Ok(sent.question.0)
}

/// The first paired device wins. Commit its exact wording before attempting
/// delivery so a network failure leaves an outbox item, not another decision.
pub(super) async fn resolve(
    state: &AppState,
    room: &str,
    request: &str,
    action: &str,
    text: &str,
    device: i64,
) -> Result<(), Fault> {
    let text = match action {
        "decline" => ai::DECLINE,
        "once" | "direct" => {
            check_text(text, MAX_TEXT)?;
            text
        }
        _ => return Err(Fault::Invalid),
    };
    let mut tx = state.pool.begin().await?;
    super::device(&mut tx, device).await?;
    let local = locked(&mut tx, room).await?;
    let question = confirmed(&mut tx, &local, request).await?;
    let decision = message(
        &local,
        &question,
        request,
        "decision",
        text.to_owned(),
        action != "direct",
    )?;
    let saved = sqlx::query(
        "UPDATE croffle.people_requests SET decision = $3, draft = '' \
         WHERE room = $1 AND confirmation = $2 AND decision IS NULL",
    )
    .bind(room)
    .bind(request)
    .bind(Json(&decision))
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() != 1 {
        return Err(Fault::Conflict);
    }
    tx.commit().await?;
    if let Err(fault) = transport::post(state, room, decision).await {
        tracing::warn!(
            code = fault.code(),
            "shared room decision queued for delivery"
        );
    }
    Ok(())
}
