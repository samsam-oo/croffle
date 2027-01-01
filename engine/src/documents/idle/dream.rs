//! Dream looks across chats, independently of Capture and Skill Learning.
//! Reserve an attempt before calling out. Only a successful review closes
//! the bot's local day and advances past the window it actually covered.

mod related;
mod review;
mod window;

use std::collections::HashMap;
use std::time::Duration;

use crate::db::PgPool;
use serde::Serialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use tokio::time::{self, Instant, MissedTickBehavior};

use super::{Actor, CLAIM, MAX_ATTEMPTS, RETRY, authorize, consolidate, newest, shown, topics};
use crate::Fault;
use crate::ai::Ai;
use crate::ai::ledger::Kind;
use crate::events::Events;
use crate::settings;

const POLL: Duration = Duration::from_secs(10 * 60);

/// A window without a pair can gain one on a new reply, a change of
/// position, or a change of zone that separates two local dates.
type Empty = HashMap<i64, (i64, i64, String)>;

#[derive(Serialize)]
pub(super) struct Sample {
    #[serde(skip)]
    pub(super) origin: crate::chat::provenance::Source,
    pub(super) session: i64,
    pub(super) episode: i64,
    pub(super) fresh: bool,
    pub(super) source: i64,
    pub(super) speaker: Option<String>,
    pub(super) user: String,
    pub(super) assistant: String,
}

struct Claim {
    bot: i64,
    token: i64,
    deadline: Instant,
    retry_secs: Option<f64>,
    /// The actor names the newest reply, not necessarily in this window.
    actor: Actor,
    covered: i64,
    version: i64,
    memory: String,
    titles: Vec<String>,
    turns: Vec<Sample>,
}

