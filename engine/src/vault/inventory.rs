//! Names of live logins, kept so that a form finds one without asking for the
//! whole account again. Only titles, verified usernames, sites and private
//! locators, in this workspace's memory: never a value, a reference or a
//! code, and never on disk or in a log.
//!
//! Each connection has one list for every site and search text, and at most
//! one lookup that fills it. The lookup belongs to no form: it goes on when
//! they stop waiting, and stores what it has after every step. A username
//! belongs to one version of a login, so a new list asks only for the
//! usernames of what changed.
//!
//! A kept name permits nothing. Every use checks the connection's grants
//! again, a login is still compared with its reader before and after its
//! values are read, and nothing is picked without the user from kept names.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use croffle_provider::{Browse, Choice, Listing};
use futures_util::future::BoxFuture;
use tokio::sync::{Semaphore, watch};
use tokio::task::AbortHandle;
use tokio::time::{self, Instant};

use crate::Fault;

/// How long a form waits for names. The lookup goes on after that.
pub(super) const WAIT: Duration = Duration::from_secs(15);
/// Using an older list also asks for a new one in the background.
const FRESH: Duration = Duration::from_secs(300);
/// An older list is not used: a day, so that daily use never starts empty.
const OLDEST: Duration = Duration::from_secs(24 * 60 * 60);
/// One lookup in the background, with all its steps.
const LONGEST: Duration = Duration::from_secs(300);
/// Usernames asked for in one step. Each costs 1Password one request.
const BATCH: usize = 32;
/// Usernames looked up ahead that no form waits for, as long as a list is
/// kept. Small accounts allow a service account 1,000 requests a day.
const SPARE: usize = 300;
/// The first pause after a failed lookup. It doubles up to the longest.
const PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);
/// When to ask again for the username of a login that can't be read.
const UNREADABLE: Duration = Duration::from_secs(30 * 60);
/// So many failed steps in a row are the provider's fault, not a login's. It
/// takes six to get from a full step down to a single login.
const MAX_FAILED: u32 = 8;
/// Lookups at the same time. Forms and values need the other readers.
const MAX_ASKING: usize = 2;
const MAX_CONNECTIONS: usize = 64;

/// Which names a search takes.
#[derive(Clone, Copy)]
pub(crate) enum Names {
    /// A complete answer of the reader itself, asked for now.
    Fresh,
    Kept(Need),
}

#[derive(Clone, Copy)]
pub(crate) struct Need {
    /// The oldest list that may show a match, and that may say there is none.
    found: Instant,
    nothing: Instant,
    /// Wait for every username that may matter, not just for one match.
    complete: bool,
    wait: Duration,
}

fn ago(time: Duration) -> Instant {
    let now = Instant::now();
    now.checked_sub(time).unwrap_or(now)
}

impl Names {
    /// For a search that began at `since`: whatever matches, but only a list
    /// that came later may say that nothing does.
    pub(crate) fn known(since: Instant) -> Self {
        Self::Kept(Need {
            found: ago(OLDEST),
            nothing: since,
            complete: false,
            wait: WAIT,
        })
    }

    /// What an earlier answer to the same search still lacked.
    pub(crate) fn rest(since: Instant) -> Self {
        Self::Kept(Need {
            found: ago(OLDEST),
            nothing: since,
            complete: true,
            wait: WAIT,
        })
    }

    fn within(age: Duration) -> Self {
        Self::Kept(Need {
            found: ago(age),
            nothing: ago(age),
            complete: true,
            wait: WAIT,
        })
    }

    /// The same search again: from a list that comes from now on.
    pub(crate) fn again() -> Self {
        Self::within(Duration::ZERO)
    }

    pub(crate) fn recent() -> Self {
        Self::within(FRESH)
    }

    /// What there is, without waiting.
    pub(crate) fn at_once() -> Self {
        Self::Kept(Need {
            found: ago(OLDEST),
            nothing: ago(OLDEST),
            complete: true,
            wait: Duration::ZERO,
        })
    }
}

