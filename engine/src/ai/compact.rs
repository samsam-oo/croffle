//! Context of a stored direct turn, whatever started it, scoped to its actual
//! answering account. The CLI's own session is authoritative until it goes
//! away or a checkpoint is ready. Never replay history on an ordinary resume.

use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

use crate::db::PgPool;
use croffle_proto::v1;
use sqlx::{Postgres, Transaction};
use tokio::sync::Notify;

use super::ledger::Bill;
use super::{Ai, Hold, Profile, Turn, context, data, web};
use crate::Fault;
use crate::config::ApprovalMode;
use crate::events;

/// The direct chat `$1` as the session row `s`, unless it is archived, also
/// one of a connected app or a channel conversation: where idle work on its
/// own provider session, admission and publication included, may happen.
macro_rules! direct_chat {
    () => {
        "s.id = $1 AND s.members = '{}' AND NOT s.archived AND NOT EXISTS (\
             SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)"
    };
}

/// Whether the provider session `a` (`croffle.ai_sessions`) of the session
/// row `$chat` knows messages that were taken back since its last turn there.
/// It is then never resumed, compacted or measured, and the next turn of its
/// account starts anew from what the chat still has. Undoing makes it good
/// again.
macro_rules! stale {
    ($chat:literal) => {
        concat!("(", $chat, ".rewound > coalesce(a.last_turn, 0))")
    };
}

/// Whose content may go to other chats: what the user and the bot said to
/// each other alone, never what a connected app or a channel wrote. What a
/// turn may do does not depend on it.
/// `s` is the session row. `direct` is the same for the session row `$chat`,
/// archived or not.
macro_rules! private_chat {
    (scope) => {
        concat!(
            private_chat!(direct "s"),
            " AND NOT s.archived AND NOT EXISTS (\
                 SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)"
        )
    };
    (direct $chat:literal) => {
        concat!(
            $chat,
            ".members = '{}' AND NOT ",
            $chat,
            ".channel_only AND NOT ",
            $chat,
            ".connected_app AND NOT EXISTS (\
                 SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = ",
            $chat,
            ".id)"
        )
    };
    // $1 bots, $2 session, as in /history. An import is an ordered prefix
    // of the chat, not a series of AI turns. Each final cursor names one
    // message, even for consecutive messages from the same speaker.
    (imports) => {
        "SELECT a.cursor AS id, a.bot_id AS bot, a.image_count AS images, \
                CASE a.kind WHEN 'import_user' THEN 'user' ELSE 'assistant' END AS role, \
                COALESCE(( \
                    SELECT string_agg(p.text, '' ORDER BY p.cursor) FROM croffle.events p \
                    WHERE p.session_id = a.session_id AND p.bot_id = a.bot_id \
                      AND p.kind = a.kind || '_part' AND p.cursor < a.cursor \
                      AND p.cursor > COALESCE(( \
                          SELECT e.cursor FROM croffle.events e \
                          WHERE e.session_id = a.session_id AND e.bot_id = a.bot_id \
                            AND e.kind IN ('import_user', 'import_assistant') \
                            AND e.cursor < a.cursor ORDER BY e.cursor DESC LIMIT 1 \
                      ), 0) \
                ), '') || a.text AS text \
         FROM croffle.sessions s JOIN croffle.events a \
           ON a.session_id = s.id AND a.bot_id = s.bot_id \
         WHERE s.id = $2 AND s.bot_id = ANY ($1) AND a.cursor < s.ai_turn \
           AND a.kind IN ('import_user', 'import_assistant') AND s.members = '{}'"
    };
}
pub(crate) use private_chat;

pub(crate) mod api;
mod history;
pub(super) mod jobs;
pub(super) mod recall;

/// The current input and continuation get first claim on this space;
/// recalled notes and chats may use what's left. Documents, skills and
/// services are separate. Never cut the user's input.
const REPLAY_BYTES: usize = 48 * 1024;

/// `value` as one line of JSON for a tagged prompt block, which nothing in it
/// can close.
pub(crate) fn json_line(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value)
        .expect("plain data as JSON")
        .replace('<', "\\u003c")
}

