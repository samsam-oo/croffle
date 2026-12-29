//! Names of live logins found a short while ago, so that a card finds one
//! without asking the reader again. Only titles, verified usernames and
//! private locators, in this workspace's memory: never a value, a reference
//! or a code, and never on disk or in a log.
//!
//! An entry permits nothing. Every use checks the connection's grants again,
//! and a login is still compared with its reader before and after its values
//! are read, so an outdated name can be shown but never filled.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use croffle_provider::{Browse, Listing};
use tokio::time::Instant;

use crate::Fault;

const KEPT: Duration = Duration::from_secs(300);
const MAX_LISTINGS: usize = 64;

/// How current the names of a search must be.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Names {
    /// Asked for now. The answer is kept for later searches.
    Fresh,
    /// Found a short while ago, or by a lookup that is still running.
    Known,
}

/// One lookup at one revision of a connection, in one Vault epoch.
#[derive(Clone, Copy)]
pub(super) struct Lookup<'a> {
    pub epoch: i64,
    pub revision: &'a str,
    pub browse: &'a Arc<Browse>,
}

struct Found {
    at: Instant,
    listing: Arc<Listing>,
}

impl Found {
    fn current(&self) -> bool {
        self.at.elapsed() < KEPT
    }
}

/// Held by the lookup that fills it, so others for the same wait and share
/// its answer. Dropping that lookup lets the next one ask.
type Slot = Arc<tokio::sync::Mutex<Option<Found>>>;

struct Entry {
    epoch: i64,
    revision: String,
    browse: Arc<Browse>,
    slot: Slot,
}

impl Entry {
    fn is(&self, lookup: Lookup<'_>) -> bool {
        self.epoch == lookup.epoch
            && self.revision == lookup.revision
            && match (self.browse.as_ref(), lookup.browse.as_ref()) {
                (Browse::Logins { origin: a }, Browse::Logins { origin: b }) => a == b,
                (
                    Browse::OtherLogins {
                        origin: a,
                        query: p,
                    },
                    Browse::OtherLogins {
                        origin: b,
                        query: q,
                    },
                ) => a == b && p == q,
                _ => false,
            }
    }

    /// Whether a lookup uses it now or may still want what it holds.
    fn wanted(&self) -> bool {
        Arc::strong_count(&self.slot) > 1
            || self
                .slot
                .try_lock()
                .is_ok_and(|found| found.as_ref().is_some_and(Found::current))
    }
}

/// Oldest first.
#[derive(Default)]
pub(crate) struct Inventory(Mutex<Vec<Entry>>);

impl Inventory {
    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn slot(&self, lookup: Lookup<'_>) -> Slot {
        let mut entries = self.entries();
        entries.retain(Entry::wanted);
        if let Some(entry) = entries.iter().find(|entry| entry.is(lookup)) {
            return entry.slot.clone();
        }
        if entries.len() == MAX_LISTINGS {
            entries.remove(0);
        }
        let slot = Slot::default();
        entries.push(Entry {
            epoch: lookup.epoch,
            revision: lookup.revision.to_owned(),
            browse: lookup.browse.clone(),
            slot: slot.clone(),
        });
        slot
    }

    /// What `ask` finds, or what is known if `names` allow it and it is
    /// `enough` for this search. A failure is never kept. The slot is taken
    /// before asking: an answer that [`Self::forget`] or [`Self::clear`]
    /// overtook is no longer found by anyone.
    pub(super) async fn find(
        &self,
        lookup: Lookup<'_>,
        names: Names,
        enough: impl Fn(&Listing) -> bool,
        ask: impl Future<Output = Result<Listing, Fault>>,
    ) -> Result<Arc<Listing>, Fault> {
        let slot = self.slot(lookup);
        let mut held = match names {
            Names::Fresh => None,
            Names::Known => Some(slot.lock().await),
        };
        if let Some(Some(found)) = held.as_deref()
            && found.current()
            && enough(&found.listing)
        {
            return Ok(found.listing.clone());
        }
        let listing = Arc::new(ask.await?);
        // Never wait to keep it: whoever has the slot brings an answer too.
        if held.is_none() {
            held = slot.try_lock().ok();
        }
        if let Some(found) = held.as_deref_mut() {
            *found = Some(Found {
                at: Instant::now(),
                listing: listing.clone(),
            });
        }
        Ok(listing)
    }