/// Check at startup and every ten minutes.
pub async fn worker(pool: PgPool, events: Events, ai: Ai, drain: crate::chat::Drain) {
    let mut empty = HashMap::new();
    let mut tick = time::interval(POLL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let Ok(_pass) = drain.automatic() else { return };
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

async fn scan(pool: &PgPool, events: &Events, ai: &Ai, empty: &mut Empty) -> Result<usize, Fault> {
    sqlx::query(
        "INSERT INTO croffle.dream_reviews (bot_id) SELECT b.id FROM croffle.bots b \
         WHERE NOT EXISTS (SELECT 1 FROM croffle.dream_reviews r WHERE r.bot_id = b.id) \
         FOR KEY SHARE OF b ON CONFLICT (workspace_id, bot_id) DO NOTHING",
    )
    .execute(pool)
    .await?;
    let bots: Vec<i64> = sqlx::query_scalar(
        "SELECT bot_id FROM croffle.dream_reviews \
         WHERE claim IS NULL OR claim_expires <= now() ORDER BY bot_id",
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
    empty: &mut Empty,
) -> Result<bool, Fault> {
    let Some(mut claim) = prepare(pool, bot, empty).await? else {
        return Ok(false);
    };
    if let Err(fault) = run(pool, events, ai, &mut claim).await {
        // Count a normal failure's backoff from the failure. An expired
        // lease already has a retry time, and a switch may have revoked it.
        sqlx::query(
            "UPDATE croffle.dream_reviews SET claim = NULL, claim_expires = NULL, \
                 retry_at = statement_timestamp() + make_interval(secs => $3) \
             WHERE bot_id = $1 AND claim = $2 AND claim_expires > statement_timestamp()",
        )
        .bind(bot)
        .bind(claim.token)
        .bind(claim.retry_secs)
        .execute(pool)
        .await?;
        return Err(fault);
    }
    Ok(true)
}

/// Hold the learning policy stable through selection and reservation, never
/// through a model call. A toggle meanwhile takes away the token.
async fn prepare(pool: &PgPool, bot: i64, empty: &mut Empty) -> Result<Option<Claim>, Fault> {
    let mut tx = pool.begin().await?;
    settings::lock_learning(&mut tx, bot).await?;
    let policy = settings::learning(&mut *tx, bot).await?;
    if !policy.dream_enabled() {
        return Ok(None);
    }
    // A NULL retry time on a used day closes it, including after a
    // successful NO_CHANGE. A new local date starts with a fresh budget.
    let due: Option<(i64, i64, i32)> = sqlx::query_as(
        "SELECT since, cursor, CASE WHEN last_day = wall::date THEN attempts + 1 ELSE 1 END \
         FROM croffle.dream_reviews CROSS JOIN (SELECT now() AT TIME ZONE $3 AS wall) clock \
         WHERE bot_id = $1 AND extract(hour FROM wall) >= $2::bigint \
           AND (last_day IS NULL OR last_day < wall::date \
                OR (last_day = wall::date AND attempts < $4 AND retry_at <= now())) \
           AND (claim IS NULL OR claim_expires <= now()) \
           AND NOT EXISTS (SELECT 1 FROM croffle.sessions WHERE bot_id = $1 \
               AND members = '{}' AND NOT channel_only \
               AND (ai_turn IS NOT NULL OR lease_expires > now()))",
    )
    .bind(bot)
    .bind(policy.dream_hour)
    .bind(&policy.dream_zone)
    .bind(MAX_ATTEMPTS)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((since, cursor, attempt)) = due else {
        return Ok(None);
    };
    let Some((latest, device)) = newest(&mut *tx, bot).await? else {
        return Ok(None);
    };
    if latest <= cursor
        || empty.get(&bot).is_some_and(|(start, end, zone)| {
            *start == cursor && *end == latest && *zone == policy.dream_zone
        })
    {
        return Ok(None);
    }
    let (turns, covered) =
        window::samples(&mut tx, bot, since, cursor, latest, &policy.dream_zone).await?;
    if turns.is_empty() {
        empty.insert(bot, (cursor, latest, policy.dream_zone));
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
    // Reserve the retry too: a crash spends the attempt but cannot lose
    // the window. Don't carry a selection across midnight or a clock fold.
    let retry_secs = (attempt < MAX_ATTEMPTS).then_some(RETRY.as_secs_f64() * f64::from(attempt));
    let deadline = Instant::now() + CLAIM;
    let token = sqlx::query_scalar(
        "UPDATE croffle.dream_reviews SET claim = nextval('croffle.idle_claims'), \
             claim_expires = statement_timestamp() + make_interval(secs => $2), \
             last_day = wall::date, attempts = $5, \
             retry_at = statement_timestamp() + make_interval(secs => $6) \
         FROM (SELECT statement_timestamp() AT TIME ZONE $4 AS wall) clock \
         WHERE bot_id = $1 AND extract(hour FROM wall) >= $3::bigint \
           AND wall::date = (now() AT TIME ZONE $4)::date RETURNING claim",
    )
    .bind(bot)
    .bind(CLAIM.as_secs_f64())
    .bind(policy.dream_hour)
    .bind(&policy.dream_zone)
    .bind(attempt)
    .bind(retry_secs)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(token) = token else {
        return Ok(None);
    };
    tx.commit().await?;
    Ok(Some(Claim {
        bot,
        token,
        deadline,
        retry_secs,
        actor,
        covered,
        version,
        memory,
        titles,
        turns,
    }))
}

/// JSON escaping can expand even an in-budget transcript. Keep every
/// selected source, and validate against exactly the shortened data sent.
/// In the worst case even MEMORY needs trimming: send only complete lines.
fn fit(
    memory: &mut String,
    mut titles: &[String],
    mut related: &[String],
    turns: &mut [Sample],
) -> Result<String, Fault> {
    memory.truncate(super::review_memory(memory).len());
    let mut limit = 1500;
    loop {
        match review::prompt(memory, titles, related, turns) {
            Err(Fault::Invalid) if limit <= 375 && !titles.is_empty() => titles = &[],
            Err(Fault::Invalid) if limit <= 375 && !related.is_empty() => related = &[],
            Err(Fault::Invalid) if limit > 64 => {
                limit /= 2;
                for turn in &mut *turns {
                    turn.user.truncate(turn.user.floor_char_boundary(limit));
                    turn.assistant
                        .truncate(turn.assistant.floor_char_boundary(limit / 3));
                }
            }
            Err(Fault::Invalid) if !memory.is_empty() => {
                let end = memory.floor_char_boundary(memory.len() / 2);
                memory.truncate(memory[..end].rfind('\n').unwrap_or(0));
            }
            result => return result,
        }
    }
}

/// Authorization locks the bot's direct sessions. Recheck leases and also
/// chats other than the newest: any one could now have private chat notes, or
/// have had a turn taken back.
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
    let sources: Vec<_> = turns.iter().map(|t| t.source).collect();
    if blocked || !shown(&mut **tx, &sources).await? {
        Err(Fault::Conflict)
    } else {
        Ok(())
    }
}

/// Check again after retrieval, then again when filing. Ideas and
/// NO_CHANGE depend on the version the model saw just as facts do.
async fn guarded(pool: &PgPool, claim: &Claim) -> Result<Transaction<'static, Postgres>, Fault> {
    let bot = claim.bot;
    let mut tx = pool.begin().await?;
    settings::lock_learning(&mut tx, bot).await?;
    if !settings::learning(&mut *tx, bot).await?.dream_enabled() {
        return Err(Fault::Conflict);
    }
    check(pool, &mut tx, bot, claim.actor, &claim.turns).await?;
    sqlx::query(
        "SELECT 1 FROM croffle.dream_reviews r JOIN croffle.bot_contexts c USING (bot_id) \
         JOIN croffle.documents d ON d.id = c.memory_document_id \
         WHERE r.bot_id = $1 AND r.claim = $2 AND r.claim_expires > statement_timestamp() \
           AND d.version = $3 FOR SHARE OF d",
    )
    .bind(bot)
    .bind(claim.token)
    .bind(claim.version)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Fault::Conflict)?;
    Ok(tx)
}

async fn ask(pool: &PgPool, ai: &Ai, claim: &mut Claim) -> Result<String, Fault> {
    let related = if claim.titles.is_empty() {
        Vec::new()
    } else {
        related::context(pool, claim.bot, &claim.turns).await?
    };
    let prompt = fit(&mut claim.memory, &claim.titles, &related, &mut claim.turns)?;
    guarded(pool, claim).await?.commit().await?;
    ai.review(pool, claim.bot, Kind::Dream, &prompt).await
}

async fn run(pool: &PgPool, events: &Events, ai: &Ai, claim: &mut Claim) -> Result<(), Fault> {
    let bot = claim.bot;
    // Account fallback and retrieval together must not outlive the lease.
    let answer = time::timeout_at(claim.deadline, ask(pool, ai, claim))
        .await
        .map_err(|_| Fault::Unavailable)??;
    let (facts, ideas) = review::parse(&answer, &claim.memory, &claim.turns)?;
    let mut tx = guarded(pool, claim).await?;
    let held = sqlx::query(
        "UPDATE croffle.dream_reviews SET cursor = $3, ideas = $4, \
             ideas_until = CASE WHEN cardinality($4::text[]) > 0 THEN now() + interval '24 hours' END, \
             claim = NULL, claim_expires = NULL, retry_at = NULL \
         WHERE bot_id = $1 AND claim = $2 AND claim_expires > statement_timestamp()",
    )
    .bind(bot)
    .bind(claim.token)
    .bind(claim.covered)
    .bind(&ideas)
    .execute(&mut *tx)
    .await?;
    if held.rows_affected() == 0 {
        return Err(Fault::Conflict);
    }
    if !facts.is_empty() {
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
    crate::changes::publish(pool, croffle_proto::v1::RpcMethod::AiDreamsGet);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai;

    #[test]
    fn escaping_cannot_drop_the_end_of_a_reserved_window() {
        let mut memory = format!("Keep this line.\n{}", "\u{1f}".repeat(8176));
        let mut turns: Vec<_> = (0..80)
            .map(|i| Sample {
                origin: crate::chat::provenance::Source::new(i / 4 + 1, "작업 기록", None),
                session: i / 4 + 1,
                episode: i / 4 + 1,
                source: i + 1,
                fresh: true,
                speaker: None,
                user: format!("turn {i}: {}", "\u{1f}".repeat(360)),
                assistant: "\u{1f}".repeat(125),
            })
            .collect();
        let prompt = fit(&mut memory, &[], &[], &mut turns).expect("fits");
        assert!(prompt.len() <= ai::MAX_PROMPT);
        let data: serde_json::Value =
            serde_json::from_str(prompt.lines().last().expect("data")).expect("JSON");
        assert_eq!(data["memory"], "Keep this line.");
        assert_eq!(data["turns"][79]["source"], 80);
        assert_eq!(data["turns"][79]["user"], turns[79].user);
        assert!(turns[79].user.starts_with("turn 79: "));
    }
}
