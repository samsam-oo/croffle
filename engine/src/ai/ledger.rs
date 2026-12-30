//! What each CLI run used: one `croffle.ai_usage` row per run that was
//! handed its prompt or reported usage (ADR 0314). Every account attempt is
//! a run of its own, and so is its retry with a new session.
//!
//! The adapters keep the [`Bill`] of the running attempt up to date with
//! the calls they see, each at the price of its model, speed and prompt
//! length, and a [`Record`] stores it once the run is over. The CLIs also
//! make calls they do not show, beside the conversation: a summary during a
//! turn, reading and searching the web. Those come from the CLI's own
//! accounts, which the adapters compare with what they saw (`settle` of
//! [`claude`] and [`codex`]); they are parts of their own (`side`). Where
//! that is not possible the row keeps what was seen and is not `complete`.
//!
//! Runs also end by being dropped (a cancelled reply, a review that gives
//! way), so the row is written when the record is dropped, by a task of its
//! own, which also reads what the CLI saved: a reply never waits for it, and
//! a failed insert only leaves a warning. What a CLI did not report stays
//! `NULL`, never zero or a guess.
//!
//! A row and its parts hold counts and names of settings, never text of a
//! message, tool arguments, commands, or output. This is separate from the
//! context reading of [`Meter`], which describes the last call only.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::db::PgPool;

use super::compact::Meter;
use super::data::{Profile, Provider};
use super::{Ai, claude, codex};
use crate::usage::prices;
use crate::{Fault, guard};

pub(super) mod files;
mod parts;

pub(super) use parts::{Part, Parts, Tokens, sum};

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
    /// Making a picture a bot asked for, apart from its own turn.
    Image,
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
            Self::Image => "image",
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

/// A model name from a CLI as prices know it; `None` if it is not one.
pub(super) fn named(name: &str) -> Option<&str> {
    let plain = (1..=MAX_MODEL).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_graphic())
        && guard::check(name).is_ok();
    plain.then(|| prices::canonical(name))
}

/// A call of the conversation, as far as it got.
struct Call {
    model: Option<String>,
    /// `None` as the run asked for.
    fast: Option<bool>,
    tokens: Tokens,
}

#[derive(Default)]
struct Spent {
    sent: bool,
    /// The model the CLI says it runs, and the one it was told to.
    model: Option<String>,
    chosen: String,
    /// Whether the run asked for Fast mode.
    fast: bool,
    calls: i64,
    tools: i64,
    parts: Parts,
    /// Not in `parts` yet.
    call: Option<Call>,
    /// The part of the latest call in `parts`.
    latest: Option<usize>,
    /// Claude's own account of its process, once a `result` ended the run.
    models: Option<claude::Models>,
    /// Codex's file of the thread, and this run's turn in it.
    rollout: Option<codex::Rollout>,
    turn: Option<String>,
}

impl Spent {
    fn settle_call(&mut self) {
        if let Some(call) = self.call.take()
            && !call.tokens.is_empty()
        {
            let fast = call.fast.unwrap_or(self.fast);
            let model = call.model.as_deref().or(self.model.as_deref());
            let model = model.unwrap_or(&self.chosen);
            self.latest = Some(self.parts.call(model, fast, call.tokens));
        }
    }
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
        if named(name).is_some() {
            self.spent().model = Some(name.to_owned());
        }
    }

    /// One more call of the conversation starts; `fast` is `None` where the
    /// CLI does not tell and the run's own setting has to do.
    pub(super) fn call(&self, fast: Option<bool>) {
        let mut spent = self.spent();
        spent.settle_call();
        spent.calls += 1;
        spent.call = Some(Call {
            model: None,
            fast,
            tokens: Tokens::default(),
        });
    }

    /// Replaces the counts of the running call, and its model and speed
    /// where they are known.
    pub(super) fn used(&self, model: Option<&str>, fast: Option<bool>, tokens: Tokens) {
        let mut spent = self.spent();
        let call = spent.call.get_or_insert(Call {
            model: None,
            fast: None,
            tokens,
        });
        call.tokens = tokens;
        call.fast = fast.or(call.fast);
        if let Some(model) = model.and_then(named)
            && call.model.as_deref() != Some(model)
        {
            call.model = Some(model.to_owned());
        }
    }

    /// The running call is over. `more` is what it and those before it used
    /// beyond their own counts, and goes with the latest.
    pub(super) fn settled(&self, more: Tokens) {
        let mut spent = self.spent();
        spent.settle_call();
        if more.is_empty() {
            return;
        }
        if let Some(at) = spent.latest {
            spent.parts.raise(at, more);
        } else {
            spent.call = Some(Call {
                model: None,
                fast: None,
                tokens: more,
            });
            spent.settle_call();
        }
    }

    /// What Claude says its process has used, `None` while it works on.
    pub(super) fn models(&self, models: Option<claude::Models>) {
        self.spent().models = models;
    }

    pub(super) fn rollout(&self, rollout: Option<codex::Rollout>) {
        self.spent().rollout = rollout;
    }

    /// The id of the one turn a Codex run has.
    pub(super) fn turn(&self, id: Option<&str>) {
        self.spent().turn = id.map(str::to_owned);
    }

    /// One more tool call, whatever became of it.
    pub(super) fn tool(&self) {
        self.spent().tools += 1;
    }

    #[cfg(test)]
    pub(super) fn read(&self) -> (i64, Tokens) {
        let spent = self.spent();
        let call = spent.call.as_ref().map(|call| call.tokens);
        let total = spent.parts.total().plus(call.unwrap_or_default());
        (spent.calls, total)
    }

    /// The counts so far, for the tests of the adapters' `settle`.
    #[cfg(test)]
    pub(super) fn take(&self) -> (Parts, Option<claude::Models>) {
        let mut spent = std::mem::take(&mut *self.spent());
        spent.settle_call();
        (spent.parts, spent.models)
    }
}