    /// Drops all that was found through one revision of a connection.
    pub(super) fn forget(&self, revision: &str) {
        self.entries().retain(|entry| entry.revision != revision);
    }

    pub(super) fn clear(&self) {
        self.entries().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browse(query: Option<&str>) -> Arc<Browse> {
        Arc::new(Browse::OtherLogins {
            origin: "https://example.com".into(),
            query: query.map(Into::into),
        })
    }

    fn listing() -> Listing {
        Listing { entries: vec![] }
    }

    async fn known(names: &Inventory, epoch: i64, revision: &str, browse: &Arc<Browse>) -> bool {
        let lookup = Lookup {
            epoch,
            revision,
            browse,
        };
        let asked = async { Err(Fault::Unavailable) };
        names
            .find(lookup, Names::Known, |_| true, asked)
            .await
            .is_ok()
    }

    #[tokio::test]
    async fn names_are_found_again_only_for_the_same_lookup_until_forgotten() {
        let names = Inventory::default();
        let all = browse(None);
        let lookup = Lookup {
            epoch: 1,
            revision: "a",
            browse: &all,
        };
        let keep = async |names: &Inventory| {
            names
                .find(lookup, Names::Fresh, |_| true, async { Ok(listing()) })
                .await
                .expect("found");
        };
        assert!(!known(&names, 1, "a", &all).await, "a failure is not kept");
        keep(&names).await;
        assert!(known(&names, 1, "a", &all).await);
        assert!(!known(&names, 2, "a", &all).await);
        assert!(!known(&names, 1, "b", &all).await);
        assert!(!known(&names, 1, "a", &browse(Some("alex"))).await);
        let exact = Arc::new(Browse::Logins {
            origin: "https://example.com".into(),
        });
        assert!(!known(&names, 1, "a", &exact).await);

        // Neither a fresh search nor one that needs more takes what is known.
        let ask = async || Err(Fault::Unavailable);
        for (how, enough) in [(Names::Fresh, true), (Names::Known, false)] {
            assert!(names.find(lookup, how, |_| enough, ask()).await.is_err());
        }
        names.forget("b");
        assert!(known(&names, 1, "a", &all).await);
        names.forget("a");
        assert!(!known(&names, 1, "a", &all).await);
        keep(&names).await;
        names.clear();
        assert!(!known(&names, 1, "a", &all).await);

        keep(&names).await;
        for entry in names.entries().iter() {
            let mut found = entry.slot.try_lock().expect("unused");
            if let Some(found) = found.as_mut() {
                found.at = found.at.checked_sub(KEPT).expect("earlier");
            }
        }
        assert!(!known(&names, 1, "a", &all).await, "expired");
        for index in 0..=MAX_LISTINGS {
            let browse = browse(Some(&index.to_string()));
            let lookup = Lookup {
                browse: &browse,
                ..lookup
            };
            let found = names.find(lookup, Names::Fresh, |_| true, async { Ok(listing()) });
            found.await.expect("found");
        }
        assert_eq!(names.entries().len(), MAX_LISTINGS);
        assert!(!known(&names, 1, "a", &browse(Some("0"))).await);
    }

    #[tokio::test]
    async fn a_second_search_shares_the_running_lookup_or_asks_once_it_is_dropped() {
        let names = Inventory::default();
        let all = browse(None);
        let lookup = Lookup {
            epoch: 1,
            revision: "a",
            browse: &all,
        };
        for forgotten in [false, true] {
            let (answer, waiting) = tokio::sync::oneshot::channel();
            let first = names.find(lookup, Names::Known, |_| true, async {
                waiting.await.map_err(|_| Fault::Unavailable)
            });
            let then = async {
                if forgotten {
                    names.forget("a");
                }
                assert!(answer.send(listing()).is_ok());
            };
            let (first, second, ()) = tokio::join!(first, known(&names, 1, "a", &all), then);
            assert!(first.is_ok() && second);
            // What it found before the item changed is not kept.
            assert_eq!(known(&names, 1, "a", &all).await, !forgotten);
            names.clear();
        }
        let never = names.find(lookup, Names::Known, |_| true, std::future::pending());
        assert!(
            tokio::time::timeout(Duration::from_millis(10), never)
                .await
                .is_err()
        );
        assert!(!known(&names, 1, "a", &all).await, "asked, not stuck");
    }
}
