//! No transaction stays open while a provider runs. Compare the same
//! successful turn and remote at publication, under the session lock
//! that serializes foreground lease acquisition.

use std::sync::Arc;
use std::time::Duration;

use crate::db::PgPool;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::super::history::{self, Checkpoint};
use crate::Fault;
use crate::ai::data::{self, Attempt, Profile, Provider};
use crate::ai::ledger::{Origin, Record};
use crate::ai::state::Chats;
use crate::ai::{Ai, claude, codex, login, web};
use crate::config::ApprovalMode;

const JOB_LIMIT: Duration = Duration::from_secs(75);
const NATIVE_LIMIT: Duration = Duration::from_secs(35);

pub(super) struct Work {
    ai: Ai,
    pool: PgPool,
    session: i64,
    account: i64,
    /// Mode of a bot without stored approvals.
    fallback: ApprovalMode,
}

#[derive(sqlx::FromRow)]
struct Stored {
    bot_id: i64,
    last_turn: i64,
    remote: String,
    last_model: String,
    last_effort: Option<String>,
    last_fast: bool,
    compact_kind: Option<String>,
    before_tokens: Option<i64>,
    after_tokens: Option<i64>,
    summary: String,
    through_turn: i64,
}

/// Compare the *first* reading after a fold, not a later context that has
/// naturally grown back. Manual requests can always break this circuit.
fn ineffective(kind: Option<&str>, before: Option<i64>, after: Option<i64>) -> bool {
    matches!(kind, Some("fork" | "summary" | "excerpts"))
        && before
            .zip(after)
            .is_some_and(|(before, after)| super::at_least(after, before, 90))
}

enum Publication {
    Native,
    Fork(String),
    Fold(Checkpoint),
}

// A non-null $3 is the explicit request's own lease. Idle work must see
// an idle session and the bot's consent both before spending and at CAS.
// Neither touches a provider session that is `stale!`.
macro_rules! eligible {
    () => {
        concat!(
            "SELECT s.id, s.bot_id, s.rewound FROM croffle.sessions s WHERE ",
            direct_chat!(),
            " AND s.ai_turn IS NULL \
              AND (($3::bigint IS NOT NULL AND s.lease = $3 AND s.lease_expires > now()) \
                OR ($3 IS NULL AND (s.lease IS NULL OR s.lease_expires < now()) \
                    AND NOT EXISTS (SELECT 1 FROM croffle.chat_context_settings p \
                                    WHERE p.bot_id = s.bot_id AND NOT p.auto_compact)))"
        )
    };
}

impl Work {
    pub(super) fn new(
        ai: &Ai,
        pool: &PgPool,
        session: i64,
        account: i64,
        fallback: ApprovalMode,
    ) -> Self {
        Self {
            ai: ai.clone(),
            pool: pool.clone(),
            session,
            account,
            fallback,
        }
    }

    pub(super) async fn manual(
        self,
        chats: Arc<dyn Chats>,
        admitted: oneshot::Sender<Result<(), Fault>>,
    ) -> Result<(), Fault> {
        let lease = match chats.reserve(self.session).await {
            Ok(lease) => lease,
            Err(fault) => {
                let _ = admitted.send(Err(fault));
                return Ok(());
            }
        };
        let token = Some(lease.token());
        let stored = match self
            .load(token, None)
            .await
            .and_then(|row| row.ok_or(Fault::Conflict))
        {
            Ok(stored) => stored,
            Err(fault) => {
                lease.release().await;
                let _ = admitted.send(Err(fault));
                return Ok(());
            }
        };
        let outcome = if admitted.send(Ok(())).is_ok() {
            self.run(stored, token, None).await
        } else {
            Ok(())
        };
        lease.release().await;
        outcome
    }

    pub(super) async fn automatic(self, turn: i64, attempt: Attempt) -> Result<(), Fault> {
        let Some(stored) = self.load(None, Some(turn)).await? else {
            return Ok(());
        };
        if ineffective(
            stored.compact_kind.as_deref(),
            stored.before_tokens,
            stored.after_tokens,
        ) {
            return Ok(());
        }
        self.run(stored, None, Some(attempt)).await
    }

    async fn load(&self, token: Option<i64>, turn: Option<i64>) -> Result<Option<Stored>, Fault> {
        Ok(sqlx::query_as(concat!(
            "WITH eligible AS (",
            eligible!(),
            ") \
             SELECT e.bot_id, last_turn, remote, last_model, last_effort, last_fast, compact_kind, \
                    before_tokens, after_tokens, summary, through_turn \
             FROM croffle.ai_sessions a JOIN eligible e ON e.id = a.session_id \
             WHERE account_id = $2 AND pending IS NULL AND last_turn IS NOT NULL \
               AND compact_turn IS DISTINCT FROM last_turn \
               AND ($4::bigint IS NULL OR (last_turn = $4 AND used_tokens IS NOT NULL)) \
               AND NOT ",
            stale!("e"),
        ))
        .bind(self.session)
        .bind(self.account)
        .bind(token)
        .bind(turn)
        .fetch_optional(&self.pool)
        .await?)
    }

