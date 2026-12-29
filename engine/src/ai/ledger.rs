//! What each CLI run used: one `croffle.ai_usage` row per run that was
//! handed its prompt or reported usage (ADR 0314). Every account attempt is
//! a run of its own, and so is its retry with a new session.
//!
//! The adapters keep the [`Bill`] of the running attempt up to date with
//! totals over its calls, and a [`Record`] stores it once the run is over.
//! Runs also end by being dropped (a cancelled reply, a review that gives
//! way), so the row is written when the record is dropped, by a task of its
//! own: a reply never waits for it, and a failed insert only leaves a
//! warning. What a CLI did not report stays `NULL`, never zero or a guess.
//!
//! A row holds counts and names of settings, never text of a message, tool
//! arguments, commands, or output. This is separate from the context reading
//! of [`Meter`], which describes the last call only.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use sqlx::PgPool;

use super::compact::Meter;
use super::data::Provider;
use crate::{Fault, guard};

/// Longest model name taken from a CLI, in bytes.
const MAX_MODEL: usize = 128;

/// What a run was for. Who started it comes before where it ran: an
/// automatic turn in a group is automatic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A message in the app to the chat's own bot.
    Chat,
    /// The same, answered by a member of a group.
    Group,
    /// The same, answered by a bot that is no part of the chat.
    Guest,
    /// A message of a connected app.
    Connected,
    /// A turn started by a schedule.
    Scheduled,
    /// Any other turn nobody's message started: work and messages between
    /// bots, notices, and ended background commands.
    Automatic,
    /// A reply in Discord, Slack, or to a webhook.
    Channel,
    /// A reply or draft for people and shared rooms.
    People,
    /// The idle review that writes memory.
    Capture,
    /// The idle review that drafts skills.
    Learning,
    Dream,
    /// The engine's own small jobs: chat titles and Organize.
    Helper,
    /// Shortening a chat's context between turns.
    Compaction,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Group => "group",
            Self::Guest => "guest",
            Self::Connected => "connected",
            Self::Scheduled => "scheduled",
            Self::Automatic => "automatic",
            Self::Channel => "channel",
            Self::People => "people",
            Self::Capture => "capture",
            Self::Learning => "learning",
            Self::Dream => "dream",
            Self::Helper => "helper",
            Self::Compaction => "compaction",
        }
    }
}

/// Where a run belongs, as far as it does.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Origin {
    pub(crate) kind: Kind,
    /// `None` with a `session` stands for the chat's own bot.
    pub(crate) bot: Option<i64>,
    pub(crate) session: Option<i64>,
    /// Cursor of the turn's `ai_started`.
    pub(crate) turn: Option<i64>,
}

impl Origin {
    /// A run that shortens the context of `session`.
    pub(super) fn compaction(session: i64) -> Self {
        Self {
            kind: Kind::Compaction,
            bot: None,
            session: Some(session),
            turn: None,
        }
    }
}

/// Token counts of one or more calls; `None` was not reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tokens {
    /// Input that was neither read from nor written to the cache.
    pub(super) input: Option<i64>,
    pub(super) cache_write: Option<i64>,
    pub(super) cache_read: Option<i64>,
    /// Output, reasoning included.
    pub(super) output: Option<i64>,
    pub(super) reasoning: Option<i64>,
}

impl Tokens {
    fn with(self, other: Self, join: impl Fn(Option<i64>, Option<i64>) -> Option<i64>) -> Self {
        Self {
            input: join(self.input, other.input),
            cache_write: join(self.cache_write, other.cache_write),
            cache_read: join(self.cache_read, other.cache_read),
            output: join(self.output, other.output),
            reasoning: join(self.reasoning, other.reasoning),
        }
    }

    pub(super) fn plus(self, other: Self) -> Self {
        self.with(other, |a, b| match (a, b) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (a, b) => a.or(b),
        })
    }

    /// The larger of two counts of the same calls, each of which may have
    /// missed some.
    pub(super) fn most(self, other: Self) -> Self {
        self.with(other, Option::max)
    }

    /// The growth of a running total since `earlier`; `None` if it shrank.
    pub(super) fn since(self, earlier: Self) -> Option<Self> {
        let grown = self.with(earlier, |now, then| Some(now? - then.unwrap_or(0)));
        grown.counts().all(|count| count >= 0).then_some(grown)
    }

    /// Whether nothing was counted, reported as such or not.
    pub(super) fn is_empty(self) -> bool {
        self.counts().all(|count| count == 0)
    }

    fn counts(self) -> impl Iterator<Item = i64> {
        [
            self.input,
            self.cache_write,
            self.cache_read,
            self.output,
            self.reasoning,
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Clone, Default)]
struct Spent {
    sent: bool,
    model: Option<String>,
    calls: i64,
    tokens: Tokens,
    tools: i64,
}

/// What one run has used so far.
#[derive(Default)]
pub(super) struct Bill(Mutex<Spent>);

impl Bill {
    fn spent(&self) -> MutexGuard<'_, Spent> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The CLI has the prompt, so the provider may have been called.
    pub(super) fn sent(&self) {
        self.spent().sent = true;
    }