/// One revision of a connection in one Vault epoch.
#[derive(Clone, Copy)]
pub(super) struct Connection<'a> {
    pub epoch: i64,
    pub revision: &'a str,
    /// Its reader tells usernames, after the list.
    pub usernames: bool,
}

/// Asks the connection's reader, with every check that this takes.
pub(super) type Ask =
    Arc<dyn Fn(Browse) -> BoxFuture<'static, Result<Listing, Fault>> + Send + Sync>;

/// What a form looks for: logins of its site, or only those of others.
#[derive(PartialEq, Eq)]
pub(super) struct Want {
    pub exact: bool,
    pub origin: String,
    /// Trimmed and in lower case.
    pub query: String,
}

impl Want {
    fn covers(&self, row: &Row) -> bool {
        row.choice.sites.contains(&self.origin) == self.exact
    }
}

pub(super) struct Answer {
    pub choices: Vec<Choice>,
    /// The list is missing, older than needed or not whole.
    pub unavailable: bool,
    /// A login whose username isn't known may be the one looked for.
    pub unnamed: bool,
    /// The rest is still being looked up.
    pub loading: bool,
}

struct Row {
    choice: Choice,
    /// Whether it has a username is settled.
    told: bool,
    /// It could not be read, so ask again only then, and only for itself.
    retry: Option<Instant>,
    /// The reader says that it may match a narrowed search.
    likely: bool,
}

impl Row {
    fn pending(&self, now: Instant) -> bool {
        !self.told && self.retry.is_none_or(|at| now >= at)
    }
}

enum Step {
    List,
    /// Lets the reader narrow a search by what it may not tell.
    Narrow(Arc<Want>),
    Usernames(Vec<String>),
}

impl Step {
    fn browse(&self) -> Browse {
        match self {
            Self::List => Browse::AllLogins,
            Self::Narrow(want) => Browse::OtherLogins {
                origin: want.origin.clone(),
                query: Some(want.query.clone()),
            },
            Self::Usernames(logins) => Browse::Usernames {
                logins: logins.clone(),
            },
        }
    }
}

struct State {
    usernames: bool,
    listed: Option<Instant>,
    partial: bool,
    rows: Vec<Row>,
    /// Forms that wait now, and searches narrowed since the list came.
    wants: Vec<Arc<Want>>,
    narrowed: Vec<Arc<Want>>,
    /// Some form has used it, so its other usernames are worth asking for.
    used: bool,
    spare: usize,
    running: Option<AbortHandle>,
    listing: bool,
    /// Ask for another list, whatever one that is on its way says.
    outdated: bool,
    failures: u32,
    retry: Option<Instant>,
    /// Forgotten: whatever comes now is for nobody.
    gone: bool,
}

impl State {
    fn narrowed(&self, want: &Want) -> bool {
        self.narrowed.iter().any(|other| **other == *want)
    }

    /// A username it lacks may matter to `want`. Once the reader narrowed the
    /// search, only what it left does.
    fn matters(&self, want: &Want, row: &Row) -> bool {
        want.covers(row) && (row.likely || !self.narrowed(want))
    }

    fn work(&self, now: Instant) -> bool {
        self.rows.iter().any(|row| {
            row.pending(now)
                && (self.used && self.spare > 0
                    || self.wants.iter().any(|want| self.matters(want, row)))
        })
    }

