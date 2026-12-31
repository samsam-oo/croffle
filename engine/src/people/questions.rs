//! The asker's side of what a friend's bot answers.
//!
//! A bot may offer to ask its owner. Then the engine asks the asker with a
//! card of its own (`croffle.asking`, see [`crate::ai::tools::asking`]): one
//! yes or no, whoever or whatever put the question. It shows in the chat where
//! their bot was asked, or, when that chat is gone, archived, hidden or only a
//! channel's, or the message there was taken back, in the chat with the friend's
//! bot, where it also is for a question typed there. Nothing but the answer of a
//! paired device ([`answer`]) and the end of that chat closes it.
//!
//! The answer is stored with the ID of the post that tells the friend's
//! server, and that very post is sent until the room has it. The post is
//! protocol: its English text is fixed ([`CONFIRM`], [`CANCEL`]), no reader
//! shows it, and an older server takes it like the button it knows.
//!
//! A question that a bot asked for its owner is a handoff
//! ([`crate::chat::handoff`]). Its result is ready once the bot, or after a yes
//! its owner, has answered, or the chat ended first. After a no there is none.
//!
//! [`follow`] looks at a room whose document changed, and [`catch_up`] at what
//! an earlier look left behind, also after a restart.

use std::collections::HashMap;

use croffle_proto::v1;
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{Postgres, Transaction};

use super::edits::Latest;
use super::{CANCEL, CONFIRM, Member, Message, Timeline, id, transport, turn};
use crate::ai::tools::{asking, schedule};
use crate::chat::posts;
use crate::events;
use crate::http::AppState;
use crate::{Fault, guard};

/// How long a handoff may name a post that no room has: the engine stopped
/// between storing the one and the other.
const ORPHAN_SECS: f64 = 60.0;
/// How long [`cards`] tells of one that is closed, and most cards it tells of.
const TOLD_DAYS: i32 = 30;
const MAX_TOLD: i64 = 100;

/// Whether the chat that asked the question of the handoff `h` can show its
/// card.
macro_rules! shown {
    () => {
        "(EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id = h.session_id \
             AND NOT s.channel_only AND NOT s.hidden AND NOT s.archived \
             AND NOT EXISTS (SELECT 1 FROM croffle.archived_chat_folders f \
                 WHERE f.id = s.folder_id)) \
         AND EXISTS (SELECT 1 FROM croffle.events t WHERE t.cursor = h.source_turn))"
    };
}

/// The chat that shows the room `$1`.
const ROOM_CHAT: &str =
    "SELECT s.id FROM croffle.chat_sessions s WHERE s.room = $1 AND NOT s.channel_only";

/// One question of the asker with all that followed.
struct Asked<'a> {
    question: &'a Message,
    offer: Option<&'a Message>,
    /// The yes or no to the offer.
    said: Option<&'a Message>,
    /// The bot's reply, or what its owner decided.
    answer: Option<&'a Message>,
}

fn asked<'a>(room: &'a Timeline, me: &str) -> Vec<Asked<'a>> {
    let children: HashMap<&str, &Message> = room
        .messages
        .iter()
        .filter_map(|message| Some((message.reply_to.as_deref()?, message)))
        .collect();
    let child = |message: Option<&Message>| {
        message.and_then(|message| children.get(message.id.as_str()).copied())
    };
    room.messages
        .iter()
        .filter(|message| {
            message.kind == "message" && message.author == me && message.target.is_some()
        })
        .map(|question| {
            let first = child(Some(question));
            let offer = first.filter(|message| message.kind == "offer");
            let said = child(offer);
            let answer = match offer {
                Some(_) => child(said),
                None => first,
            };
            Asked {
                question,
                offer,
                said,
                answer,
            }
        })
        .collect()
}

/// Whether `question` can still be answered: the room is open, its author did
/// not delete it, and neither they nor the owner of the asked bot has left
/// since.
fn open(room: &Timeline, latest: &Latest<'_>, question: &Message) -> bool {
    room.status == "active"
        && !latest.deleted(question)
        && question
            .target
            .as_deref()
            .is_some_and(|owner| room.stayed(question, &[&question.author, owner]))
}

#[derive(sqlx::FromRow)]
struct Changed {
    me: String,
    #[sqlx(json)]
    timeline: Timeline,
    offers_seen: i32,
}