    /// The model the CLI says it runs, for a run that left the choice to it.
    pub(super) fn model(&self, name: &str) {
        if (1..=MAX_MODEL).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_graphic())
            && guard::check(name).is_ok()
        {
            self.spent().model = Some(name.to_owned());
        }
    }

    /// Replaces the totals over all calls of the run.
    pub(super) fn total(&self, calls: i64, tokens: Tokens) {
        let mut spent = self.spent();
        spent.calls = calls;
        spent.tokens = tokens;
    }

    /// One more tool call, whatever became of it.
    pub(super) fn tool(&self) {
        self.spent().tools += 1;
    }

    #[cfg(test)]
    pub(super) fn read(&self) -> (i64, Tokens) {
        let spent = self.spent();
        (spent.calls, spent.tokens)
    }
}

/// The row of one run, stored when this is dropped.
pub(super) struct Record {
    pool: PgPool,
    origin: Origin,
    account: i64,
    provider: Provider,
    model: String,
    effort: Option<String>,
    meter: Arc<Meter>,
    started: Instant,
    outcome: &'static str,
}

impl Record {
    /// Starts the clock of a run that [`Meter`] measures.
    pub(super) fn start(
        pool: &PgPool,
        origin: Origin,
        (account, provider): (i64, Provider),
        (model, effort): (&str, Option<&str>),
        meter: &Arc<Meter>,
    ) -> Self {
        Self {
            pool: pool.clone(),
            origin,
            account,
            provider,
            model: model.to_owned(),
            effort: effort.map(str::to_owned),
            meter: Arc::clone(meter),
            started: Instant::now(),
            outcome: "cancelled",
        }
    }

    /// The run ended by itself or at its own time limit. One that is dropped
    /// without this was cancelled: stopped by a person, newer work, or a
    /// limit on more than this run.
    pub(super) fn ended(mut self, ok: bool) {
        self.outcome = if ok { "ok" } else { "failed" };
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        let spent = self.meter.bill.spent().clone();
        if !spent.sent && spent.tokens.is_empty() {
            return;
        }
        // Without a runtime the engine is gone, and nobody can store it.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let reading = self.meter.snapshot();
        let model = match spent.model {
            Some(reported) if self.model.is_empty() => reported,
            _ => std::mem::take(&mut self.model),
        };
        let Origin {
            kind,
            bot,
            session,
            turn,
        } = self.origin;
        // The account may have been removed since; its runs stay without it.
        let insert = sqlx::query(
            "INSERT INTO croffle.ai_usage \
                 (started_at, ended_at, kind, outcome, bot_id, session_id, turn_id, account_id, \
                  provider, model, effort, calls, input_tokens, cache_write_tokens, \
                  cache_read_tokens, output_tokens, reasoning_tokens, context_tokens, \
                  window_tokens, tool_calls) \
             VALUES (now() - make_interval(secs => $1), now(), $2, $3, \
                     COALESCE($4, (SELECT bot_id FROM croffle.session_records WHERE id = $5)), \
                     $5, $6, (SELECT id FROM croffle.ai_accounts WHERE id = $7), \
                     $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19)",
        )
        .bind(self.started.elapsed().as_secs_f64())
        .bind(kind.as_str())
        .bind(self.outcome)
        .bind(bot)
        .bind(session)
        .bind(turn)
        .bind(self.account)
        .bind(self.provider.as_str())
        .bind(model)
        .bind(self.effort.take())
        .bind((spent.calls > 0).then_some(spent.calls))
        .bind(spent.tokens.input)
        .bind(spent.tokens.cache_write)
        .bind(spent.tokens.cache_read)
        .bind(spent.tokens.output)
        .bind(spent.tokens.reasoning)
        .bind(reading.used)
        .bind(reading.window)
        .bind(spent.tools);
        let pool = self.pool.clone();
        runtime.spawn(async move {
            if let Err(error) = insert.execute(&pool).await {
                tracing::warn!(
                    kind = kind.as_str(),
                    fault = Fault::from(error).code(),
                    "ai usage not recorded"
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(input: i64, output: i64) -> Tokens {
        Tokens {
            input: Some(input),
            output: Some(output),
            ..Tokens::default()
        }
    }

    #[test]
    fn counts_keep_what_was_not_reported_unknown() {
        let cached = Tokens {
            cache_read: Some(7),
            ..Tokens::default()
        };
        let sum = tokens(1, 2).plus(cached).plus(tokens(10, 20));
        assert_eq!(
            sum,
            Tokens {
                cache_read: Some(7),
                ..tokens(11, 22)
            }
        );
        assert_eq!(tokens(5, 1).most(tokens(3, 9)), tokens(5, 9));
        assert_eq!(Tokens::default().most(tokens(3, 9)), tokens(3, 9));
        assert!(Tokens::default().is_empty() && tokens(0, 0).is_empty());
    }

    #[test]
    fn growth_is_unknown_once_a_running_total_shrinks() {
        assert_eq!(tokens(15, 6).since(tokens(10, 6)), Some(tokens(5, 0)));
        assert_eq!(tokens(15, 6).since(Tokens::default()), Some(tokens(15, 6)));
        assert_eq!(tokens(15, 5).since(tokens(10, 6)), None);
    }

    #[test]
    fn a_reported_model_is_a_bounded_name() {
        let bill = Bill::default();
        for bad in ["", "two words", "줄", &*"m".repeat(MAX_MODEL + 1)] {
            bill.model(bad);
            assert_eq!(bill.spent().model, None, "{bad}");
        }
        bill.model("claude-opus-5-5[1m]");
        assert_eq!(bill.spent().model.as_deref(), Some("claude-opus-5-5[1m]"));
    }
}
