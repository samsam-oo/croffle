//! Dream looks across chats, independently of Capture and Skill Learning.
//! The day is reserved before the model runs, but only a successful review
//! moves the cursor. A crash or a failed write therefore costs at most one
//! attempt that UTC day and leaves the turns for the next one.

mod review;

use std::collections::HashMap;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::{self, MissedTickBehavior};

use super::{Actor, CLAIM, authorize, consolidate, newest, speaker, topics};
use crate::Fault;
use crate::ai::Ai;
use crate::events::Events;
use crate::settings;

const POLL: Duration = Duration::from_secs(10 * 60);
const CHAT_BYTES: usize = 4000;
const TOTAL_BYTES: usize = 40000;

#[derive(Serialize)]
pub(super) struct Sample {
    pub(super) session: i64,
    pub(super) source: i64,
    pub(super) speaker: Option<String>,
    pub(super) user: String,
    pub(super) assistant: String,
}

struct Claim {
    bot: i64,
    token: i64,
    latest: i64,
    actor: Actor,
    version: i64,
    memory: String,
    turns: Vec<Sample>,
    prompt: String,
}

/// Check at startup and every ten minutes. A window without a pair cannot
/// gain one until there is a new reply; remember only its newest cursor.
pub async fn worker(pool: PgPool, events: Events, ai: Ai) {
    let mut empty = HashMap::new();
    let mut tick = time::interval(POLL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if let Err(fault) = scan(&pool, &events, &ai, &mut empty).await {
            tracing::warn!(dream.fault = fault.code(), "dream pass failed");
        }
    }
}

/// Review due bots one at a time. Counts completed reviews, including ones
/// with no changes, not attempts or bots still waiting for another chat.
pub async fn pass(pool: &PgPool, events: &Events, ai: &Ai) -> Result<usize, Fault> {
    scan(pool, events, ai, &mut HashMap::new()).await
}

async fn scan(
    pool: &PgPool,
    events: &Events,
    ai: &Ai,
    empty: &mut HashMap<i64, i64>,
) -> Result<usize, Fault> {
    sqlx::query(
        "INSERT INTO croffle.dream_reviews (bot_id) SELECT id FROM croffle.bots \
         ON CONFLICT (bot_id) DO NOTHING",
    )
    .execute(pool)
    .await?;
    let bots: Vec<i64> = sqlx::query_scalar(
        "SELECT bot_id FROM croffle.dream_reviews \
         WHERE (last_day IS NULL OR last_day < (now() AT TIME ZONE 'UTC')::date) \
           AND (claim IS NULL OR claim_expires < now()) ORDER BY bot_id",
    )
    .fetch_all(pool)
    .await?;
    let mut finished = 0;
    for bot in bots {
        match attempt(pool, events, ai, bot, empty).await {
            Ok(done) => finished += usize::from(done),
            Err(fault) => {
                tracing::warn!(bot.id = bot, dream.fault = fault.code(), "dream deferred")
            }
        }
    }
    Ok(finished)
}

async fn attempt(
    pool: &PgPool,
    events: &Events,
    ai: &Ai,
    bot: i64,
    empty: &mut HashMap<i64, i64>,
) -> Result<bool, Fault> {
    let Some(claim) = prepare(pool, bot, empty).await? else {
        return Ok(false);
    };
    if let Err(fault) = run(pool, events, ai, &claim).await {
        sqlx::query(
            "UPDATE croffle.dream_reviews SET claim = NULL, claim_expires = NULL \
             WHERE bot_id = $1 AND claim = $2",
        )
        .bind(bot)
        .bind(claim.token)
        .execute(pool)
        .await?;
        return Err(fault);
    }
    Ok(true)
}