#[derive(sqlx::FromRow)]
struct Card {
    request_id: String,
    offer: String,
    session_id: i64,
    status: String,
    delivery: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Waiting {
    id: i64,
    question: String,
}

/// Looks at what is new in `room`. A failure is no failure of the room: it is
/// logged, and [`catch_up`] repeats it.
pub(super) async fn follow(state: &AppState, room: &str) {
    match settle(state, room).await {
        Ok(true) => state.events.notify(),
        Ok(false) => {}
        Err(fault) => tracing::warn!(
            people.fault = fault.code(),
            people.room = room,
            "the questions of a room were not looked at"
        ),
    }
}

/// Raises and closes the cards of `room` and ends the waits for its answers;
/// returns whether anything came of it.
async fn settle(state: &AppState, room: &str) -> Result<bool, Fault> {
    let mut tx = state.pool.begin().await?;
    let changed: Option<Changed> = sqlx::query_as(
        "SELECT me, croffle.room_document(timeline, past) AS timeline, offers_seen FROM croffle.people_rooms \
         WHERE id = $1 AND local_version IS NOT NULL AND NOT direct_owner \
             AND offers_seen <> version FOR UPDATE",
    )
    .bind(room)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(Changed {
        me,
        timeline,
        offers_seen,
    }) = changed
    else {
        return Ok(false);
    };
    let mut any = false;
    let mut complete = true;
    // What was there before the engine raised cards keeps its buttons.
    if offers_seen != 0 {
        let asked = asked(&timeline, &me);
        let latest = Latest::of(&timeline.messages);
        let cards: Vec<Card> = sqlx::query_as(
            "SELECT request_id, offer, session_id, status, delivery FROM croffle.asking \
             WHERE room = $1 ORDER BY request_id FOR UPDATE",
        )
        .bind(room)
        .fetch_all(&mut *tx)
        .await?;
        for asked in &asked {
            let Some(offer) = asked.offer else { continue };
            let open = open(&timeline, &latest, asked.question);
            match cards.iter().find(|card| card.offer == offer.id) {
                Some(card) => any |= update(&mut tx, card, asked, open, &latest).await?,
                None if open && asked.said.is_none() => {
                    let raised = raise(&mut tx, &timeline, asked.question, offer).await?;
                    any |= raised;
                    complete &= raised;
                }
                None => {}
            }
        }
        any |= finish(&mut tx, &timeline, &latest, &asked).await?;
    }
    if complete {
        sqlx::query("UPDATE croffle.people_rooms SET offers_seen = version WHERE id = $1")
            .bind(room)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(any)
}

/// Brings `card` up to what the room says of its offer.
async fn update(
    tx: &mut Transaction<'_, Postgres>,
    card: &Card,
    asked: &Asked<'_>,
    open: bool,
    latest: &Latest<'_>,
) -> Result<bool, Fault> {
    if latest.deleted(asked.question)
        && asked.answer.is_none()
        && matches!(card.delivery.as_deref(), Some("sending" | "sent"))
        && card.status != asking::INTERRUPTED
    {
        // Said already, and nobody hears it or answers it any more.
        sqlx::query(
            "UPDATE croffle.asking SET status = $2, delivery = 'sent' WHERE request_id = $1",
        )
        .bind(&card.request_id)
        .bind(asking::INTERRUPTED)
        .execute(&mut **tx)
        .await?;
        return Ok(true);
    }
    let delivery = asked.said.map(|_| match asked.answer {
        Some(_) => "decided",
        None => "sent",
    });
    let (status, confirmation) = match (card.status.as_str(), asked.said) {
        // Confirmed by a page of before.
        ("pending", Some(said)) => (status(said.kind == "confirm"), Some(&said.id)),
        ("pending", None) if !open => (asking::INTERRUPTED, None),
        ("pending", None) => return Ok(false),
        (_, Some(_)) if delivery != card.delivery.as_deref() => {
            sqlx::query("UPDATE croffle.asking SET delivery = $2 WHERE request_id = $1")
                .bind(&card.request_id)
                .bind(delivery)
                .execute(&mut **tx)
                .await?;
            return Ok(true);
        }
        _ => return Ok(false),
    };
    sqlx::query(
        "UPDATE croffle.asking SET status = $2, confirmation = $3, delivery = $4, \
             closed_at = now() WHERE request_id = $1",
    )
    .bind(&card.request_id)
    .bind(status)
    .bind(confirmation)
    .bind(delivery)
    .execute(&mut **tx)
    .await?;
    let device: i64 =
        sqlx::query_scalar("SELECT requested_by FROM croffle.asking WHERE request_id = $1")
            .bind(&card.request_id)
            .fetch_one(&mut **tx)
            .await?;
    let text = asking::closed(&card.request_id, status);
    tell(tx, device, card.session_id, "ask_resolved", text).await?;
    Ok(true)
}

fn status(confirmed: bool) -> &'static str {
    if confirmed {
        asking::ANSWERED
    } else {
        asking::CANCELLED
    }
}

/// An event of the card. It names only the card, so nothing of the room is in
/// the log of another chat.
async fn tell(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    session: i64,
    kind: &str,
    text: String,
) -> Result<(), Fault> {
    let event = v1::Event {
        kind: kind.to_owned(),
        session_id: session,
        text,
        ..v1::Event::default()
    };
    events::append_in(tx, device, event).await?;
    Ok(())
}

/// Asks the asker whether to ask the owner of the bot that made `offer`;
/// `false` while there is no chat to do it in, or no device.
async fn raise(
    tx: &mut Transaction<'_, Postgres>,
    room: &Timeline,
    question: &Message,
    offer: &Message,
) -> Result<bool, Fault> {
    let asking: Option<(i64, i64)> = sqlx::query_as(concat!(
        "SELECT h.session_id, h.device_id FROM croffle.handoffs h \
         WHERE h.mode = 'friend' AND h.room = $1 AND h.question = $2 AND ",
        shown!(),
    ))
    .bind(&room.id)
    .bind(&question.id)
    .fetch_optional(&mut **tx)
    .await?;
    let place = match asking {
        Some(place) => Some(place),
        None => {
            let session: Option<i64> = sqlx::query_scalar(ROOM_CHAT)
                .bind(&room.id)
                .fetch_optional(&mut **tx)
                .await?;
            let device = match turn::device(&mut **tx).await {
                Err(Fault::Unauthorized) => None,
                device => Some(device?),
            };
            session.zip(device)
        }
    };
    let Some((session, device)) = place else {
        return Ok(false);
    };
    let owner = room
        .members
        .iter()
        .find(|member| member.id == offer.author)
        .ok_or(Fault::Conflict)?;
    // Joined to other words a name could look like a credential.
    let name = if guard::check(&owner.name).is_ok() {
        owner.name.as_str()
    } else {
        "your friend"
    };
    let request = id()?;
    let (title, prompt) = asking::yes_or_no(
        format!("Ask {name}?"),
        if room.direct {
            "This shares your name and this question."
        } else {
            "This shares your name and this question. Everyone in the chat will see the answer."
        },
    );
    sqlx::query(
        "INSERT INTO croffle.asking \
             (request_id, session_id, requested_by, title, prompt, room, question, offer) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(&request)
    .bind(session)
    .bind(device)
    .bind(title)
    .bind(prompt)
    .bind(&room.id)
    .bind(&question.id)
    .bind(&offer.id)
    .execute(&mut **tx)
    .await?;
    tell(tx, device, session, "ask_requested", request).await?;
    Ok(true)
}

/// Ends the waits for the questions of `room` that have their answer, or can
/// get none any more.
async fn finish(
    tx: &mut Transaction<'_, Postgres>,
    room: &Timeline,
    latest: &Latest<'_>,
    asked: &[Asked<'_>],
) -> Result<bool, Fault> {
    let waiting: Vec<Waiting> = sqlx::query_as(
        "SELECT id, question FROM croffle.handoffs \
         WHERE mode = 'friend' AND state = 'open' AND ready_at IS NULL AND room = $1 \
         ORDER BY id FOR UPDATE",
    )
    .bind(&room.id)
    .fetch_all(&mut **tx)
    .await?;
    let mut any = false;
    for Waiting { id, question } in waiting {
        let asked = asked.iter().find(|asked| asked.question.id == question);
        let answer = asked.and_then(|asked| asked.answer);
        // Whoever says no or deletes the question wants no answer.
        if asked.is_some_and(|asked| {
            asked.said.is_some_and(|said| said.kind == "cancel") || latest.deleted(asked.question)
        }) {
            sqlx::query("UPDATE croffle.handoffs SET state = 'cancelled' WHERE id = $1")
                .bind(id)
                .execute(&mut **tx)
                .await?;
        } else if answer.is_some()
            || asked.map_or(room.status != "active", |asked| {
                !open(room, latest, asked.question)
            })
        {
            sqlx::query(
                "UPDATE croffle.handoffs SET ready_at = clock_timestamp(), answer = $2 \
                 WHERE id = $1",
            )
            .bind(id)
            .bind(answer.map(|answer| &answer.id))
            .execute(&mut **tx)
            .await?;
        } else {
            continue;
        }
        any = true;
    }
    Ok(any)
}

/// Repeats what an earlier look, a stopped engine or a missing connection left
/// behind, and moves the cards whose chat cannot show them any more.
pub(super) async fn catch_up(state: &AppState) -> Result<(), Fault> {
    let rooms: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.people_rooms \
         WHERE local_version IS NOT NULL AND NOT direct_owner AND offers_seen <> version",
    )
    .fetch_all(&state.pool)
    .await?;
    for room in rooms {
        follow(state, &room).await;
    }
    let displaced: Vec<(String, String)> = sqlx::query_as(concat!(
        "SELECT a.request_id, a.room FROM croffle.asking a \
         JOIN croffle.chat_sessions c ON c.room = a.room AND NOT c.channel_only \
         WHERE a.status = 'pending' AND a.room IS NOT NULL AND a.session_id <> c.id \
             AND NOT EXISTS (SELECT 1 FROM croffle.handoffs h \
                 WHERE h.mode = 'friend' AND h.room = a.room AND h.question = a.question AND ",
        shown!(),
        ") ORDER BY a.created_at",
    ))
    .fetch_all(&state.pool)
    .await?;
    for (request, room) in displaced {
        displace(state, &request, &room).await?;
    }
    let undelivered: Vec<Said> = sqlx::query_as(
        "SELECT a.room, a.offer, a.confirmation, a.status = 'answered' AS confirmed \
         FROM croffle.asking a JOIN croffle.people_rooms r ON r.id = a.room \
         WHERE a.delivery = 'sending' AND r.status = 'active' ORDER BY a.created_at",
    )
    .fetch_all(&state.pool)
    .await?;
    for said in undelivered {
        said.send(state).await;
    }
    forget_unposted(state).await
}

/// Moves the open card `request` to the chat that shows `room`.
async fn displace(state: &AppState, request: &str, room: &str) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    let device: Option<i64> = sqlx::query_scalar(
        "SELECT requested_by FROM croffle.asking \
         WHERE request_id = $1 AND status = 'pending' FOR UPDATE",
    )
    .bind(request)
    .fetch_optional(&mut *tx)
    .await?;
    let session: Option<i64> = sqlx::query_scalar(ROOM_CHAT)
        .bind(room)
        .fetch_optional(&mut *tx)
        .await?;
    let (Some(device), Some(session)) = (device, session) else {
        return Ok(());
    };
    sqlx::query("UPDATE croffle.asking SET session_id = $2 WHERE request_id = $1")
        .bind(request)
        .bind(session)
        .execute(&mut *tx)
        .await?;
    tell(
        &mut tx,
        device,
        session,
        "ask_requested",
        request.to_owned(),
    )
    .await?;
    tx.commit().await?;
    state.events.notify();
    Ok(())
}

/// Drops the waits for questions that were stored but never posted.
async fn forget_unposted(state: &AppState) -> Result<(), Fault> {
    let lost: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT h.id, h.room, h.question FROM croffle.handoffs h \
         WHERE h.mode = 'friend' AND h.state = 'open' AND h.ready_at IS NULL \
             AND h.created_at < now() - make_interval(secs => $1) \
             AND NOT EXISTS (SELECT 1 FROM croffle.people_rooms r WHERE r.id = h.room \
                 AND croffle.room_document(r.timeline, r.past)->'messages' @> \
                     jsonb_build_array(jsonb_build_object('id', h.question)))",
    )
    .bind(ORPHAN_SECS)
    .fetch_all(&state.pool)
    .await?;
    for (handoff, room, question) in lost {
        if !transport::posted(state.accounts.control(), &room, &question).await? {
            crate::chat::handoff::drop_question(&state.pool, handoff).await?;
        }
    }
    Ok(())
}

