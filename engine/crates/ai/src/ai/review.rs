//! Reviews: one-shot background runs of a bot's AI ([`Ai::review`]), and
//! the one-shot run that the engine's own helper (module `assist`) shares
//! with them.
//!
//! A review walks the bot's ordered steps like a chat turn, each account
//! with its step's model and the same sign-in checks and fallback, but
//! never with a message's model override, and as a separate
//! provider session: no `croffle` tool and no channel helper, a new
//! ephemeral thread or unsaved session every time (never resumed, never
//! stored), and the prompt sent as given, without SOUL or MEMORY. It gives
//! way to the foreground: while a chat turn holds the bot's session it does
//! not start, and one that starts meanwhile ends it.
//!
//! [`Ai::answer`] is the same isolated run without giving way, for the
//! conversations of managed channels ([`crate::channels`]), and
//! [`Ai::answer_with_context`] supplies stable channel instructions and,
//! optionally, the one tool of module `lookup`.
//!
//! [`Ai::run_people`] is no such run but a turn with every tool, whose
//! prompt, like theirs, says all there is to know.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crate::config::ApprovalMode;
use crate::db::PgPool;
use tokio::sync::mpsc;

use super::data::{self, Attempt, Provider};
use super::ledger::{Kind, Origin, Record};
use super::lookup::{Lookup, Requests};
use super::{
    Ai, AttemptRun, ChannelPrompt, MAX_PROMPT, Piece, Source, Turn, claude, codex, login, steer,
};
use crate::Fault;
use crate::images::Picture;

/// Longest review, when shorter than the attempt limit.
const MAX: Duration = Duration::from_secs(600);
/// Longest review reply, in bytes.
pub const MAX_REPLY: usize = 32 * 1024;
/// How often a running review looks for a foreground turn.
const POLL: Duration = Duration::from_secs(1);

/// Why a one-shot run ([`Ai::one_shot`]) gave no reply.
pub enum Stop {
    /// The account answered, stalled, or ran out of time: nothing else may
    /// be tried.
    Final(Fault),
    /// The account is signed out: its other attempts are pointless.
    SignedOut,
    /// Nothing was produced: another attempt may follow.
    Next(Fault),
}

/// A provider thread of one hidden room chat. Never put it in the bot's
/// ordinary chat resumption or recall tables.
#[derive(serde::Deserialize, serde::Serialize)]
pub struct Continuation {
    pub(super) remote: String,
    pub(super) account: i64,
    pub(super) dir: String,
    pub(super) model: String,
}

/// The turn that [`Ai::run_people`] answers.
pub struct PeopleTurn<'a> {
    pub pool: &'a PgPool,
    pub bot: i64,
    pub session: i64,
    /// Cursor of its `ai_started` event.
    pub turn: i64,
    pub approval_mode: ApprovalMode,
    pub previous: Option<Continuation>,
}

/// What a [`PeopleTurn`] gets of the files of its question besides the prompt.
#[derive(Clone, Default)]
pub struct Attached {
    pub pictures: Arc<[Picture]>,
    /// The block before the prompt; empty without any file.
    pub told: Arc<str>,
}

impl Ai {
    /// [`Ai::answer`], giving way to the foreground: a chat turn of the bot
    /// running at the start or starting meanwhile is [`Fault::Conflict`].
    /// Dropping the future stops the CLI.
    pub async fn review(
        &self,
        pool: &PgPool,
        bot: i64,
        kind: Kind,
        prompt: &str,
    ) -> Result<String, Fault> {
        if foreground(pool, bot).await? {
            return Err(Fault::Conflict);
        }
        tokio::select! {
            reply = self.answer(pool, bot, (kind, None), prompt) => reply,
            fault = yielded(pool, bot) => Err(fault),
        }
    }

    /// Answers `prompt` with the AI of `bot` in a separate one-shot run and
    /// returns the reply text, not yet checked by the guard. A prompt over
    /// [`MAX_PROMPT`] or a reply over [`MAX_REPLY`] is [`Fault::Invalid`];
    /// no usable account is [`Fault::Unauthorized`]. Dropping the future
    /// stops the CLI. The usage records name the run's kind and the chat it
    /// belongs to, if any.
    pub async fn answer(
        &self,
        pool: &PgPool,
        bot: i64,
        (kind, session): (Kind, Option<i64>),
        prompt: &str,
    ) -> Result<String, Fault> {
        self.by_steps(
            pool,
            bot,
            (kind, session),
            ChannelPrompt {
                system: "",
                user: prompt,
            },
            None,
        )
        .await
    }