/// Hold the learning policy stable through selection and reservation, never
/// through a model call. A toggle meanwhile takes away the token.
async fn prepare(
    pool: &PgPool,
    bot: i64,
    empty: &mut HashMap<i64, i64>,
) -> Result<Option<Claim>, Fault> {
    let mut tx = pool.begin().await?;
    settings::lock_learning(&mut tx, bot).await?;
    let policy = settings::learning(&mut *tx, bot).await?;
    if !policy.dream_enabled() {
        return Ok(None);
    }
    let due: Option<(i64, i64)> = sqlx::query_as(
        "SELECT since, cursor FROM croffle.dream_reviews \
         WHERE bot_id = $1 AND extract(hour FROM now() AT TIME ZONE 'UTC') >= $2::bigint \
           AND (last_day IS NULL OR last_day < (now() AT TIME ZONE 'UTC')::date) \
           AND (claim IS NULL OR claim_expires < now()) \
           AND NOT EXISTS (SELECT 1 FROM croffle.sessions WHERE bot_id = $1 \
               AND members = '{}' AND NOT channel_only \
               AND (ai_turn IS NOT NULL OR lease_expires > now()))",
    )
    .bind(bot)
    .bind(policy.dream_hour)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((since, cursor)) = due else {
        return Ok(None);
    };
    let Some((latest, device)) = newest(&mut *tx, bot).await? else {
        return Ok(None);
    };
    if latest <= cursor || empty.get(&bot) == Some(&latest) {
        return Ok(None);
    }
    let mut turns = samples(&mut tx, bot, since, cursor, latest).await?;
    if turns.is_empty() {
        empty.insert(bot, latest);
        return Ok(None);
    }
    let actor = Actor::Idle {
        device,
        source: latest,
        memory: true,
    };
    check(pool, &mut tx, bot, actor, &turns).await?;
    // Unlike a context request this never loads SOUL, USER or the links.
    let (version, memory): (i64, String) = sqlx::query_as(
        "SELECT d.version, d.content FROM croffle.bot_contexts c \
         JOIN croffle.documents d ON d.id = c.memory_document_id WHERE c.bot_id = $1",
    )
    .bind(bot)
    .fetch_one(&mut *tx)
    .await?;
    let titles = topics(&mut *tx, bot).await?;
    let prompt = fit(&memory, &titles, &mut turns)?;
    let token = sqlx::query_scalar(
        "UPDATE croffle.dream_reviews SET claim = nextval('croffle.idle_claims'), \
             claim_expires = statement_timestamp() + make_interval(secs => $2), \
             last_day = (statement_timestamp() AT TIME ZONE 'UTC')::date \
         WHERE bot_id = $1 AND extract(hour FROM statement_timestamp() AT TIME ZONE 'UTC') \
             >= $3::bigint RETURNING claim",
    )
    .bind(bot)
    .bind(CLAIM.as_secs_f64())
    .bind(policy.dream_hour)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(token.map(|token| Claim {
        bot,
        token,
        latest,
        actor,
        version,
        memory,
        turns,
        prompt,
    }))
}

/// Rank conversations, not individual turns: one busy chat cannot hide all
/// the others. Discord answers use their own conversation's channel-only
/// session and the sender of the exchange. A shared thread is still just
/// one session. Only a speaker with two different sessions can contribute.
async fn samples(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    since: i64,
    cursor: i64,
    latest: i64,
) -> Result<Vec<Sample>, Fault> {
    type Row = (i64, i64, Option<String>, String, String);
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "WITH eligible AS NOT MATERIALIZED (SELECT n.* FROM ",
        turns!("$1", "$2", "$3", "$4", ""),
        " n CROSS JOIN (SELECT CASE WHEN $3::bigint = $2::bigint THEN \
               floor(extract(epoch FROM now() - interval '168 hours') * 1000)::bigint \
               ELSE 0 END AS cutoff) window_start \
         WHERE n.created_at_ms >= cutoff AND n.requested_at_ms >= cutoff \
           AND n.request ~ '\\S' AND n.reply ~ '\\S'), \
         heads AS (SELECT session, sender, max(source) AS latest FROM eligible \
                   GROUP BY session, sender), \
         ranked AS (SELECT *, count(*) OVER (PARTITION BY sender) AS chats, \
                       max(latest) OVER (PARTITION BY sender) AS newest FROM heads), \
         chosen AS (SELECT * FROM ranked WHERE chats >= 2 \
                    ORDER BY newest DESC, latest DESC LIMIT 20) \
         SELECT c.session, t.source, c.sender, left(t.request, 1500), left(t.reply, 500) \
         FROM chosen c CROSS JOIN LATERAL ( \
             SELECT e.source, e.request, e.reply, row_number() OVER (ORDER BY e.source DESC) AS pos \
             FROM eligible e WHERE e.session = c.session AND e.sender IS NOT DISTINCT FROM c.sender \
             ORDER BY e.source DESC LIMIT 4) t \
         ORDER BY t.pos, c.newest DESC, c.latest DESC",
    ))
    .bind(bot)
    .bind(since)
    .bind(cursor)
    .bind(latest)
    .fetch_all(&mut **tx)
    .await?;
    let mut turns = Vec::new();
    let mut remaining = TOTAL_BYTES;
    let mut budgets = HashMap::new();
    for (session, source, sender, mut user, mut assistant) in rows {
        let budget = budgets.entry(session).or_insert(CHAT_BYTES);
        let available = remaining.min(*budget);
        if available < 4 {
            continue;
        }
        user.truncate(user.floor_char_boundary(available.min(1500)));
        assistant.truncate(assistant.floor_char_boundary((available - user.len()).min(500)));
        let bytes = user.len() + assistant.len();
        *budget -= bytes;
        remaining -= bytes;
        turns.push(Sample {
            session,
            source,
            speaker: sender.map(|id| speaker(&id)),
            user,
            assistant,
        });
    }
    Ok(turns)
}