    fn next(&mut self, size: usize, now: Instant) -> Option<Step> {
        if self.listed.is_none() || self.outdated {
            self.outdated = false;
            self.listing = true;
            return Some(Step::List);
        }
        let mut chosen: Vec<usize> = Vec::new();
        for want in &self.wants {
            let rows = || {
                let rows = self.rows.iter().enumerate();
                rows.filter(|(_, row)| row.pending(now) && self.matters(want, row))
            };
            let many = !want.exact && !self.narrowed(want) && rows().nth(BATCH).is_some();
            if many && !want.query.is_empty() {
                return Some(Step::Narrow(want.clone()));
            }
            if !many {
                chosen = rows().take(size).map(|(index, _)| index).collect();
            }
            if !chosen.is_empty() {
                break;
            }
        }
        let ahead = chosen.is_empty();
        if ahead && self.used {
            let rows = self.rows.iter().enumerate();
            chosen = rows
                .filter(|(_, row)| row.pending(now))
                .take(size.min(self.spare))
                .map(|(index, _)| index)
                .collect();
        }
        // One that failed before must not take others down with it.
        let failed = |index: &usize| self.rows[*index].retry.is_some();
        let batch = if failed(chosen.first()?) {
            1
        } else {
            chosen.iter().take_while(|index| !failed(index)).count()
        };
        if ahead {
            self.spare -= batch;
        }
        let logins = chosen[..batch].iter();
        Some(Step::Usernames(
            logins
                .map(|index| self.rows[*index].choice.id.clone())
                .collect(),
        ))
    }

    fn list(&mut self, listing: Listing, now: Instant) {
        let mut known: HashMap<_, _> = std::mem::take(&mut self.rows)
            .into_iter()
            .filter(|row| row.told || row.retry.is_some())
            .map(|row| (row.choice.id, (row.choice.username, row.told, row.retry)))
            .collect();
        self.rows = listing
            .entries
            .into_iter()
            .map(|mut choice| {
                let (username, told, retry) =
                    known.remove(&choice.id).unwrap_or((None, false, None));
                if choice.username.is_none() {
                    choice.username = username;
                }
                Row {
                    told: told || !self.usernames || choice.username.is_some(),
                    retry,
                    likely: false,
                    choice,
                }
            })
            .collect();
        self.partial = listing.partial;
        self.narrowed.clear();
        self.listed = Some(now);
    }

    fn name(&mut self, asked: &[String], listing: Listing, now: Instant) {
        let mut found: HashMap<_, _> = listing
            .entries
            .into_iter()
            .map(|choice| (choice.id, choice.username))
            .collect();
        for row in &mut self.rows {
            if let Some(username) = found.remove(&row.choice.id) {
                row.choice.username = username;
                row.told = true;
            } else if asked.contains(&row.choice.id) {
                row.retry = Some(now + UNREADABLE);
            }
        }
    }

    fn narrow(&mut self, want: Arc<Want>, listing: Listing) {
        let mut found: HashMap<_, _> = listing
            .entries
            .into_iter()
            .map(|choice| (choice.id, choice.username))
            .collect();
        for row in &mut self.rows {
            if let Some(username) = found.remove(&row.choice.id) {
                row.likely = true;
                if username.is_some() {
                    row.choice.username = username;
                    row.told = true;
                }
            }
        }
        self.partial |= listing.partial;
        self.narrowed.push(want);
    }

    fn pause(&mut self, now: Instant) {
        let pause = PAUSE.saturating_mul(1 << self.failures.min(10));
        self.failures += 1;
        self.retry = Some(now + pause.min(LONGEST_PAUSE));
    }

    /// Whether `want` needs another list, and whether it needs usernames.
    fn lacks(
        &self,
        want: &Want,
        need: Need,
        matches: &impl Fn(&Choice) -> bool,
        now: Instant,
    ) -> (bool, bool) {
        let covered = || self.rows.iter().filter(|row| want.covers(row));
        let any = covered().any(|row| matches(&row.choice));
        let oldest = if any { need.found } else { need.nothing };
        (
            self.listed.is_none_or(|at| at < oldest),
            covered().any(|row| row.pending(now) && self.matters(want, row)),
        )
    }

    fn answer(
        &self,
        want: &Want,
        (list, usernames): (bool, bool),
        matches: &impl Fn(&Choice) -> bool,
        most: usize,
    ) -> Answer {
        let covered = || self.rows.iter().filter(|row| want.covers(row));
        Answer {
            choices: covered()
                .filter(|row| matches(&row.choice))
                .take(most)
                .map(|row| row.choice.clone())
                .collect(),
            unavailable: self.gone || self.partial || list,
            unnamed: covered()
                .any(|row| !row.told && self.matters(want, row) && !matches(&row.choice)),
            loading: self.running.is_some() && !self.gone && (list || usernames),
        }
    }
}