/// What an adapter needs to settle the counts of a run that is over.
pub(super) struct Over {
    /// The profile directory; `None` if it is not usable.
    pub(super) home: Option<PathBuf>,
    /// The run only shortens a chat's context.
    pub(super) compaction: bool,
    /// The context was shortened, by such a run or during a turn.
    pub(super) compacted: bool,
    pub(super) fast: bool,
}

/// The row of one run, stored when this is dropped.
pub(super) struct Record {
    pool: PgPool,
    origin: Origin,
    account: i64,
    provider: Provider,
    model: String,
    effort: Option<String>,
    fast: bool,
    home: Option<PathBuf>,
    baseline: claude::Baseline,
    meter: Arc<Meter>,
    started: Instant,
    outcome: &'static str,
}

impl Record {
    /// Starts the clock of a run that [`Meter`] measures, before its CLI gets
    /// the prompt. `resume` is the CLI's session it goes on with.
    pub(super) fn start(
        pool: &PgPool,
        origin: Origin,
        (ai, profile): (&Ai, &Profile),
        (model, effort, fast): (&str, Option<&str>, bool),
        resume: Option<&str>,
        meter: &Arc<Meter>,
    ) -> Self {
        let provider = profile.provider;
        let home = ai.profile_dir(&profile.dir).ok();
        let baseline = match provider {
            Provider::Claude => claude::Baseline::note(home.as_deref(), resume),
            Provider::Codex => claude::Baseline::default(),
        };
        // Codex takes Fast mode with a turn's prompt, which this has none of.
        let fast = fast && (provider == Provider::Claude || origin.kind != Kind::Compaction);
        {
            let mut spent = meter.bill.spent();
            spent.fast = fast;
            model.clone_into(&mut spent.chosen);
        }
        Self {
            pool: pool.clone(),
            origin,
            account: profile.id,
            provider,
            model: model.to_owned(),
            effort: effort.map(str::to_owned),
            fast,
            home,
            baseline,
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
        let mut spent = std::mem::take(&mut *self.meter.bill.spent());
        spent.settle_call();
        if !spent.sent && spent.parts.0.is_empty() {
            return;
        }
        // Without a runtime the engine is gone, and nobody can store it.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let ended = Instant::now();
        let reading = self.meter.snapshot();
        let model = match spent.model.take() {
            Some(reported) if self.model.is_empty() => reported,
            _ => std::mem::take(&mut self.model),
        };
        let Origin {
            kind,
            bot,
            session,
            turn,
        } = self.origin;
        let compaction = kind == Kind::Compaction;
        let over = Over {
            home: self.home.take(),
            compaction,
            compacted: compaction || reading.compacted,
            fast: self.fast,
        };
        let baseline = std::mem::take(&mut self.baseline);
        let effort = self.effort.take();
        let pool = self.pool.clone();
        let (started, outcome) = (self.started, self.outcome);
        let (account, provider) = (self.account, self.provider);
        let (calls, tools) = (spent.calls, spent.tools);
        runtime.spawn(async move {
            // The files of a long session take a while to read.
            let settled = tokio::task::spawn_blocking(move || {
                let mut parts = spent.parts;
                let complete = match provider {
                    Provider::Claude => {
                        claude::settle(&mut parts, spent.models, baseline, &over)
                            && outcome != "cancelled"
                    }
                    Provider::Codex => {
                        let turn = spent.turn.as_deref();
                        codex::settle(&mut parts, spent.rollout, turn, &over) && outcome == "ok"
                    }
                };
                (parts, complete)
            });
            let Ok((Parts(mut parts), complete)) = settled.await else {
                tracing::warn!(kind = kind.as_str(), "ai usage not settled");
                return;
            };
            let total = sum(parts.iter());
            let column = |count: fn(&Tokens) -> Option<i64>| -> Vec<Option<i64>> {
                parts.iter().map(|part| count(&part.tokens)).collect()
            };
            let counts = [
                column(|tokens| tokens.input),
                column(|tokens| tokens.cache_write),
                column(|tokens| tokens.cache_write_1h),
                column(|tokens| tokens.cache_read),
                column(|tokens| tokens.output),
                column(|tokens| tokens.reasoning),
            ];
            let flags = |flag: fn(&Part) -> bool| -> Vec<bool> { parts.iter().map(flag).collect() };
            let (side, fast, long) = (flags(|p| p.side), flags(|p| p.fast), flags(|p| p.long));
            let models: Vec<String> = parts
                .iter_mut()
                .map(|part| std::mem::take(&mut part.model))
                .collect();
            // The account may have been removed since; its runs stay without it.
            let mut insert = sqlx::query(
                "WITH run AS ( \
                     INSERT INTO croffle.ai_usage \
                         (started_at, ended_at, kind, outcome, bot_id, session_id, turn_id, \
                          account_id, provider, model, effort, calls, input_tokens, \
                          cache_write_tokens, cache_read_tokens, output_tokens, \
                          reasoning_tokens, context_tokens, window_tokens, tool_calls, complete) \
                     VALUES (now() - make_interval(secs => $1), \
                             now() - make_interval(secs => $2), $3, $4, \
                             COALESCE($5, (SELECT bot_id FROM croffle.session_records \
                                           WHERE id = $6)), \
                             $6, $7, (SELECT id FROM croffle.ai_accounts WHERE id = $8), \
                             $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21) \
                     RETURNING id \
                 ) \
                 INSERT INTO croffle.ai_usage_parts \
                     (run_id, part, side, model, fast, long, input_tokens, cache_write_tokens, \
                      cache_write_1h_tokens, cache_read_tokens, output_tokens, reasoning_tokens) \
                 SELECT run.id, p.nth - 1, p.side, p.model, p.fast, p.long, p.input, p.write, \
                        p.write_1h, p.read, p.output, p.reasoning \
                 FROM run, unnest($22::boolean[], $23::text[], $24::boolean[], $25::boolean[], \
                                  $26::bigint[], $27::bigint[], $28::bigint[], $29::bigint[], \
                                  $30::bigint[], $31::bigint[]) WITH ORDINALITY \
                      AS p (side, model, fast, long, input, write, write_1h, read, output, \
                            reasoning, nth)",
            )
            .bind(started.elapsed().as_secs_f64())
            .bind(ended.elapsed().as_secs_f64())
            .bind(kind.as_str())
            .bind(outcome)
            .bind(bot)
            .bind(session)
            .bind(turn)
            .bind(account)
            .bind(provider.as_str())
            .bind(model)
            .bind(effort)
            .bind((calls > 0).then_some(calls))
            .bind(total.input)
            .bind(total.cache_write)
            .bind(total.cache_read)
            .bind(total.output)
            .bind(total.reasoning)
            .bind(reading.used)
            .bind(reading.window)
            .bind(tools)
            .bind(complete)
            .bind(side)
            .bind(models)
            .bind(fast)
            .bind(long);
            for column in counts {
                insert = insert.bind(column);
            }
            match insert.execute(&pool).await {
                Ok(_) => {
                    crate::rpc::changes::publish(&pool, croffle_proto::v1::RpcMethod::UsageGet)
                }
                Err(error) => tracing::warn!(
                    kind = kind.as_str(),
                    fault = Fault::from(error).code(),
                    "ai usage not recorded"
                ),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_call_counts_as_the_run_was_set_unless_the_cli_says_otherwise() {
        let bill = Bill::default();
        bill.spent().fast = true;
        bill.spent().chosen = "chosen".to_owned();
        let one = Tokens {
            input: Some(1),
            ..Tokens::default()
        };
        bill.call(None);
        bill.used(None, None, one);
        bill.model("reported[1m]");
        bill.call(Some(false));
        bill.used(Some("own-20261230"), None, one);
        bill.settled(one);
        let (Parts(parts), _) = bill.take();
        let split: Vec<_> = parts
            .iter()
            .map(|p| (p.model.as_str(), p.fast, p.tokens.input))
            .collect();
        assert_eq!(
            split,
            [("reported", true, Some(1)), ("own", false, Some(2))]
        );
    }
}