/// What the asker said to an offer.
#[derive(sqlx::FromRow)]
struct Said {
    room: String,
    offer: String,
    confirmation: String,
    confirmed: bool,
}

impl Said {
    /// Posts it unless the room has it. A failure is only logged: it is sent
    /// again with every pass.
    async fn send(self, state: &AppState) {
        let sent = async {
            let message = Message {
                id: self.confirmation,
                author: state.accounts.id().await?,
                kind: if self.confirmed { "confirm" } else { "cancel" }.into(),
                target: None,
                reply_to: Some(self.offer),
                text: if self.confirmed { CONFIRM } else { CANCEL }.into(),
                via_bot: false,
                target_bot: None,
                author_bot: None,
                batch: None,
                quote: None,
                sent_at: None,
                files: None,
                of: None,
                emoji: None,
                on: None,
            };
            transport::post(state, &self.room, message).await
        };
        if let Err(fault) = sent.await {
            tracing::warn!(
                people.fault = fault.code(),
                "the answer to a card is not sent yet"
            );
        }
    }
}

/// The answer of `device` to the open card `request`, the first of any device;
/// `Conflict` once it is closed or can lead to nothing.
pub(crate) async fn answer(
    state: &AppState,
    device: i64,
    request: &str,
    confirmed: bool,
) -> Result<(), Fault> {
    let mut tx = state.pool.begin().await?;
    schedule::lock_devices(&mut tx, &[device]).await?;
    // The room before the card, as in `settle`.
    let active: Option<String> = sqlx::query_scalar(
        "SELECT r.id FROM croffle.people_rooms r \
         WHERE r.id = (SELECT room FROM croffle.asking WHERE request_id = $1) \
             AND r.status = 'active' FOR UPDATE",
    )
    .bind(request)
    .fetch_optional(&mut *tx)
    .await?;
    let room = active.ok_or(Fault::Conflict)?;
    let confirmation = id()?;
    let status = status(confirmed);
    let card: Option<(i64, String, String)> = sqlx::query_as(
        "UPDATE croffle.asking SET status = $2, confirmation = $3, delivery = 'sending', \
             closed_at = now() WHERE request_id = $1 AND status = 'pending' \
         RETURNING session_id, question, offer",
    )
    .bind(request)
    .bind(status)
    .bind(&confirmation)
    .fetch_optional(&mut *tx)
    .await?;
    let (session, question, offer) = card.ok_or(Fault::Conflict)?;
    if !confirmed {
        // At once, so that whatever happens to the room starts no turn.
        sqlx::query(
            "UPDATE croffle.handoffs SET state = 'cancelled' \
             WHERE mode = 'friend' AND state = 'open' AND room = $1 AND question = $2",
        )
        .bind(&room)
        .bind(&question)
        .execute(&mut *tx)
        .await?;
    }
    let text = asking::closed(request, status);
    tell(&mut tx, device, session, "ask_resolved", text).await?;
    tx.commit().await?;
    state.events.notify();
    let said = Said {
        room,
        offer,
        confirmation,
        confirmed,
    };
    said.send(state).await;
    Ok(())
}