#[derive(Default, Clone, Copy)]
pub(super) struct Reading {
    pub(super) used: Option<i64>,
    pub(super) window: Option<i64>,
    pub(super) compacted: bool,
    pub(super) before: Option<i64>,
    pub(super) overflow: bool,
}

/// The latest observation in one attempt, not a sum of billable work. A
/// compact boundary invalidates the old count, not the model's capacity.
#[derive(Default)]
pub(super) struct Meter {
    /// The sum of billable work, kept apart for the usage records.
    pub(super) bill: Bill,
    reading: Mutex<Reading>,
    boundary: Notify,
    applied: Option<(Arc<Boundaries>, i64)>,
}

/// Confirmed native boundaries of one stored chat turn. The chat records
/// them in its ordered transactions, including any still pending at its end.
#[derive(Default)]
pub(crate) struct Boundaries {
    state: Mutex<BoundaryState>,
    changed: Notify,
}

#[derive(Default)]
struct BoundaryState {
    accounts: Vec<i64>,
    stored: usize,
}

impl Boundaries {
    fn state(&self) -> std::sync::MutexGuard<'_, BoundaryState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) async fn changed(&self) {
        self.changed.notified().await;
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.state().accounts.len()
    }

    pub(crate) fn pending(&self) -> bool {
        let state = self.state();
        state.accounts.len() > state.stored
    }

    pub(crate) async fn store(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        device: i64,
        bot: i64,
        session: i64,
    ) -> Result<usize, Fault> {
        let (stored, count, accounts) = {
            let state = self.state();
            if state.stored == state.accounts.len() {
                return Ok(state.stored);
            }
            (
                state.stored,
                state.accounts.len(),
                state.accounts[state.stored..].to_vec(),
            )
        };
        // The same session lock prevents another turn from replacing these
        // provider sessions. Forget their stamps even if this reply failed
        // or was stopped before the runtime's own unstamp could finish.
        sqlx::query(
            "UPDATE croffle.ai_sessions SET context = NULL \
             WHERE session_id = $1 AND account_id = ANY($2)",
        )
        .bind(session)
        .bind(&accounts)
        .execute(&mut **tx)
        .await?;
        for _ in stored..count {
            append(tx, device, bot, session).await?;
        }
        Ok(count)
    }

    pub(crate) fn committed(&self, count: usize) {
        self.state().stored = count;
    }
}

/// No provider output, session identifier or generated summary enters the log.
async fn append(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    bot: i64,
    session: i64,
) -> Result<(), Fault> {
    events::append_in(
        tx,
        device,
        v1::Event {
            kind: "context_compacted".into(),
            bot_id: bot,
            session_id: session,
            ..v1::Event::default()
        },
    )
    .await?;
    Ok(())
}

fn tokens(value: i64) -> Option<i64> {
    (1..=i64::from(i32::MAX)).contains(&value).then_some(value)
}

impl Meter {
    pub(super) fn track(&mut self, applied: Option<Arc<Boundaries>>, account: i64) {
        self.applied = applied.map(|applied| (applied, account));
    }

    fn reading(&self) -> std::sync::MutexGuard<'_, Reading> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn usage(&self, used: i64, window: Option<i64>) {
        let mut reading = self.reading();
        if let Some(used) = tokens(used) {
            reading.used = Some(used);
        }
        if let Some(window) = window.and_then(tokens) {
            reading.window = Some(window);
        }
    }

    pub(super) fn window(&self, window: i64) {
        if let Some(window) = tokens(window) {
            self.reading().window = Some(window);
        }
    }

    pub(super) fn compacted(&self) {
        let mut reading = self.reading();
        reading.compacted = true;
        if let Some(before) = reading.used.take() {
            reading.before = Some(before);
        }
        if let Some((applied, account)) = &self.applied {
            applied.state().accounts.push(*account);
            applied.changed.notify_one();
        }
        self.boundary.notify_one();
    }

    /// Waits for a compaction, also one reported before this call.
    pub(super) async fn boundary(&self) {
        self.boundary.notified().await;
    }

    pub(super) fn overflow(&self) {
        self.reading().overflow = true;
    }

    pub(super) fn snapshot(&self) -> Reading {
        *self.reading()
    }
}