    async fn run(
        &self,
        stored: Stored,
        token: Option<i64>,
        attempt: Option<Attempt>,
    ) -> Result<(), Fault> {
        self.ai.warm.evict(self.account);
        timeout(JOB_LIMIT, async {
            let hold = self.ai.hold(self.account).await;
            let profile = data::profile(&self.pool, self.account).await?;
            if self.ai.signing_in(self.account) {
                return Err(Fault::Conflict);
            }
            let attempt = attempt.unwrap_or(Attempt {
                account_id: self.account,
                provider: profile.provider,
                model: stored.last_model,
                effort: stored.last_effort,
                fast: stored.last_fast,
                step: 0,
            });
            // Include probes in this limit to leave time for the checkpoint.
            if (profile.provider == Provider::Claude || token.is_some())
                && let Ok(Ok(result)) = timeout(
                    NATIVE_LIMIT,
                    self.native(&profile, &attempt, &stored.remote, stored.bot_id),
                )
                .await
            {
                return self
                    .publish(token, stored.last_turn, &stored.remote, result)
                    .await;
            }

            // one_shot obtains its own shared hold. A writer queued in
            // between would deadlock if we kept ours across the call.
            drop(hold);
            let checkpoint = history::checkpoint(
                &self.ai,
                &self.pool,
                self.session,
                &attempt,
                &stored.summary,
                stored.through_turn,
            )
            .await?;
            self.publish(
                token,
                stored.last_turn,
                &stored.remote,
                Publication::Fold(checkpoint),
            )
            .await
        })
        .await
        .map_err(|_| Fault::Unavailable)?
    }

    async fn native(
        &self,
        profile: &Profile,
        attempt: &Attempt,
        remote: &str,
        bot: i64,
    ) -> Result<Publication, Fault> {
        if !login::signed_in(&self.ai, &self.pool, profile).await? {
            return Err(Fault::Unauthorized);
        }
        let model = attempt.model.as_str();
        let effort = attempt.effort.as_deref();
        let fast = attempt.fast && self.ai.supports_fast(profile, model).await;
        let command = self.ai.build(profile, None, Some((model, fast)))?;
        let web = web::enabled(&self.pool, bot, self.fallback).await?;
        let meter = Arc::default();
        let record = Record::start(
            &self.pool,
            Origin::compaction(self.session),
            (&self.ai, profile),
            (model, effort, fast),
            Some(remote),
            &meter,
        );
        let outcome = match profile.provider {
            Provider::Claude => claude::compact(command, remote, model, effort, fast, &meter, web)
                .await
                .map(Publication::Fork),
            Provider::Codex => codex::compact(command, remote, model, effort, fast, &meter)
                .await
                .map(|_| Publication::Native),
        };
        record.ended(outcome.is_ok());
        outcome
    }

    async fn publish(
        &self,
        token: Option<i64>,
        turn: i64,
        remote: &str,
        result: Publication,
    ) -> Result<(), Fault> {
        let (kind, pending, fork, summary, through) = match result {
            Publication::Native => ("native", None, None, None, None),
            Publication::Fork(id) => ("fork", Some("fork"), Some(id), None, None),
            Publication::Fold(checkpoint) => (
                checkpoint.kind,
                Some("fold"),
                None,
                Some(checkpoint.summary),
                Some(checkpoint.through),
            ),
        };
        // Leave updated_at (the ordering of accounts by last app usage)
        // alone. Even a fold retains the old remote until replacement wins.
        // No stamp: the compacted session may lack the documents and lists.
        let mut tx = self.pool.begin().await?;
        let changed = sqlx::query(concat!(
            "WITH eligible AS (",
            eligible!(),
            " FOR UPDATE OF s) \
             UPDATE croffle.ai_sessions a SET \
                 compact_kind = $6, compact_turn = last_turn, compact_at = now(), \
                 compact_count = compact_count + 1, before_tokens = used_tokens, \
                 after_tokens = NULL, used_tokens = NULL, context = NULL, \
                 pending = $7, remote = coalesce($8, remote), \
                 summary = coalesce($9, summary), through_turn = coalesce($10, through_turn) \
             FROM eligible e WHERE a.session_id = e.id AND account_id = $2 \
               AND last_turn = $4 AND remote = $5 AND pending IS NULL \
               AND compact_turn IS DISTINCT FROM last_turn AND NOT ",
            stale!("e"),
        ))
        .bind(self.session)
        .bind(self.account)
        .bind(token)
        .bind(turn)
        .bind(remote)
        .bind(kind)
        .bind(pending)
        .bind(fork)
        .bind(summary)
        .bind(through)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 && token.is_some() {
            return Err(Fault::Conflict);
        }
        if changed.rows_affected() > 0 && kind == "native" {
            let (device, bot): (i64, i64) = sqlx::query_as(
                "SELECT actor_id, bot_id FROM croffle.events \
                 WHERE cursor = $1 AND session_id = $2 AND kind = 'ai_started'",
            )
            .bind(turn)
            .bind(self.session)
            .fetch_one(&mut *tx)
            .await?;
            super::super::append(&mut tx, device, bot, self.session).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_post_fold_reading_must_show_real_savings() {
        for kind in ["fork", "summary", "excerpts"] {
            assert!(ineffective(Some(kind), Some(100_000), Some(90_000)));
            assert!(!ineffective(Some(kind), Some(100_000), Some(89_999)));
            assert!(!ineffective(Some(kind), Some(100_000), None));
        }
        assert!(!ineffective(Some("native"), Some(10_000), Some(12_000)));
    }
}