/// What a page that shows two buttons under `offer` sends, as an answer to its
/// card; `false` when it has none, as one from before there were cards.
pub(super) async fn respond(
    state: &AppState,
    device: i64,
    room: &str,
    offer: &str,
    confirmed: bool,
) -> Result<bool, Fault> {
    settle(state, room).await?;
    let card: Option<(String, String)> = sqlx::query_as(
        "SELECT request_id, status FROM croffle.asking WHERE room = $1 AND offer = $2",
    )
    .bind(room)
    .bind(offer)
    .fetch_optional(&state.pool)
    .await?;
    let Some((request, known)) = card else {
        return Ok(false);
    };
    if known != status(confirmed) {
        answer(state, device, &request, confirmed).await?;
    }
    Ok(true)
}

/// A card of the engine as a page gets it.
#[derive(Serialize)]
pub(crate) struct View {
    request_id: String,
    /// The chat that shows it.
    session_id: String,
    room: String,
    offer: String,
    /// The person to ask, and their bot that offers it.
    name: String,
    bot: String,
    /// Whether everyone in the room will see the answer.
    shared: bool,
    question: String,
    /// `open`, `waiting` for that person, `answered`, `not_asked`, or `closed`
    /// when the chat ended first.
    state: &'static str,
}

#[derive(sqlx::FromRow)]
struct Told {
    request_id: String,
    session_id: i64,
    room: String,
    offer: String,
    status: String,
    delivery: Option<String>,
    active: bool,
    direct: bool,
    members: Json<Vec<Member>>,
    owner: String,
    owner_bot: Option<i64>,
    question: String,
}