    /// Runs the `turn` that answers a friend or a shared room, with the
    /// bot's model choices and every tool. Only the caller may retain the
    /// continuation once it checks the answer. A `private` question must not advance
    /// `last_check` in the owner's app. With `live` the text comes as it is
    /// written, and an account that wrote any is the last one tried. The
    /// question came with what is `attached`.
    pub async fn run_people(
        &self,
        turn: PeopleTurn<'_>,
        prompt: &str,
        attached: Attached,
        private: bool,
        live: bool,
        tx: mpsc::Sender<Piece>,
    ) -> Result<Option<Continuation>, Fault> {
        if prompt.len() > MAX_PROMPT {
            return Err(Fault::Invalid);
        }
        let run = AttemptRun {
            bot: turn.bot,
            session: turn.session,
            prompt: if attached.told.is_empty() {
                prompt.into()
            } else {
                format!("{}{prompt}", attached.told).into()
            },
            channel_system: "",
            query: "".into(),
            attempts: data::choices(turn.pool, turn.bot).await?,
            overridden: None,
            source: Source::People {
                private,
                previous: turn.previous,
            },
            live,
            kind: Kind::People,
            stream: steer::Stream {
                tx,
                inbox: None,
                images: attached.pictures,
                reply: Arc::default(),
                files: Arc::default(),
                approvals: turn.approval_mode,
                kind: Kind::People,
                turn: Some(turn.turn),
                compactions: None,
            },
        };
        let completed = self.run_attempts(turn.pool, run).await?;
        Ok(completed
            .filter(|done| !done.reading.compacted)
            .map(|done| Continuation {
                remote: done.remote,
                account: done.profile.id,
                dir: done.profile.dir,
                model: done.attempt.model,
            }))
    }

    /// Answers a split channel prompt in a fresh one-shot run, optionally
    /// with one tool, which asks `requests` for the conversation being
    /// answered as it is now, or for its older messages, whichever they
    /// allow (module `lookup`). Each request is answered
    /// with text already filtered for this reply, or with a failure, of
    /// which the model sees only the code. An account that called the tool
    /// is the last one tried.
    pub async fn answer_with_context(
        &self,
        pool: &PgPool,
        bot: i64,
        about: (Kind, Option<i64>),
        prompt: ChannelPrompt<'_>,
        requests: Option<Requests>,
    ) -> Result<String, Fault> {
        self.by_steps(pool, bot, about, prompt, requests.as_ref())
            .await
    }

    /// The reply of the first of the ordered steps of `bot` that answers
    /// `prompt` in a one-shot run ([`Ai::one_shot`]);
    /// [`Fault::Unauthorized`] without a usable account.
    async fn by_steps(
        &self,
        pool: &PgPool,
        bot: i64,
        (kind, session): (Kind, Option<i64>),
        prompt: ChannelPrompt<'_>,
        requests: Option<&Requests>,
    ) -> Result<String, Fault> {
        let origin = Origin {
            kind,
            bot: Some(bot),
            session,
            turn: None,
        };
        if prompt.system.len() + prompt.user.len() > MAX_PROMPT {
            return Err(Fault::Invalid);
        }
        let limit = self.settings.max.min(MAX);
        let attempts = data::choices(pool, bot).await?;
        let mut last = Fault::Unauthorized;
        let mut signed_out = HashSet::new();
        for attempt in &attempts {
            if signed_out.contains(&attempt.account_id) {
                last = Fault::Unauthorized;
                continue;
            }
            let run = self.one_shot_prompt(pool, attempt, prompt, limit, requests, origin);
            match run.await {
                Ok(reply) => return Ok(reply),
                Err(Stop::Final(fault)) => return Err(fault),
                Err(Stop::SignedOut) => {
                    signed_out.insert(attempt.account_id);
                    last = Fault::Unauthorized;
                }
                Err(Stop::Next(fault)) => last = fault,
            }
        }
        Err(last)
    }

    /// Runs `prompt` once on the account and model of `attempt`, for at
    /// most `limit`, isolated: no tool except the lookup of `requests`, no
    /// channel helper, no context, and no stored provider session. Returns the reply text, at most [`MAX_REPLY`] bytes
    /// ([`Fault::Invalid`] beyond), not yet checked by the guard.
    pub async fn one_shot(
        &self,
        pool: &PgPool,
        attempt: &Attempt,
        prompt: &str,
        limit: Duration,
        requests: Option<&Requests>,
        origin: Origin,
    ) -> Result<String, Stop> {
        self.one_shot_prompt(
            pool,
            attempt,
            ChannelPrompt {
                system: "",
                user: prompt,
            },
            limit,
            requests,
            origin,
        )
        .await
    }

