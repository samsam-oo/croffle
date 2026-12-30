//! Context of a stored direct app turn, scoped to its actual answering
//! account. The CLI's own session is authoritative until it goes away or
//! a checkpoint is ready. Never replay history on an ordinary resume.

use std::borrow::Cow;
use std::sync::{Mutex, PoisonError};

use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::Notify;

use super::ledger::Bill;
use super::{Ai, Hold, Profile, Turn, context, data, web};
use crate::Fault;
use crate::config::ApprovalMode;

/// Same access boundary at admission, publication, foreground resume and
/// recall of other chats.
/// `s` is the session row, `$1` the requested chat. `direct` is the same for
/// the session row `$chat`, archived or not.
macro_rules! private_chat {
    () => {
        concat!("s.id = $1 AND ", private_chat!(scope))
    };
    (scope) => {
        concat!(
            private_chat!(direct "s"),
            " AND NOT s.archived AND NOT EXISTS (\
                 SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id)"
        )
    };
    // A group of the user's own bots with `$bot` in it, where that bot may do
    // what it may in its direct chats. A guest is no member.
    (group $bot:literal) => {
        concat!(
            "s.members <> '{}' AND ",
            $bot,
            " = ANY (s.members) AND NOT s.channel_only AND NOT s.connected_app \
             AND NOT s.archived AND NOT EXISTS (\
                 SELECT 1 FROM croffle.archived_chat_folders f WHERE f.id = s.folder_id) \
             AND NOT EXISTS (\
                 SELECT 1 FROM croffle.connect_grants g WHERE g.session_id = s.id)"
        )
    };
    // Either: `$bot`'s own direct chat, or a group it belongs to.
    (member $bot:literal) => {
        concat!(
            "(",
            private_chat!(scope),
            " AND s.bot_id = ",
            $bot,
            " OR ",
            private_chat!(group $bot),
            ")"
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
        concat!(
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
               AND a.kind IN ('import_user', 'import_assistant') AND ",
            private_chat!(scope)
        )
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
}

fn tokens(value: i64) -> Option<i64> {
    (1..=i64::from(i32::MAX)).contains(&value).then_some(value)
}

impl Meter {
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

/// An automatic turn or a standalone caller must neither consume a
/// pending continuation nor advance the provider session it belongs to.
#[derive(Default, sqlx::FromRow)]
pub(super) struct Resume {
    remote: Option<String>,
    context: Option<Vec<i64>>,
    pending: Option<String>,
    /// The bot's own direct chat, whose app turns go on in this session.
    pub(super) private: bool,
    /// An app turn there.
    #[sqlx(skip)]
    pub(super) app: bool,
    pub(super) keep_warm: bool,
    recall: bool,
}

impl Resume {
    pub(super) async fn load(
        pool: &PgPool,
        bot: i64,
        session: i64,
        account: i64,
        app_chat: bool,
    ) -> Result<Self, Fault> {
        let mut resume: Self = sqlx::query_as(concat!(
            "SELECT a.remote, a.context, a.pending, COALESCE(p.keep_warm, true) AS keep_warm, \
                    COALESCE(p.recall, true) AS recall, \
                    s.bot_id = $3 AND s.ai_turn IS NOT NULL AND ",
            private_chat!(scope),
            " AS private \
             FROM croffle.sessions s \
             LEFT JOIN croffle.ai_sessions a ON a.session_id = s.id AND a.account_id = $2 \
             LEFT JOIN croffle.chat_context_settings p ON p.bot_id = s.bot_id \
             WHERE s.id = $1",
        ))
        .bind(session)
        .bind(account)
        .bind(bot)
        .fetch_one(pool)
        .await?;
        resume.app = app_chat && resume.private;
        Ok(resume)
    }

    pub(super) fn detached(&self) -> bool {
        !self.app && self.pending.is_some()
    }

    /// Whether a compacted session waits for the user's next message, so that
    /// no other turn has been part of it since.
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn remote(&self, recovering: bool) -> Option<&str> {
        if recovering || self.detached() || self.pending.as_deref() == Some("fold") {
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
    ) -> Result<Cow<'a, str>, Fault> {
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
        let budget = REPLAY_BYTES.saturating_sub(input.len());
        if !self.app || budget == 0 {
            return Ok(context.prompt(input, received));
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
        let recalled = if self.recall {
            query.block(budget.saturating_sub(continuation.len()))
        } else {
            String::new()
        };
        if recalled.is_empty() && continuation.is_empty() {
            return Ok(context.prompt(input, received));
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
        Ok(Cow::Owned(text))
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

    /// A retry always starts cold, so it has no `turn.resume` of its own.
    /// A rate limit is not context overflow. Nothing, including a dispatched
    /// steering message or a timeout, may already have acted.
    pub(super) fn retry(&self, turn: &Turn<'_>, fault: Fault) -> bool {
        turn.resume.is_some()
            && !turn.acted()
            && !turn.stalled()
            && (fault == Fault::Conflict
                || (self.app && fault == Fault::Limited && turn.meter.snapshot().overflow))
    }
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
}

impl Completion {
    /// In the transaction that locked and checked the live `ai_started`
    /// cursor and stores `assistant`. No event is needed for the checkpoint.
    pub(crate) async fn store(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        session: i64,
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
        Ok(sqlx::query_as(concat!(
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
                ON CONFLICT (session_id, account_id) DO UPDATE SET \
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
            private_chat!(),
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
        .await?)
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
        {
            ai.prepare_next(
                &self.profile,
                bot,
                session,
                &self.attempt,
                &self.remote,
                web,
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
    fn pending_fork_and_fold_only_continue_in_a_private_app_turn() {
        let mut resume = Resume {
            remote: Some("forked".into()),
            pending: Some("fork".into()),
            ..Resume::default()
        };
        assert!(resume.detached());
        assert_eq!(resume.remote(false), None);
        resume.app = true;
        assert_eq!(resume.remote(false), Some("forked"));
        assert_eq!(resume.remote(true), None);
        resume.pending = Some("fold".into());
        assert!(!resume.detached());
        assert_eq!(resume.remote(false), None);
    }

    #[test]
    fn overflow_is_not_quota_and_never_retries_after_work_or_a_stall() {
        let (tx, _) = mpsc::channel(1);
        let mut turn = Turn::new("question", "", Some("remote"), &tx, super::super::IDLE);
        let app = Resume {
            app: true,
            ..Resume::default()
        };
        assert!(!app.retry(&turn, Fault::Limited));
        turn.meter.overflow();
        assert!(!Resume::default().retry(&turn, Fault::Limited));
        assert!(app.retry(&turn, Fault::Limited));
        assert!(app.retry(&turn, Fault::Conflict));
        turn.acted.store(true, Ordering::Relaxed);
        assert!(!app.retry(&turn, Fault::Limited));
        assert!(!app.retry(&turn, Fault::Conflict));
        turn.acted.store(false, Ordering::Relaxed);
        turn.stalled.store(true, Ordering::Relaxed);
        assert!(!app.retry(&turn, Fault::Conflict));
        turn.stalled.store(false, Ordering::Relaxed);
        turn.resume = None;
        assert!(!app.retry(&turn, Fault::Limited));
        assert!(!app.retry(&turn, Fault::Conflict));
    }
}