/// The open cards, oldest first, after those that ended lately.
pub(crate) async fn cards(state: &AppState) -> Result<Vec<View>, Fault> {
    let told: Vec<Told> = sqlx::query_as(concat!(
        "SELECT * FROM ( \
             SELECT a.request_id, a.session_id, a.room, a.offer, a.status, a.delivery, \
                 a.created_at, r.status = 'active' AS active, \
                 r.timeline->>'direct' IS NOT NULL AS direct, r.timeline->'members' AS members, \
                 q.post->>'to' AS owner, (q.post->>'to_bot')::bigint AS owner_bot, \
                 q.text AS question \
             FROM croffle.asking a JOIN croffle.people_rooms r ON r.id = a.room \
             JOIN croffle.chat_sessions s ON s.room = a.room AND NOT s.channel_only \
             JOIN LATERAL ( \
                 SELECT e.post, coalesce(",
        posts::edited!("s.id", posts::first_entry!("e")),
        ", e.text) AS text \
                 FROM croffle.chat_events e WHERE e.session_id = s.id AND e.kind = 'post' \
                     AND e.post->>'id' = a.question \
                 UNION ALL SELECT d.post, d.text FROM croffle.deleted_posts d \
                 WHERE d.session_id = s.id AND d.post->>'id' = a.question \
             ) q ON true \
             WHERE a.room IS NOT NULL AND (a.status = 'pending' \
                 OR a.closed_at > now() - make_interval(days => $1)) \
             ORDER BY a.status = 'pending' DESC, a.created_at DESC LIMIT $2 \
         ) c ORDER BY created_at, request_id"
    ))
    .bind(TOLD_DAYS)
    .bind(MAX_TOLD)
    .fetch_all(&state.pool)
    .await?;
    Ok(told.into_iter().map(Told::view).collect())
}

