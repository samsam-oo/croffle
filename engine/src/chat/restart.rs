//! Startup claims only work whose complete request was durably accepted.
//! A clean direct message gets one retry; an uncertain effect gets only a
//! read-only inspection/report, never the original command a second time.

use sqlx::{Postgres, Transaction};

use super::schedule::{Begun, lock_sponsored};
use super::{
    Attached, Chat, Lease, ModelOverride, asking, chain, files, images, quote, start_turn,
};
use crate::{Fault, db::PgPool};

/// Called in the transaction accepting a message. Non-replayable requests
/// are tracked too, but their spent attempt prevents startup from running them.
pub(super) async fn accepted(
    tx: &mut Transaction<'_, Postgres>,
    user: i64,
    model: Option<&ModelOverride>,
) -> Result<(), Fault> {
    // Track even non-replayable waiting messages so suspension can settle
    // them. A private model choice must never fall back to the bot's default.
    sqlx::query(concat!(
        "UPDATE croffle.event_records e SET restart_state = 'queued', \
             restart_attempt = CASE WHEN NOT $2 AND (",
        croffle_engine_records::private_chat!(direct "s"),
        ") THEN 0 ELSE 1 END \
         FROM croffle.sessions s WHERE e.cursor = $1 AND e.session_id = s.id",
    ))
    .bind(user)
    .bind(model.is_some())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn started(
    tx: &mut Transaction<'_, Postgres>,
    user: i64,
    turn: i64,
) -> Result<(), Fault> {
    // The live line is FIFO: once this message starts, older queued rows
    // belong to requests whose senders have already received an ending.
    sqlx::query(
        "UPDATE croffle.event_records old SET restart_state = 'done' \
         FROM croffle.event_records current WHERE current.cursor = $1 \
             AND old.session_id = current.session_id AND old.cursor < current.cursor \
             AND old.restart_state = 'queued'",
    )
    .bind(user)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE croffle.event_records SET restart_state = 'running', restart_turn = $2 \
        WHERE cursor = $1 AND restart_state = 'queued'",
    )
    .bind(user)
    .bind(turn)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Settle a stored request before returning a refusal, withdrawal or failure.
pub(super) async fn settled(pool: &PgPool, user: i64) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.event_records SET restart_state = 'done' \
         WHERE cursor = $1 AND restart_state = 'queued'",
    )
    .bind(user)
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn ended(tx: &mut Transaction<'_, Postgres>, turn: i64) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.event_records SET restart_state = 'done' \
        WHERE restart_turn = $1 AND restart_state = 'running'",
    )
    .bind(turn)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Run while the original turns are still open, before their interrupted
/// endings. Cancel/revocation wins and a pending card retains its own durable
/// continuation. A second interruption never starts a third attempt.
pub(super) async fn cut(tx: &mut Transaction<'_, Postgres>, session: i64) -> Result<(), Fault> {
    sqlx::query(concat!(
        "UPDATE croffle.event_records u SET restart_state = CASE WHEN \
             u.restart_attempt = 0 AND NOT s.cancel_requested AND cardinality(s.parallel_turns) = 0 \
             AND NOT t.restart_blocked AND NOT t.restart_steering \
             AND NOT EXISTS (SELECT 1 FROM croffle.events x \
                 WHERE x.session_id = s.id AND x.cursor > t.cursor \
                 AND (x.kind IN ('ask_requested','ai_steered','assistant_images') \
                     OR x.kind IN ('ai_tool','approval_requested') AND (",
        croffle_engine_records::restart_effect!(),
        "))) \
             AND EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = u.actor_id AND d.kind = 'device') \
             AND NOT EXISTS (SELECT 1 FROM croffle.asking a WHERE a.turn = t.cursor \
                 AND (a.status = 'pending' OR a.answers IS NOT NULL)) \
             THEN 'pending' ELSE 'done' END \
         FROM croffle.sessions s, croffle.event_records t \
         WHERE s.id = $1 AND t.cursor = s.ai_turn AND u.restart_turn = t.cursor \
             AND u.restart_state = 'running'",
    )).bind(session).execute(&mut **tx).await?;
    // Every possible external effect gets a separate report, including
    // handoff and group turns. Never deliver private connected-app work here.
    sqlx::query(concat!(
        "UPDATE croffle.event_records t SET restart_state = 'notice', restart_attempt = 0 \
         FROM croffle.sessions s WHERE s.id = $1 AND NOT s.cancel_requested \
             AND NOT s.connected_app \
             AND NOT EXISTS (SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id) \
             AND t.cursor = ANY(array_prepend(s.ai_turn, s.parallel_turns)) \
             AND t.restart_state <> 'done' AND (t.restart_blocked OR t.restart_steering \
                 OR EXISTS (SELECT 1 FROM croffle.events x \
                 WHERE x.session_id = s.id AND x.bot_id = t.bot_id AND x.cursor > t.cursor \
                     AND (x.kind IN ('ask_requested','ai_steered','assistant_images') \
                         OR x.kind IN ('ai_tool','approval_requested') AND (",
        croffle_engine_records::restart_effect!(),
        ")))) \
             AND EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = t.actor_id AND d.kind = 'device') \
             AND NOT EXISTS (SELECT 1 FROM croffle.asking a WHERE a.turn = t.cursor \
                 AND (a.status = 'pending' OR a.answers IS NOT NULL AND a.resume_turn IS NULL))",
    )).bind(session).execute(&mut **tx).await?;
    Ok(())
}