/// The names of one connection.
struct Kept {
    epoch: i64,
    revision: String,
    state: Mutex<State>,
    changed: watch::Sender<()>,
}

impl Kept {
    fn new(connection: Connection<'_>) -> Self {
        Self {
            epoch: connection.epoch,
            revision: connection.revision.to_owned(),
            state: Mutex::new(State {
                usernames: connection.usernames,
                listed: None,
                partial: false,
                rows: Vec::new(),
                wants: Vec::new(),
                narrowed: Vec::new(),
                used: false,
                spare: SPARE,
                running: None,
                listing: false,
                outdated: false,
                failures: 0,
                retry: None,
                gone: false,
            }),
            changed: watch::Sender::new(()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Step by step, first what forms wait for. Ends without a pause when it
    /// may not ask any longer, which is not the reader's fault.
    async fn load(&self, ask: &Ask, asking: &Semaphore) {
        let (mut size, mut failed) = (BATCH, 0);
        loop {
            let step = self.state().next(size, Instant::now());
            let Some(step) = step else {
                self.state().failures = 0;
                return;
            };
            let Ok(permit) = asking.acquire().await else {
                return;
            };
            let answer = ask(step.browse()).await;
            drop(permit);
            let now = Instant::now();
            let mut state = self.state();
            match (step, answer) {
                (Step::List, Ok(listing)) => {
                    state.listing = false;
                    if !state.outdated {
                        state.list(listing, now);
                    }
                }
                (Step::Usernames(asked), Ok(listing)) => {
                    state.name(&asked, listing, now);
                    (size, failed) = ((size * 2).min(BATCH), 0);
                }
                (Step::Narrow(want), Ok(listing)) => state.narrow(want, listing),
                (Step::Usernames(asked), Err(Fault::Unavailable | Fault::Limited)) => {
                    failed += 1;
                    if failed == MAX_FAILED {
                        state.pause(now);
                        return;
                    }
                    if let [login] = asked.as_slice() {
                        let row = state.rows.iter_mut().find(|row| row.choice.id == *login);
                        if let Some(row) = row {
                            row.retry = Some(now + UNREADABLE);
                        }
                    }
                    size = (asked.len() / 2).max(1);
                }
                (_, Err(Fault::Unavailable | Fault::Limited)) => {
                    state.pause(now);
                    return;
                }
                (_, Err(_)) => return,
            }
            drop(state);
            self.changed.send_replace(());
        }
    }
}

/// Whatever ends a lookup, no form waits for it any longer.
struct Running(Arc<Kept>);

impl Drop for Running {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.running = None;
        state.listing = false;
        drop(state);
        self.0.changed.send_replace(());
    }
}

/// A form that waits, so that the lookup sees to its logins first.
struct Waiting<'a>(&'a Kept, Arc<Want>);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.wants.retain(|want| !Arc::ptr_eq(want, &self.1));
    }
}

/// Taking it out also ends its lookup and the wait of its forms.
struct Entry(Arc<Kept>);

impl Drop for Entry {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.gone = true;
        state.rows.clear();
        let running = state.running.take();
        drop(state);
        if let Some(running) = running {
            running.abort();
        }
        self.0.changed.send_replace(());
    }
}

/// Oldest first.
pub(crate) struct Inventory {
    entries: Mutex<Vec<Entry>>,
    asking: Arc<Semaphore>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            entries: Mutex::default(),
            asking: Arc::new(Semaphore::new(MAX_ASKING)),
        }
    }
}

