//! Helper runs: one-shot background runs for the engine's own small jobs,
//! chat titles and Organize ([`Ai::assist`]).
//!
//! They belong to no bot: the engine-wide helper ([`data::helper`]) names
//! the account and model. Each is the isolated run of a review (module
//! `review`): no tool, no channel helper, and no stored provider session.
//!
//! A chosen account runs alone with exactly its model: while it is signed
//! out or after it was removed, helper runs fail and no other account is
//! ever used instead. Automatic takes the first signed-in Codex account
//! whose CLI reports a Luna model, then every signed-in account in ID order
//! with its CLI's default model, moving on only while nothing was produced.
//!
//! At most [`MAX_RUNS`] run at a time; others wait their turn, and waiting
//! counts towards [`DEADLINE`].

use std::sync::Arc;
use std::time::Duration;

use crate::db::PgPool;
use tokio::sync::Semaphore;

use super::data::{self, Attempt, Profile, Provider};
use super::ledger::{Kind, Origin};
use super::review::Stop;
use super::{Ai, MAX_PROMPT};
use crate::{Fault, guard};

/// Longest helper run, waiting for its turn and every account tried
/// included.
pub(crate) const DEADLINE: Duration = Duration::from_secs(80);
/// Most helper runs at a time.
const MAX_RUNS: usize = 3;
/// Part of the ID of every Luna model, between hyphens.
const LUNA: &str = "luna";

/// The helper runs an engine may still start. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Slots(Arc<Semaphore>);

impl Default for Slots {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(MAX_RUNS)))
    }
}

impl Ai {
    /// Answers `prompt` with the engine-wide helper in a separate one-shot
    /// run without tools and returns the reply text, free of
    /// credential-shaped content but otherwise as the model wrote it. A
    /// prompt over [`MAX_PROMPT`] or an oversized or credential-shaped
    /// reply is [`Fault::Invalid`]; no signed-in account, or a chosen one
    /// that is signed out, signing in, or removed, is
    /// [`Fault::Unauthorized`]; no answer within 80 seconds is
    /// [`Fault::Unavailable`]. Dropping the future stops the CLI.
    pub async fn assist(&self, pool: &PgPool, prompt: &str) -> Result<String, Fault> {
        if prompt.len() > MAX_PROMPT {
            return Err(Fault::Invalid);
        }
        let run = async {
            let _slot = self
                .assists
                .0
                .acquire()
                .await
                .map_err(|_| Fault::Unavailable)?;
            self.assisted(pool, prompt).await
        };
        let reply = tokio::time::timeout(DEADLINE, run)
            .await
            .map_err(|_| Fault::Unavailable)??;
        guard::check(&reply)?;
        Ok(reply)
    }

    async fn assisted(&self, pool: &PgPool, prompt: &str) -> Result<String, Fault> {
        let helper = data::helper(pool).await?;
        let attempts = match helper.account_id {
            Some(id) => {
                let profile = data::profile(pool, id).await.map_err(|fault| match fault {
                    // Removed since it was chosen.
                    Fault::Invalid => Fault::Unauthorized,
                    fault => fault,
                })?;
                vec![attempt(&profile, helper.model)]
            }
            None => self.automatic(pool).await?,
        };
        let limit = self.settings.max.min(DEADLINE);
        let origin = Origin {
            kind: Kind::Helper,
            bot: None,
            session: None,
            turn: None,
        };
        let mut last = Fault::Unauthorized;
        for attempt in &attempts {
            let run = self.one_shot(pool, attempt, prompt, limit, None, origin);
            match run.await {
                Ok(reply) => return Ok(reply),
                Err(Stop::Final(fault)) => return Err(fault),
                Err(Stop::SignedOut) => last = Fault::Unauthorized,
                Err(Stop::Next(fault)) => last = fault,
            }
        }
        Err(last)
    }

    /// The accounts and models Automatic tries, in order.
    async fn automatic(&self, pool: &PgPool) -> Result<Vec<Attempt>, Fault> {
        let accounts = data::signed_in(pool).await?;
        let mut attempts = Vec::with_capacity(accounts.len() + 1);
        for account in &accounts {
            if account.provider == Provider::Codex
                && let Some(model) = self.luna(pool, account.id).await
            {
                attempts.push(attempt(account, model));
                break;
            }
        }
        attempts.extend(
            accounts
                .iter()
                .map(|account| attempt(account, String::new())),
        );
        Ok(attempts)
    }

    /// The first Luna model the CLI of `account` reports; `None` as well
    /// when it cannot tell.
    async fn luna(&self, pool: &PgPool, account: i64) -> Option<String> {
        let _hold = self.hold(account).await;
        // Loaded under the hold: it may have been removed meanwhile.
        let profile = data::profile(pool, account).await.ok()?;
        let models = self.models(&profile).await.ok()?;
        models
            .iter()
            .find(|model| is_luna(&model.id))
            .map(|model| model.id.clone())
    }
}

fn attempt(profile: &Profile, model: String) -> Attempt {
    Attempt {
        account_id: profile.id,
        provider: profile.provider,
        model,
        effort: None,
        fast: false,
        step: 0,
    }
}

fn is_luna(model: &str) -> bool {
    model.split('-').any(|part| part == LUNA)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luna_is_a_whole_part_of_the_model_id() {
        for luna in ["gpt-6-luna", "gpt-5.6-luna", "gpt-7-luna-2"] {
            assert!(is_luna(luna), "{luna}");
        }
        for other in ["", "gpt-6-sol", "gpt-6-lunar", "sonnet"] {
            assert!(!is_luna(other), "{other}");
        }
    }
}
