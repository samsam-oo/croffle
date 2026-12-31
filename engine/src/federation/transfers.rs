//! Files of rooms over a link, for the server that opened it: it asks for one
//! part of one file at a time and takes the answers in the order it asked, so
//! deliveries and signals pass in between. What is wanted, and the state of
//! each file, is in the database (`people/files.rs`); a link that breaks leaves
//! there what it got.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::time::Instant;

use crate::Fault;
use crate::db::PgPool;
use crate::http::AppState;
use crate::people::files::{self, PART, Stop, Wanted};

/// Files fetched at once over all links, each held in memory until it is whole.
static FETCHING: Semaphore = Semaphore::const_new(4);
/// Between two looks for a free place.
const BUSY: Duration = Duration::from_secs(1);
/// Longest wait for one part.
const PART_TIMEOUT: Duration = Duration::from_secs(30);
/// The answer with a whole part, in base64 as JSON.
pub(super) const MAX_REPLY: usize = PART.div_ceil(3) * 4 + 64;

/// Asks for the part of `file` of `room` from byte `at`.
#[derive(Deserialize, Serialize)]
pub(super) struct Fetch {
    room: String,
    file: String,
    at: i64,
}

impl Fetch {
    /// The part for the server `peer`, encoded, if it may have it now.
    pub(super) async fn answer(&self, pool: &PgPool, peer: &str) -> Result<Option<String>, Fault> {
        let part = files::part(pool, peer, &self.room, &self.file, self.at).await?;
        Ok(part.map(|part| STANDARD.encode(part)))
    }
}

struct Active {
    wanted: Wanted,
    until: Instant,
    place: SemaphorePermit<'static>,
}

/// What one link fetches.
pub(super) struct Transfers {
    active: Option<Active>,
    /// When to look for the next file; `None` until something is wanted.
    look: Option<Instant>,
}

impl Transfers {
    pub(super) fn new() -> Self {
        Self {
            active: None,
            look: Some(Instant::now()),
        }
    }

    /// Something may be wanted now.
    pub(super) fn wake(&mut self) {
        self.look = Some(Instant::now());
    }

    /// When [`Self::next`] is due, or an answer overdue.
    pub(super) fn due(&self) -> Option<Instant> {
        match &self.active {
            Some(active) => Some(active.until),
            None => self.look,
        }
    }

    pub(super) fn overdue(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.until <= Instant::now())
    }

    /// The first request for the next file from `peer`, if one is due and none
    /// is under way.
    pub(super) async fn next(&mut self, pool: &PgPool, peer: &str) -> Result<Option<Fetch>, Fault> {
        if self.active.is_some() || self.look.is_none_or(|look| look > Instant::now()) {
            return Ok(None);
        }
        let Ok(place) = FETCHING.try_acquire() else {
            self.look = Some(Instant::now() + BUSY);
            return Ok(None);
        };
        let Some(wanted) = files::claim(pool, peer).await? else {
            self.look = files::next_due(pool, peer)
                .await?
                .map(|seconds| Instant::now() + Duration::from_secs_f64(seconds.max(0.25)));
            return Ok(None);
        };
        Ok(Some(self.ask(wanted, place)))
    }

    fn ask(&mut self, wanted: Wanted, place: SemaphorePermit<'static>) -> Fetch {
        let fetch = Fetch {
            room: wanted.room.clone(),
            file: wanted.name.clone(),
            at: wanted.data.len() as i64,
        };
        self.active = Some(Active {
            wanted,
            until: Instant::now() + PART_TIMEOUT,
            place,
        });
        fetch
    }

    /// Takes the answer to the last request, `None` for a refusal, and returns
    /// the request for the rest of the file. A whole one is checked aside.
    pub(super) async fn take(
        &mut self,
        state: &AppState,
        part: Option<&str>,
    ) -> Result<Option<Fetch>, Fault> {
        let active = self.active.as_mut().ok_or(Fault::Invalid)?;
        let whole = match part {
            Some(part) => {
                let part = STANDARD.decode(part).map_err(|_| Fault::Invalid)?;
                Some(active.wanted.push(&part)?)
            }
            None => None,
        };
        let Active { wanted, place, .. } = self.active.take().ok_or(Fault::Invalid)?;
        match whole {
            Some(false) => return Ok(Some(self.ask(wanted, place))),
            Some(true) => {
                let accounts = state.accounts.clone();
                tokio::spawn(async move {
                    let _place = place;
                    if let Err(fault) = wanted.finish(&accounts).await {
                        tracing::warn!(federation.fault = fault.code(), "a file was not stored");
                    }
                });
            }
            None => wanted.stop(state.accounts.control(), Stop::Absent).await?,
        }
        self.wake();
        Ok(None)
    }

    /// The link is gone.
    pub(super) async fn stop(self, pool: &PgPool) {
        if let Some(Active { wanted, .. }) = self.active
            && let Err(fault) = wanted.stop(pool, Stop::Cut).await
        {
            // It is asked for again from its last stored part.
            tracing::debug!(federation.fault = fault.code(), "part of a file was lost");
        }
    }
}