impl Inventory {
    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kept(&self, connection: Connection<'_>) -> Arc<Kept> {
        let mut entries = self.entries();
        entries.retain(|Entry(kept)| kept.epoch >= connection.epoch);
        let known = entries.iter().find(|Entry(kept)| {
            kept.epoch == connection.epoch && kept.revision == connection.revision
        });
        if let Some(Entry(kept)) = known {
            let mut state = kept.state();
            if state.listed.is_some_and(|at| at.elapsed() > OLDEST) {
                state.listed = None;
                state.rows.clear();
                state.spare = SPARE;
            }
            drop(state);
            return kept.clone();
        }
        if entries.len() == MAX_CONNECTIONS {
            entries.remove(0);
        }
        let kept = Arc::new(Kept::new(connection));
        entries.push(Entry(kept.clone()));
        kept
    }

    fn start(&self, kept: &Arc<Kept>, state: &mut State, ask: Ask) {
        let running = Running(kept.clone());
        let asking = self.asking.clone();
        let lookup = tokio::spawn(async move {
            let kept = &running.0;
            if time::timeout(LONGEST, kept.load(&ask, &asking))
                .await
                .is_err()
            {
                kept.state().pause(Instant::now());
            }
        });
        state.running = Some(lookup.abort_handle());
    }

    /// Up to `most` logins that match `want`. Starts a lookup with `ask` if
    /// something is missing or getting old, or joins the one that runs.
    pub(super) async fn find(
        &self,
        connection: Connection<'_>,
        want: Want,
        need: Need,
        matches: impl Fn(&Choice) -> bool,
        most: usize,
        ask: Ask,
    ) -> Answer {
        let kept = self.kept(connection);
        let mut changed = kept.changed.subscribe();
        let deadline = Instant::now() + need.wait;
        let want = Arc::new(want);
        let _waiting = Waiting(&kept, want.clone());
        let mut ask = Some(ask);
        {
            let mut state = kept.state();
            state.used = true;
            state.wants.push(want.clone());
        }
        loop {
            changed.borrow_and_update();
            {
                let now = Instant::now();
                let mut state = kept.state();
                let lacks = state.lacks(&want, need, &matches, now);
                let old = lacks.0 || state.listed.is_none_or(|at| now - at >= FRESH);
                if state.running.is_some() {
                    // The one that runs brings it, unless its list is past.
                    state.outdated |= old && !state.listing;
                } else if !state.gone
                    && (old || state.work(now))
                    && state.retry.is_none_or(|at| now >= at)
                    && let Some(ask) = ask.take()
                {
                    state.outdated |= old;
                    self.start(&kept, &mut state, ask);
                }
                // Two logins of one site may have the same title, so only a
                // search among others can do with its first matches.
                let enough = !want.exact
                    && !need.complete
                    && state
                        .rows
                        .iter()
                        .any(|row| want.covers(row) && matches(&row.choice));
                if (!lacks.0 && (enough || !lacks.1))
                    || state.gone
                    || state.running.is_none()
                    || now >= deadline
                {
                    return state.answer(&want, lacks, &matches, most);
                }
            }
            let _ = time::timeout_at(deadline, changed.changed()).await;
        }
    }

    /// Looks up the list ahead, unless there is one. That is a single step:
    /// its usernames wait for the first form.
    pub(super) fn warm(&self, connection: Connection<'_>, ask: Ask) {
        let kept = self.kept(connection);
        let mut state = kept.state();
        if state.listed.is_none()
            && state.running.is_none()
            && state.retry.is_none_or(|at| Instant::now() >= at)
        {
            self.start(&kept, &mut state, ask);
        }
    }

    /// The list of a connection is out of date. The usernames it has still
    /// belong to the same versions of its logins.
    pub(super) fn outdate(&self, revision: &str) {
        for Entry(kept) in self.entries().iter() {
            if kept.revision == revision {
                let mut state = kept.state();
                state.listed = None;
                state.outdated = true;
            }
        }
    }

    /// Drops all that was found through one revision of a connection.
    pub(super) fn forget(&self, revision: &str) {
        self.entries()
            .retain(|Entry(kept)| kept.revision != revision);
    }

    pub(super) fn clear(&self) {
        self.entries().clear();
    }
}

#[cfg(test)]
mod tests;