/// What a direct turn of any cause goes on from. A turn elsewhere has nothing
/// of it. A `stale!` provider session is `pending` a fold.
#[derive(Default, sqlx::FromRow)]
pub(super) struct Resume {
    remote: Option<String>,
    context: Option<Vec<i64>>,
    pending: Option<String>,
    prepared: bool,
    pub(super) keep_warm: bool,
    recall: bool,
}

impl Resume {
    pub(super) async fn load(pool: &PgPool, session: i64, account: i64) -> Result<Self, Fault> {
        Ok(sqlx::query_as(concat!(
            "SELECT a.remote, a.context, CASE WHEN ",
            stale!("s"),
            " THEN 'fold' ELSE a.pending END AS pending, \
                    COALESCE(a.compact_turn = a.last_turn AND \
                        ((a.pending = 'fork' AND a.compact_kind = 'fork') OR \
                         (a.pending = 'fold' AND a.compact_kind IN ('summary', 'excerpts'))) \
                        AND NOT ",
            stale!("s"),
            ", false) AS prepared, \
                    COALESCE(p.keep_warm, true) AS keep_warm, \
                    COALESCE(p.recall, true) AS recall \
             FROM croffle.sessions s \
             LEFT JOIN croffle.ai_sessions a ON a.session_id = s.id AND a.account_id = $2 \
             LEFT JOIN croffle.chat_context_settings p ON p.bot_id = s.bot_id \
             WHERE s.id = $1",
        ))
        .bind(session)
        .bind(account)
        .fetch_one(pool)
        .await?)
    }

    pub(super) fn remote(&self, recovering: bool) -> Option<&str> {
        if recovering || self.pending.as_deref() == Some("fold") {
            None
        } else {
            self.remote.as_deref()
        }
    }

    pub(super) async fn prompt<'a>(
        &self,
        pool: &PgPool,
        ids: (i64, i64, i64),
        context: &context::Context,
        input: &'a str,
        query: &recall::Query<'_>,
        recovering: bool,
    ) -> Result<(Cow<'a, str>, bool), Fault> {
        let received = self.remote(recovering).map(|_| self.context.as_deref());
        if let Some(Some(stamp)) = received
            && let Some(unsettled) = context.unsettled(stamp)
        {
            sqlx::query(
                "UPDATE croffle.ai_sessions SET context = $5 \
                 WHERE session_id = $1 AND account_id = $2 AND remote = $3 AND context = $4",
            )
            .bind(ids.1)
            .bind(ids.2)
            .bind(self.remote.as_deref())
            .bind(stamp)
            .bind(unsettled)
            .execute(pool)
            .await?;
        }
        let adopted = self.prepared && !recovering && self.pending.as_deref() == Some("fork");
        let budget = REPLAY_BYTES.saturating_sub(input.len());
        if budget == 0 {
            return Ok((context.prompt(input, received), adopted));
        }
        let (bot, session, _) = ids;
        let (continuation, ()) = tokio::try_join!(
            self.continuation(pool, ids, budget, received.is_some(), recovering),
            async {
                if self.recall {
                    query.load(pool, bot, session).await;
                }
                Ok(())
            },
        )?;
        let adopted = adopted
            || (self.prepared
                && self.pending.as_deref() == Some("fold")
                && !continuation.is_empty());
        let recalled = if self.recall {
            query.block(budget.saturating_sub(continuation.len()))
        } else {
            String::new()
        };
        if recalled.is_empty() && continuation.is_empty() {
            return Ok((context.prompt(input, received), adopted));
        }
        let mut text = context.prompt("", received).into_owned();
        if text.is_empty() {
            text = recalled;
        } else {
            text.reserve(recalled.len() + continuation.len() + input.len());
            text.push_str(&recalled);
        }
        if text.is_empty() {
            text = continuation;
        } else {
            text.reserve(continuation.len() + input.len());
            text.push_str(&continuation);
        }
        text.push_str(input);
        Ok((Cow::Owned(text), adopted))
    }

    /// Earlier messages of this chat that the provider session does not
    /// have. An ordinary resume (`resumed`) already has them all.
    async fn continuation(
        &self,
        pool: &PgPool,
        (bot, session, account): (i64, i64, i64),
        budget: usize,
        resumed: bool,
        recovering: bool,
    ) -> Result<String, Fault> {
        if self.pending.is_none() && resumed {
            return Ok(String::new());
        }
        if self.remote.is_none() {
            return history::initial(pool, bot, session, budget).await;
        }
        // A confirmed fork already has the compacted context. If that fork
        // itself was lost, recover with the usual checkpoint and excerpts.
        let (summary, through): (String, i64) =
            if !recovering && self.pending.as_deref() == Some("fork") {
                (String::new(), -1)
            } else {
                sqlx::query_as(
                    "SELECT summary, through_turn FROM croffle.ai_sessions \
                     WHERE session_id = $1 AND account_id = $2",
                )
                .bind(session)
                .bind(account)
                .fetch_one(pool)
                .await?
            };
        history::replay(pool, bot, session, account, &summary, through, budget).await
    }
}