impl Told {
    fn view(self) -> View {
        let state = match (self.status.as_str(), self.delivery.as_deref()) {
            (asking::CANCELLED, _) => "not_asked",
            (asking::ANSWERED, Some("decided")) => "answered",
            ("pending", _) if self.active => "open",
            (asking::ANSWERED, _) if self.active => "waiting",
            _ => "closed",
        };
        let owner = self.members.0.iter().find(|member| member.id == self.owner);
        let (name, bot) = owner.map_or_else(Default::default, |owner| {
            let bot = owner.bot_name(self.owner_bot).unwrap_or_default();
            (owner.name.clone(), bot.to_owned())
        });
        View {
            request_id: self.request_id,
            session_id: self.session_id.to_string(),
            room: self.room,
            offer: self.offer,
            name,
            bot,
            shared: !self.direct,
            question: self.question,
            state,
        }
    }
}

/// How a question ended, for the turn that tells its asker.
pub(crate) struct Outcome {
    /// The owner of the asked bot, and that bot.
    pub(crate) owner: String,
    pub(crate) bot: String,
    pub(crate) question: String,
    /// What was answered, and whether by the bot rather than its owner; none
    /// when the chat ended first.
    pub(crate) answer: Option<(String, bool)>,
}

/// The outcome of `question`, which the post `answer` ended, from the copy of
/// `room`, with what both say now.
pub(crate) async fn outcome(
    tx: &mut Transaction<'_, Postgres>,
    room: &str,
    question: &str,
    answer: Option<&str>,
) -> Result<Outcome, Fault> {
    let Json(timeline): Json<Timeline> = sqlx::query_scalar(
        "SELECT croffle.room_document(timeline, past) FROM croffle.people_rooms WHERE id = $1",
    )
    .bind(room)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Conflict)?;
    let find = |id: &str| timeline.messages.iter().find(|message| message.id == id);
    let latest = Latest::of(&timeline.messages);
    let asked = find(question).ok_or(Fault::Conflict)?;
    let owner = timeline
        .members
        .iter()
        .find(|member| Some(&member.id) == asked.target.as_ref())
        .ok_or(Fault::Conflict)?;
    let answer = match answer {
        Some(id) => {
            let answer = find(id).ok_or(Fault::Conflict)?;
            Some((latest.text(answer).to_owned(), answer.via_bot))
        }
        None => None,
    };
    Ok(Outcome {
        owner: owner.name.clone(),
        bot: owner
            .bot_name(asked.target_bot)
            .unwrap_or_default()
            .to_owned(),
        question: latest.text(asked).to_owned(),
        answer,
    })
}