/// JSON escaping can expand even an in-budget transcript. Keep the exact
/// shortened user text for quote checks, without adding synthetic ellipses.
fn fit(memory: &str, mut titles: &[String], turns: &mut Vec<Sample>) -> Result<String, Fault> {
    let mut limit = 1500;
    loop {
        match review::prompt(memory, titles, turns) {
            Err(Fault::Invalid) if limit > 64 => limit /= 2,
            // Even MEMORY and titles can expand. Keep at least the leading
            // pair, the newest two chats of the most recent speaker.
            Err(Fault::Invalid) if !titles.is_empty() => {
                titles = &[];
                continue;
            }
            Err(Fault::Invalid) if turns.len() > 2 => {
                turns.truncate((turns.len() / 2).max(2));
                continue;
            }
            result => return result,
        }
        for turn in &mut *turns {
            turn.user.truncate(turn.user.floor_char_boundary(limit));
            turn.assistant
                .truncate(turn.assistant.floor_char_boundary(limit / 3));
        }
    }
}

/// Authorization locks the bot's direct sessions. Recheck leases and also
/// chats other than the newest: any one could now have private chat notes.
async fn check(
    pool: &PgPool,
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    actor: Actor,
    turns: &[Sample],
) -> Result<(), Fault> {
    authorize(pool, tx, bot, actor).await?;
    let sessions: Vec<_> = turns
        .iter()
        .filter(|t| t.speaker.is_none())
        .map(|t| t.session)
        .collect();
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE bot_id = $1 AND ( \
             (members = '{}' AND NOT channel_only AND lease_expires > now()) OR \
             (id = ANY($2) AND (members <> '{}' OR channel_only OR notes_version > 0))))",
    )
    .bind(bot)
    .bind(sessions)
    .fetch_one(&mut **tx)
    .await?;
    if blocked {
        Err(Fault::Conflict)
    } else {
        Ok(())
    }
}

async fn run(pool: &PgPool, events: &Events, ai: &Ai, claim: &Claim) -> Result<(), Fault> {
    let bot = claim.bot;
    let answer = ai.review(pool, bot, &claim.prompt).await?;
    let (facts, ideas) = review::parse(&answer, &claim.memory, &claim.turns)?;
    let mut tx = pool.begin().await?;
    settings::lock_learning(&mut tx, bot).await?;
    if !settings::learning(&mut *tx, bot).await?.dream_enabled() {
        return Err(Fault::Conflict);
    }
    check(pool, &mut tx, bot, claim.actor, &claim.turns).await?;
    let held = sqlx::query(
        "UPDATE croffle.dream_reviews SET cursor = $3, ideas = $4, \
             ideas_until = CASE WHEN cardinality($4::text[]) > 0 THEN now() + interval '24 hours' END, \
             claim = NULL, claim_expires = NULL \
         WHERE bot_id = $1 AND claim = $2 AND claim_expires > now()",
    )
    .bind(bot)
    .bind(claim.token)
    .bind(claim.latest)
    .bind(&ideas)
    .execute(&mut *tx)
    .await?;
    if held.rows_affected() == 0 {
        return Err(Fault::Conflict);
    }
    if facts.is_empty() {
        // Ideas and NO_CHANGE also depend on the version the model saw.
        sqlx::query(
            "SELECT 1 FROM croffle.bot_contexts c JOIN croffle.documents d \
             ON d.id = c.memory_document_id WHERE c.bot_id = $1 AND d.version = $2 FOR SHARE OF d",
        )
        .bind(bot)
        .bind(claim.version)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Conflict)?;
    } else {
        let mut sources: Vec<_> = facts
            .iter()
            .flat_map(|fact| fact.sources.iter().copied())
            .collect();
        sources.sort_unstable();
        sources.dedup();
        if sources.len() > consolidate::MAX_SOURCES {
            return Err(Fault::Invalid);
        }
        let memory = json!({"version": claim.version});
        consolidate::apply(&mut tx, bot, claim.actor, &memory, &facts, &[], &sources).await?;
    }
    tx.commit().await?;
    if !facts.is_empty() {
        events.notify();
    }
    tracing::info!(
        bot.id = bot,
        dream.facts = facts.len(),
        dream.ideas = ideas.len(),
        "dream finished"
    );
    Ok(())
}