/// Whether to run `turn`, which failed with `fault`, once more in a new
/// provider session. A retry always starts cold, so it has no `turn.resume`
/// of its own. A rate limit is not context overflow. Nothing, including a
/// dispatched steering message or a timeout, may already have acted.
pub(super) fn retry(turn: &Turn<'_>, fault: Fault) -> bool {
    turn.resume.is_some()
        && !turn.acted()
        && !turn.stalled()
        && (fault == Fault::Conflict || (fault == Fault::Limited && turn.meter.snapshot().overflow))
}

/// Forgets what the provider session `remote`, if any, had received, since a
/// compaction may have dropped it. For a turn still running or one that ends
/// without a reply: a completed one stores its own stamp, so a failed write
/// is left alone.
pub(super) async fn unstamp(pool: &PgPool, session: i64, account: i64, remote: Option<&str>) {
    let Some(remote) = remote else {
        return;
    };
    let _ = sqlx::query(
        "UPDATE croffle.ai_sessions SET context = NULL \
         WHERE session_id = $1 AND account_id = $2 AND remote = $3 AND context IS NOT NULL",
    )
    .bind(session)
    .bind(account)
    .bind(remote)
    .execute(pool)
    .await;
}

/// Drops the checkpoints of `session` that cover a turn from `from` on, the
/// first one any of which was taken back, in the transaction that does it.
pub(crate) async fn rewound(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    from: i64,
) -> Result<(), Fault> {
    sqlx::query(
        "UPDATE croffle.ai_sessions SET summary = '', through_turn = 0 \
         WHERE session_id = $1 AND through_turn >= $2",
    )
    .bind(session)
    .bind(from)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Lets each account go on in the chat `fork` from the copies of its turns in
/// `source`, in the transaction that copied the events: in a new provider
/// session, seeded from history, since one belongs to one chat only. `remote`
/// names none until then, as for any `fold`. A checkpoint comes along only
/// with a later turn: the last one copied may end where it took in a message.
pub(crate) async fn fork(
    tx: &mut Transaction<'_, Postgres>,
    source: i64,
    fork: i64,
) -> Result<(), Fault> {
    sqlx::query(concat!(
        "WITH mapped AS ( \
             SELECT c.account_id, c.turn_id AS turn, n.cursor AS copy \
             FROM croffle.ai_context_turns c \
             JOIN croffle.event_records t ON t.cursor = c.turn_id AND t.session_id = $1 \
             JOIN croffle.event_records n ON n.session_id = $2 AND n.origin > 0 \
                 AND n.origin = CASE WHEN t.origin > 0 THEN t.origin ELSE t.cursor END \
             WHERE c.session_id = $1 \
         ), forked AS ( \
             INSERT INTO croffle.ai_sessions \
                 (session_id, account_id, remote, pending, last_turn, last_model, last_effort, \
                  last_fast, summary, through_turn) \
             SELECT $2, a.account_id, gen_random_uuid()::text, 'fold', m.last, a.last_model, \
                    a.last_effort, a.last_fast, \
                    CASE WHEN p.copy IS NULL THEN '' ELSE a.summary END, coalesce(p.copy, 0) \
             FROM croffle.ai_sessions a JOIN croffle.sessions s ON s.id = a.session_id \
             JOIN (SELECT account_id, max(copy) AS last FROM mapped GROUP BY account_id) m \
                 ON m.account_id = a.account_id \
             LEFT JOIN mapped p ON p.account_id = a.account_id AND p.turn = a.through_turn \
                 AND p.copy < m.last AND NOT ",
        stale!("s"),
        " WHERE a.session_id = $1 \
         ) \
         INSERT INTO croffle.ai_context_turns (session_id, account_id, turn_id) \
         SELECT $2, account_id, copy FROM mapped",
    ))
    .bind(source)
    .bind(fork)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Hand the winning account to the chat, keeping it held until the ending
/// transaction commits. A failed, cancelled or revoked turn just drops it.
pub(crate) struct Completion {
    pub(super) _hold: Hold,
    pub(super) profile: Profile,
    pub(super) attempt: data::Attempt,
    pub(super) overridden: bool,
    pub(super) remote: String,
    /// `None` after a native compaction during the turn, which may have
    /// dropped what the session had received: the next message brings the
    /// documents, notes and both lists again.
    pub(super) stamp: Option<Vec<i64>>,
    pub(super) reading: Reading,
    pub(super) recovered: bool,
    pub(super) adopted: bool,
}

impl Completion {
    /// In the transaction that locked and checked the live `ai_started`
    /// cursor and stores `assistant`. A prepared switch becomes applied here,
    /// not when a background worker merely prepares it.
    pub(crate) async fn store(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        (device, bot, session): (i64, i64, i64),
        turn: i64,
    ) -> Result<Option<(bool, bool)>, Fault> {
        let reading = self.reading;
        let kind = if reading.compacted {
            Some("native")
        } else if self.recovered {
            Some("recovery")
        } else {
            None
        };
        // A per-message choice stays ephemeral, even though an idle job in
        // this process may still use the effective options of the attempt.
        let (model, effort, fast) = if self.overridden {
            ("", None, false)
        } else {
            (
                self.attempt.model.as_str(),
                self.attempt.effort.as_deref(),
                self.attempt.fast,
            )
        };
        let preferences = sqlx::query_as(concat!(
            "WITH saved AS ( \
                INSERT INTO croffle.ai_sessions AS a \
                    (session_id, account_id, remote, context, last_turn, last_model, last_effort, \
                     last_fast, used_tokens, window_tokens, compact_kind, compact_count, \
                     compact_at, compact_turn, before_tokens, after_tokens) \
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, \
                        CASE WHEN $11::text IS NULL THEN 0 ELSE 1 END, \
                        CASE WHEN $11 IS NOT NULL THEN now() END, \
                        CASE WHEN $11 IS NOT NULL THEN $5::bigint END, $12, \
                        CASE WHEN $11 IS NOT NULL THEN $9::bigint END) \
                ON CONFLICT (workspace_id, session_id, account_id) DO UPDATE SET \
                    remote = EXCLUDED.remote, context = EXCLUDED.context, updated_at = now(), \
                    last_turn = EXCLUDED.last_turn, last_model = EXCLUDED.last_model, \
                    last_effort = EXCLUDED.last_effort, last_fast = EXCLUDED.last_fast, \
                    used_tokens = EXCLUDED.used_tokens, window_tokens = EXCLUDED.window_tokens, \
                    pending = NULL, compact_count = a.compact_count + EXCLUDED.compact_count, \
                    compact_kind = COALESCE(EXCLUDED.compact_kind, a.compact_kind), \
                    compact_at = COALESCE(EXCLUDED.compact_at, a.compact_at), \
                    compact_turn = COALESCE(EXCLUDED.compact_turn, a.compact_turn), \
                    before_tokens = CASE WHEN $11 IS NULL THEN a.before_tokens \
                                         ELSE COALESCE(EXCLUDED.before_tokens, a.used_tokens) END, \
                    after_tokens = CASE WHEN $11 IS NOT NULL THEN EXCLUDED.after_tokens \
                                        WHEN a.compact_count > 0 THEN COALESCE(a.after_tokens, $9) END \
                RETURNING session_id, account_id, last_turn \
             ), associated AS ( \
                INSERT INTO croffle.ai_context_turns (session_id, account_id, turn_id) \
                SELECT session_id, account_id, last_turn FROM saved \
             ) \
             SELECT COALESCE(p.auto_compact, true), COALESCE(p.keep_warm, true) \
             FROM croffle.sessions s \
             LEFT JOIN croffle.chat_context_settings p ON p.bot_id = s.bot_id \
             WHERE ",
            direct_chat!(),
        ))
        .bind(session)
        .bind(self.profile.id)
        .bind(&self.remote)
        .bind(self.stamp.as_deref())
        .bind(turn)
        .bind(model)
        .bind(effort)
        .bind(fast)
        .bind(reading.used)
        .bind(reading.window)
        .bind(kind)
        .bind(reading.before)
        .fetch_optional(&mut **tx)
        .await?;
        if self.adopted {
            append(tx, device, bot, session).await?;
        }
        Ok(preferences)
    }

    /// Never start idle work for an uncommitted reply or a guessed reading.
    pub(crate) async fn committed(
        self,
        ai: &Ai,
        pool: &PgPool,
        (bot, session): (i64, i64),
        turn: i64,
        (auto, keep): (bool, bool),
        fallback: ApprovalMode,
    ) {
        let Some(used) = self.reading.used else {
            return;
        };
        let imminent = auto
            && !self.reading.compacted
            && ai.compaction.schedule(
                ai,
                pool,
                session,
                &self.attempt,
                (turn, used, self.reading.window),
                fallback,
            );
        if keep
            && !imminent
            && let Ok(web) = web::enabled(pool, bot, fallback).await
            && let Ok(painting) = data::painting(pool, bot).await
        {
            let account = self.profile.id;
            ai.prepare_next(
                &self.profile,
                bot,
                session,
                &self.attempt,
                &self.remote,
                (web, painting.native(account).then_some(account)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use tokio::sync::mpsc;

    use super::*;

    #[test]
    fn boundary_forgets_pre_compact_usage_until_an_actual_reading() {
        let meter = Meter::default();
        meter.window(100_000);
        meter.usage(70_000, None);
        meter.usage(82_000, Some(0));
        meter.compacted();
        meter.usage(-1, None);
        meter.compacted();
        let reading = meter.snapshot();
        assert_eq!(reading.before, Some(82_000));
        assert_eq!(reading.used, None);
        assert_eq!(reading.window, Some(100_000));
        meter.usage(3_000, Some(120_000));
        meter.usage(i64::MAX, None);
        assert_eq!(meter.snapshot().used, Some(3_000));
        assert_eq!(meter.snapshot().window, Some(120_000));
    }

    #[test]
    fn a_pending_fork_resumes_and_a_pending_fold_starts_anew() {
        let mut resume = Resume {
            remote: Some("forked".into()),
            pending: Some("fork".into()),
            ..Resume::default()
        };
        assert_eq!(resume.remote(false), Some("forked"));
        assert_eq!(resume.remote(true), None);
        resume.pending = Some("fold".into());
        assert_eq!(resume.remote(false), None);
    }

    #[test]
    fn overflow_is_not_quota_and_never_retries_after_work_or_a_stall() {
        let (tx, _) = mpsc::channel(1);
        let mut turn = Turn::new("question", "", Some("remote"), &tx, super::super::IDLE);
        assert!(!retry(&turn, Fault::Limited));
        turn.meter.overflow();
        assert!(retry(&turn, Fault::Limited));
        assert!(retry(&turn, Fault::Conflict));
        turn.acted.store(true, Ordering::Relaxed);
        assert!(!retry(&turn, Fault::Limited));
        assert!(!retry(&turn, Fault::Conflict));
        turn.acted.store(false, Ordering::Relaxed);
        turn.stalled.store(true, Ordering::Relaxed);
        assert!(!retry(&turn, Fault::Conflict));
        turn.stalled.store(false, Ordering::Relaxed);
        turn.resume = None;
        assert!(!retry(&turn, Fault::Limited));
        assert!(!retry(&turn, Fault::Conflict));
    }
}