    async fn one_shot_prompt(
        &self,
        pool: &PgPool,
        attempt: &Attempt,
        prompt: ChannelPrompt<'_>,
        limit: Duration,
        requests: Option<&Requests>,
        origin: Origin,
    ) -> Result<String, Stop> {
        let _hold = self.hold(attempt.account_id).await;
        let profile = match data::profile(pool, attempt.account_id).await {
            Ok(profile) => profile,
            // Removed while waiting for the lock.
            Err(Fault::Invalid) => return Err(Stop::Next(Fault::Unauthorized)),
            Err(fault) => return Err(Stop::Next(fault)),
        };
        if self.signing_in(profile.id) {
            return Err(Stop::Next(Fault::Unauthorized));
        }
        match login::signed_in(self, pool, &profile).await {
            Ok(true) => {}
            Ok(false) => return Err(Stop::SignedOut),
            Err(fault) => return Err(Stop::Next(fault)),
        }
        let model = attempt.model.as_str();
        let fast = attempt.fast && self.supports_fast(&profile, model).await;
        let command = self
            .build(&profile, None, Some((model, fast)))
            .map_err(Stop::Next)?;
        let (tx, mut rx) = mpsc::channel(16);
        let mut turn = Turn::new(prompt.user, model, None, &tx, self.settings.idle);
        turn.channel_system = prompt.system;
        turn.effort = attempt.effort.as_deref();
        turn.fast = fast;
        turn.isolated = true;
        if let Some(requests) = requests {
            turn.lookup = Some(Lookup::new(requests));
        }
        let record = Record::start(
            pool,
            origin,
            (self, &profile),
            (model, turn.effort, fast),
            None,
            &turn.meter,
        );
        let run = tokio::time::timeout(limit, async {
            match profile.provider {
                Provider::Codex => codex::run(command, &turn).await,
                Provider::Claude => claude::run(command, &turn).await,
            }
        });
        let mut run = std::pin::pin!(run);
        let mut reply = String::new();
        // Fails only on a reply that is too long, which ends the run.
        let outcome = async {
            let outcome = loop {
                tokio::select! {
                    outcome = &mut run => break outcome,
                    Some(piece) = rx.recv() => add(&mut reply, piece)?,
                }
            };
            while let Ok(piece) = rx.try_recv() {
                add(&mut reply, piece)?;
            }
            Ok(outcome)
        }
        .await;
        record.ended(matches!(outcome, Ok(Ok(Ok(_)))));
        let fault = match outcome.map_err(Stop::Final)? {
            Ok(Ok(_)) => return Ok(reply),
            Ok(Err(fault)) => fault,
            Err(_) => return Err(Stop::Final(Fault::Unavailable)),
        };
        tracing::warn!(
            ai.provider = profile.provider.as_str(),
            ai.account = profile.id,
            ai.step = attempt.step,
            fault = fault.code(),
            "ai one-shot run failed"
        );
        // Nothing is retried once the account answered or stalled.
        if turn.acted() || turn.stalled() {
            return Err(Stop::Final(fault));
        }
        if fault == Fault::Unauthorized
            && let Ok(false) = login::signed_in(self, pool, &profile).await
        {
            return Err(Stop::SignedOut);
        }
        Err(Stop::Next(fault))
    }
}

/// Appends reply text, within [`MAX_REPLY`].
fn add(reply: &mut String, piece: Piece) -> Result<(), Fault> {
    if let Piece::Text(text) = piece {
        if reply.len() + text.len() > MAX_REPLY {
            return Err(Fault::Invalid);
        }
        reply.push_str(&text);
    }
    Ok(())
}

/// Whether a chat turn holds a direct session of `bot`. Group chats and the
/// chats of channel connections do not hold a review back: others talk there
/// at any time, and a review never overwrites a newer change.
async fn foreground(pool: &PgPool, bot: i64) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions WHERE bot_id = $1 AND members = '{}' \
         AND NOT channel_only AND (ai_turn IS NOT NULL OR lease_expires > now()))",
    )
    .bind(bot)
    .fetch_one(pool)
    .await?)
}

/// Returns once a chat turn of `bot` starts: [`Fault::Conflict`], or the
/// fault of a failed check.
async fn yielded(pool: &PgPool, bot: i64) -> Fault {
    loop {
        tokio::time::sleep(POLL).await;
        match foreground(pool, bot).await {
            Ok(false) => {}
            Ok(true) => return Fault::Conflict,
            Err(fault) => return fault,
        }
    }
}