/// Queued ordinary messages are durable, but typed node actions were never
/// accepted/stored and are never reconstructed. Limit is the live queue's
/// bound, oldest first, also after several interrupted startups.
pub(super) async fn queued(pool: &PgPool) -> Result<(), Fault> {
    sqlx::query(
        "WITH eligible AS (SELECT e.cursor, e.session_id, e.restart_attempt = 0 \
             AND NOT EXISTS (SELECT 1 FROM croffle.event_records started \
                 WHERE started.session_id = e.session_id AND started.kind = 'ai_started' \
                     AND started.cursor > e.cursor \
                     AND (e.restart_turn IS NULL OR started.cursor <> e.restart_turn) \
                     AND (started.text = '' OR EXISTS ( \
                         SELECT 1 FROM croffle.event_records newer \
                         WHERE newer.session_id = e.session_id AND newer.kind = 'user' \
                             AND newer.cursor > e.cursor \
                             AND started.text = newer.cursor::text))) AS ready \
         FROM croffle.event_records e WHERE e.restart_state IN ('queued','pending')), \
         waiting AS (SELECT cursor, ready, row_number() OVER ( \
             PARTITION BY session_id ORDER BY ready DESC, cursor) AS n FROM eligible) \
         UPDATE croffle.event_records e SET restart_state = CASE WHEN w.ready AND w.n <= $1 \
             THEN 'pending' ELSE 'done' END FROM waiting w WHERE e.cursor = w.cursor",
    )
    .bind(super::MAX_QUEUED as i64)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(super) struct Pending {
    pub session: i64,
    pub cursor: i64,
    pub since: i64,
    pub hidden: bool,
    device: i64,
    bot: i64,
}

pub(super) async fn pending(pool: &PgPool) -> Result<Vec<Pending>, Fault> {
    sqlx::query(concat!(
        "UPDATE croffle.event_records r SET restart_state = 'done' \
         WHERE r.restart_state IN ('pending','notice') AND ( \
             NOT EXISTS (SELECT 1 FROM croffle.events e WHERE e.cursor = r.cursor) OR \
             NOT EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id = r.session_id \
                 AND NOT s.connected_app \
                 AND NOT EXISTS (SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id) \
                 AND (r.restart_state = 'notice' OR (r.bot_id = s.bot_id AND ",
        croffle_engine_records::private_chat!(direct "s"),
        "))) OR \
             NOT EXISTS (SELECT 1 FROM croffle.bots b WHERE b.id = r.bot_id) OR \
             NOT EXISTS (SELECT 1 FROM croffle.devices d WHERE d.id = r.actor_id AND d.kind = 'device'))",
    )).execute(pool).await?;
    Ok(sqlx::query_as(
        "SELECT e.session_id AS session, e.cursor, e.created_at_ms * 1000 AS since, \
             e.actor_id AS device, e.bot_id AS bot, s.channel_only AS hidden FROM croffle.event_records e \
         JOIN croffle.events v ON v.cursor = e.cursor \
         JOIN croffle.sessions s ON s.id = e.session_id \
         JOIN croffle.bots b ON b.id = e.bot_id \
         JOIN croffle.devices d ON d.id = e.actor_id AND d.kind = 'device' \
         WHERE e.restart_state IN ('pending','notice') AND e.restart_attempt = 0 \
             AND NOT EXISTS (SELECT 1 FROM croffle.event_records p \
                 WHERE p.session_id = e.session_id AND p.restart_state IN ('pending','notice') \
                     AND p.cursor < e.cursor) \
         ORDER BY e.cursor LIMIT 256",
    ).fetch_all(pool).await?)
}

pub(super) async fn claim(chat: &Chat, p: &Pending, lease: Lease) -> Result<Option<Begun>, Fault> {
    // Load attachments outside the transaction: do not borrow a second pool
    // connection while holding session locks.
    let row: Option<(String, i32, i32, i64)> = sqlx::query_as(
        "SELECT e.text, e.image_count, e.file_count, e.reply_to \
         FROM croffle.events e JOIN croffle.event_records r ON r.cursor = e.cursor \
         WHERE e.cursor = $1 AND r.restart_state = 'pending'",
    )
    .bind(p.cursor)
    .fetch_optional(&chat.pool)
    .await?;
    let (prompt, restored, read_only) = if let Some((text, pictures, documents, reply)) = row {
        // Restore errors end this one attempt as an ordinary failure, rather
        // than leaving a permanently unclaimable item ahead of all messages.
        let restored = async {
            let mut attached = Attached {
                question_cursor: Some(p.cursor),
                images: if pictures > 0 {
                    images::load(&chat.pool, p.cursor).await?.into()
                } else {
                    Default::default()
                },
                files: if documents > 0 {
                    files::block(&chat.pool, p.cursor).await?
                } else {
                    Default::default()
                },
                reply: if reply > 0 {
                    quote::block(&chat.pool, p.session, reply, None).await?
                } else {
                    Default::default()
                },
            };
            let references = super::room::references(&chat.pool, p.session, &text).await?;
            if !references.is_empty() {
                attached.reply = format!("{references}{}", attached.reply).into();
            }
            let text = if text.is_empty() {
                if documents > 0 {
                    super::FILES_ONLY
                } else {
                    super::IMAGES_ONLY
                }
                .to_owned()
            } else {
                text
            };
            let prompt = format!(
                "[Resumed after an engine restart; no mutating tool was dispatched.] \
             Continue this request, not a new user message:\n{text}"
            );
            Ok::<_, Fault>((prompt, attached))
        }
        .await;
        match restored {
            Ok((prompt, attached)) => (prompt, Some(Ok(attached)), false),
            Err(fault) => (String::new(), Some(Err(fault)), false),
        }
    } else {
        let report = "[Engine restart: interrupted-unknown] The previous turn stopped after an \
            operation may have been dispatched. Its result is UNKNOWN, not a failure or proof it \
            did nothing. Never retry or repeat that operation, even with different arguments. \
            This turn is read-only: inspect existing history, files, jobs or ACP evidence if \
            available, then tell the user what is known and what needs checking. Do not restart \
            the original task or send anything to another chat, channel, service, worker or node. \
            Mutating tools and approvals are disabled.";
        (report.to_owned(), None, true)
    };
    let mut tx = chat.pool.begin().await?;
    if !lock_sponsored(&mut tx, p.device, p.session, lease.token).await? {
        return Ok(None);
    }
    let bot: Option<i64> =
        sqlx::query_scalar("SELECT id FROM croffle.bots WHERE id = $1 FOR KEY SHARE")
            .bind(p.bot)
            .fetch_optional(&mut *tx)
            .await?;
    if bot.is_none() {
        return Ok(None);
    }
    let ready: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM croffle.event_records r JOIN croffle.events e ON e.cursor = r.cursor \
         JOIN croffle.sessions s ON s.id = r.session_id \
         WHERE r.cursor = $1 AND r.session_id = $2 AND r.actor_id = $3 AND r.bot_id = $4 \
             AND NOT s.connected_app \
             AND NOT EXISTS (SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id) \
             AND (r.restart_state = 'notice' OR (r.bot_id = s.bot_id AND ",
        croffle_engine_records::private_chat!(direct "s"),
        ")) AND r.restart_state = $5 AND r.restart_attempt = 0 \
             AND NOT EXISTS (SELECT 1 FROM croffle.event_records older WHERE older.session_id = r.session_id \
                 AND older.restart_state IN ('pending','notice') AND older.cursor < r.cursor))",
    )).bind(p.cursor).bind(p.session).bind(p.device).bind(p.bot)
        .bind(if read_only { "notice" } else { "pending" }).fetch_one(&mut *tx).await?;
    if !ready {
        return Ok(None);
    }
    if !read_only {
        asking::dismiss(&mut tx, p.device, p.session).await?;
    }
    let turn = start_turn(&mut tx, p.device, p.bot, p.session, Some(p.cursor)).await?;
    if read_only {
        chain::joined(&mut tx, p.cursor, &[turn]).await?;
    }
    sqlx::query("UPDATE croffle.event_records SET restart_state = 'done', restart_attempt = 1, restart_turn = $2 WHERE cursor = $1")
        .bind(p.cursor).bind(turn).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE croffle.event_records SET restart_attempt = 1, \
        restart_state = CASE WHEN $2 THEN 'done' ELSE '' END WHERE cursor = $1",
    )
    .bind(turn)
    .bind(read_only)
    .execute(&mut *tx)
    .await?;
    chat.commit(tx).await?;
    Ok(Some(Begun {
        device: p.device,
        bot: p.bot,
        prompt,
        prior_calls: Vec::new(),
        images: None,
        restored,
        read_only,
        cause: p.cursor,
        turn,
        lease,
    }))
}
