//! The node that this app sets up and runs on the computer it is on.
//!
//! The node is the bundled `croffle-node`, a [`child`] process that offers
//! the scopes that the user allows, with the home [`folder`] for files. The
//! [`engine`] links it to this device; its key, folder, and scopes stay here,
//! in a [`record`] of the system's credential store. A node set up by hand is
//! never read, changed, started, or stopped.
//!
//! Only the user at this computer turns the node on, and only what a
//! [`Snapshot`] has shown. [`Manager::start`], [`Manager::apply`], and
//! [`Manager::cancel`] refuse when the engine, the device, or its node has
//! changed since. An edit keeps the node on or off and needs a new process
//! only for a new local scope limit. Resuming never changes the grant or the
//! scopes allowed here, and refuses when those, the bots, or the home folder
//! are not the ones shown. Only what both sides allow can be used.
//!
//! A node that was turned on starts again with the app, see
//! [`Manager::resume_on_launch`], until [`Manager::stop_by_user`]. That needs
//! the same engine, device, node, and home folder, and offers the scopes
//! allowed here last. As for a node that kept running, the grant is whatever
//! the engine has by then.
//!
//! A first setup suggests every scope and every bot; what was allowed before
//! is never widened to that. The folder is always the home folder and cannot
//! be chosen. Where the last setup shared another one, or the home folder has
//! changed since, nothing starts before the user allowed it again. No path
//! leaves this module but to the node and the credential store.
//!
//! A setup counts as done once its record is stored. Before that, a node that
//! the engine already has is an orphan: the next setup replaces it, or
//! cancelling removes it, each only after the user saw that it exists.
//!
//! Errors are fixed codes without any detail.

mod child;
mod engine;
mod folder;
mod record;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::{Mutex, OwnedMutexGuard, watch};
use zeroize::Zeroizing;

use crate::keystore::KeyError;
use crate::shell::Session;
use crate::{FORBIDDEN, INVALID, UNAVAILABLE};
use child::{Child, Report};
#[cfg(any(target_os = "macos", all(unix, test)))]
pub(crate) use child::{Driver, DriverStep};
pub(crate) use engine::Bot;
use engine::{ALL, Engine, Grant, Link};
use record::Record;

/// This app has no device key, or the engine no longer accepts it.
const UNPAIRED: &str = "unpaired";
/// The home folder is missing, or must not be shared.
const FOLDER: &str = "folder";
/// The engine is too old, or this app or system has no node to run.
const UNSUPPORTED: &str = "unsupported";
/// The engine has a node of this device whose setup was not completed.
const ORPHAN: &str = "orphan";
/// The engine refuses because of too many requests.
const LIMITED: &str = "limited";
/// The system's credential store failed.
const STORE: &str = "store";
/// The engine no longer has the node.
const REMOVED: &str = "removed";
/// The start was ended, as by [`Manager::stop`].
const STOPPED: &str = "stopped";

/// The engine's limit for the bots of one grant.
const MAX_BOTS: usize = 128;

/// What the user sees about the node, and thereby agrees to. It is written out
/// for the engine's page, so no path and no secret may be; what comes back
/// from there is never taken for one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Snapshot {
    /// The engine that the node is for.
    pub origin: String,
    /// See [`Phase`].
    pub state: String,
    /// This app can edit access without turning the node on.
    pub can_apply: bool,
    /// Whether the home folder can be shared now. Without it nothing starts.
    pub home_available: bool,
    /// Whether the last completed setup shared another folder than what is the
    /// home folder now. Only a [`Setup`] can start the node then. Not known,
    /// and `false`, while a home folder shared before is not available.
    pub needs_review: bool,
    /// Every bot of the engine.
    pub bots: Vec<Bot>,
    /// The bots that may use the node, `None` for every bot, also later ones.
    /// Empty while the engine grants nothing. Before any setup, `None`.
    pub bot_ids: Option<Vec<i64>>,
    /// The scopes that are allowed here: those of the last completed setup,
    /// also once the engine no longer has its node; before any, every scope.
    pub scopes: u32,
    /// The scopes that the engine grants the node, 0 without one.
    pub granted_scopes: u32,
    /// The scopes that can be used now, `None` while that is not known or the
    /// node is not running.
    pub effective_scopes: Option<u32>,
    pub node_id: Option<i64>,
    /// Why the state is `error`: `folder`, `unsupported`, or `unavailable`
    /// when the node ended for another reason.
    pub problem: Option<&'static str>,
    /// The path of the home folder without links, if it can be shared.
    #[serde(skip)]
    home: Option<String>,
    #[serde(skip)]
    device_id: i64,
    /// An edit is for this run only, even across a stop and another start.
    #[serde(skip)]
    revision: (u64, u64),
    #[serde(skip)]
    running: bool,
    /// The saved choice, absent without a completed setup for this node.
    #[serde(skip)]
    resume: Option<bool>,
}

/// What an access change means for the node on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Apply {
    /// Keep both scope limits, even when they differ.
    Bots,
    /// Only the engine's limit changes; it may close the link.
    Reconnect,
    /// Replace the running child to offer a different set of scopes.
    Restart,
    /// Change the permissions of a node that is not running.
    Save,
}

impl Snapshot {
    /// Only a completed setup on this device can be started from the tray.
    /// Anything else needs the controls in Settings, not a wider permission.
    #[cfg(any(windows, test))]
    pub(crate) fn can_start(&self) -> bool {
        self.resume.is_some() && !self.running && self.home_available && !self.needs_review
    }

    /// What to ask about for a [`Setup::checked`] edit. The editor starts
    /// with the intersection, not either side's limit on its own.
    pub(crate) fn application(&self, setup: &Setup) -> Result<Apply, &'static str> {
        if self.resume.is_none() || self.needs_review {
            return Err(FORBIDDEN);
        }
        if !self.home_available {
            return Err(FOLDER);
        }
        if setup
            .bot_ids
            .iter()
            .flatten()
            .any(|id| !self.bots.iter().any(|bot| bot.id == *id))
        {
            return Err(INVALID);
        }
        if setup.scopes == self.scopes & self.granted_scopes {
            if setup.bot_ids == self.bot_ids {
                return Err(INVALID);
            }
            Ok(Apply::Bots)
        } else if !self.running {
            Ok(Apply::Save)
        } else if setup.scopes == self.scopes {
            Ok(Apply::Reconnect)
        } else {
            Ok(Apply::Restart)
        }
    }

    fn same_access(&self, record: &Record, grant: Option<Grant>) -> bool {
        self.scopes == record.scopes
            && self.granted_scopes == granted(grant.as_ref())
            && self.bot_ids == allowed(grant)
    }
}

/// What the user chooses at setup or when changing access.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Setup {
    /// At least one of [`ALL`]. See [`Snapshot::application`] for edits.
    pub scopes: u32,
    /// `None` for every bot, also later ones. Must be written out.
    #[serde(deserialize_with = "present")]
    pub bot_ids: Option<Vec<i64>>,
}

/// Unlike serde's default for an `Option`, refuses a missing field.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// The state of the node on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    /// Not set up at this engine.
    #[default]
    Off,
    /// Set up, not running.
    Stopped,
    /// Starting, or without a link to the engine.
    Connecting,
    Ready,
    /// Ready, with a task in progress.
    Busy,
    /// Linked, but the engine grants nothing.
    Waiting,
    /// Linked, but the engine grants only what is not allowed here.
    Denied,
    /// Ended by itself, or could not start.
    Error,
    /// The engine no longer has it.
    Removed,
    /// Its setup was not completed.
    Orphan,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Stopped => "stopped",
            Self::Connecting => "connecting",
            Self::Ready => "ready",
            Self::Busy => "busy",
            Self::Waiting => "waiting",
            Self::Denied => "denied",
            Self::Error => "error",
            Self::Removed => "removed",
            Self::Orphan => "orphan",
        }
    }

    /// Whether the node is starting or running.
    fn live(self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::Ready | Self::Busy | Self::Waiting | Self::Denied
        )
    }
}

#[derive(Default)]
struct State {
    /// Counts the calls that end whatever is starting or running.
    stops: u64,
    /// Counts the child processes, and the ends that a start gives them.
    run: u64,
    /// Whether a child is running and was not told to end.
    child: bool,
    phase: Phase,
    /// The phase once nothing is starting or running anymore.
    rest: Phase,
    problem: Option<&'static str>,
}

impl State {
    /// Notes that a setup is stored, which is all that is known without the
    /// engine.
    fn stored(&mut self) {
        if self.phase == Phase::Off {
            self.settle(Phase::Stopped);
        }
    }

    /// `snapshot` with the state of now.
    fn show(&self, snapshot: Snapshot) -> Snapshot {
        Snapshot {
            state: self.phase.as_str().to_owned(),
            running: self.phase.live(),
            problem: self.problem,
            effective_scopes: snapshot.effective_scopes.filter(|_| self.phase.live()),
            ..snapshot
        }
    }

    fn same_run(&self, shown: &Snapshot) -> bool {
        shown.revision == (self.stops, self.run) && shown.running == self.child
    }

    /// Takes `rest` over from the engine, unless something is running. An
    /// error stays until the next start.
    fn settle(&mut self, rest: Phase) {
        if self.phase.live() {
            return;
        }
        self.rest = rest;
        if self.phase != Phase::Error || rest != Phase::Stopped {
            self.phase = rest;
            self.problem = None;
        }
    }
}

struct Shared {
    state: watch::Sender<State>,
    /// The phase of `state`, which changes less often.
    phase: watch::Sender<&'static str>,
}

impl Shared {
    fn update(&self, change: impl FnOnce(&mut State)) {
        self.state.send_modify(|state| {
            change(state);
            let phase = state.phase.as_str();
            self.phase.send_if_modified(|shown| {
                let changed = *shown != phase;
                *shown = phase;
                changed
            });
        });
    }

    /// Applies `change` unless there was a stop since `stops`; returns
    /// whether it did.
    fn during(&self, stops: u64, change: impl FnOnce(&mut State)) -> bool {
        let mut current = false;
        self.update(|state| {
            current = state.stops == stops;
            if current {
                change(state);
            }
        });
        current
    }

    /// Applies `change` while the child `run` is the current one.
    fn running(&self, stops: u64, run: u64, change: impl FnOnce(&mut State)) {
        self.during(stops, |state| {
            if state.run == run {
                change(state);
            }
        });
    }

    fn stops(&self) -> u64 {
        self.state.borrow().stops
    }

    /// Waits for a stop after `stops`.
    async fn stopped(&self, stops: u64) {
        let mut state = self.state.subscribe();
        let _ = state.wait_for(|state| state.stops != stops).await;
    }

    /// Waits until the child `run` has to end.
    async fn superseded(&self, stops: u64, run: u64) {
        let mut state = self.state.subscribe();
        let _ = state
            .wait_for(|state| state.stops != stops || state.run != run)
            .await;
    }
}

/// What to start or edit.
enum Order<'a> {
    /// The node as the user had it on last.
    Resume,
    /// The node as it is, which the user saw.
    Start(&'a Snapshot),
    /// What the user saw, set up or changed first.
    Setup(&'a Snapshot, Setup),
    /// Edit a completed setup without turning the node on or off.
    Apply(&'a Snapshot, Setup, Apply),
}

impl<'a> Order<'a> {
    fn shown(&self) -> Option<&'a Snapshot> {
        match self {
            Self::Resume => None,
            Self::Start(shown) | Self::Setup(shown, _) | Self::Apply(shown, ..) => Some(*shown),
        }
    }
}

/// Sets up, runs, and stops the node. Kept as managed state.
///
/// The node does not depend on the page, so it goes on when the page's
/// process crashes. Whoever leaves an engine or changes the device key must
/// call [`Manager::reset`].
pub(crate) struct Manager {
    home: Option<PathBuf>,
    /// The bundled node.
    program: Option<PathBuf>,
    /// Held by the one start, edit, cancellation, or removal in progress.
    work: Mutex<()>,
    /// Each receiver represents an outstanding "Stop node" save, including
    /// one whose task the tray has not yet had a chance to schedule.
    saving_off: watch::Sender<()>,
    /// Held while a child process exists, so that there is never a second.
    process: Arc<Mutex<()>>,
    /// Held while Cua Driver is looked at, one at a time.
    #[cfg(any(target_os = "macos", all(unix, test)))]
    driver: Mutex<()>,
    shared: Arc<Shared>,
}

impl Default for Manager {
    fn default() -> Self {
        Self::new(std::env::home_dir(), child::bundled())
    }
}

impl Manager {
    fn new(home: Option<PathBuf>, program: Option<PathBuf>) -> Self {
        Self {
            home: home.filter(|home| home.is_absolute()),
            program,
            work: Mutex::default(),
            saving_off: watch::Sender::new(()),
            process: Arc::default(),
            #[cfg(any(target_os = "macos", all(unix, test)))]
            driver: Mutex::default(),
            shared: Arc::new(Shared {
                state: watch::Sender::default(),
                phase: watch::Sender::new(Phase::Off.as_str()),
            }),
        }
    }

    /// The state of the node. Needs no network.
    pub(crate) fn status(&self) -> &'static str {
        *self.shared.phase.borrow()
    }

    /// Follows [`Manager::status`].
    pub(crate) fn phases(&self) -> watch::Receiver<&'static str> {
        self.shared.phase.subscribe()
    }

    /// Has the bundled node look at Cua Driver, or open it for the user to
    /// allow its permissions. Whatever keeps the node from answering makes it
    /// [`Driver::Unknown`]. Needs no engine, and leaves a running node alone.
    #[cfg(any(target_os = "macos", all(unix, test)))]
    pub(crate) async fn driver(&self, step: DriverStep) -> Driver {
        let _turn = self.driver.lock().await;
        match &self.program {
            Some(program) => child::driver(program, step).await,
            None => Driver::Unknown,
        }
    }

    /// Asks the engine and the credential store.
    pub(crate) async fn snapshot(&self, session: &Session) -> Result<Snapshot, &'static str> {
        tokio::select! {
            biased;
            () = session.closed() => Err(FORBIDDEN),
            result = self.look(session) => result,
        }
    }

    async fn look(&self, session: &Session) -> Result<Snapshot, &'static str> {
        let (stops, run) = {
            let state = self.shared.state.borrow();
            (state.stops, state.run)
        };
        let origin = session.engine().origin.as_str();
        let key = device_key(session).await.inspect_err(|code| {
            if *code == UNPAIRED {
                self.shared
                    .running(stops, run, |state| state.settle(Phase::Off));
            }
        })?;
        let stored = load(origin).await?;
        if stored.is_some() {
            self.shared.running(stops, run, State::stored);
        }
        let engine = Engine::new(&session.engine().origin, key)?;
        let link = engine.link().await?;
        let saved = stored
            .as_ref()
            .filter(|record| record.device_id == link.device_id)
            .map(|record| (record.home.then(|| record.root.clone()), record.scopes));
        let (rest, record) = judge(link, stored);
        let node = record.as_ref().map(|record| record.node_id);
        let grant = async {
            match node {
                Some(node) => engine.grant_of(node).await,
                None => Ok(None),
            }
        };
        let home = async { Ok::<_, &'static str>(self.usable_home().await.ok()) };
        let (bots, grant, home) = tokio::try_join!(engine.bots(), grant, home)?;
        let granted_scopes = granted(grant.as_ref());
        let effective_scopes = grant.as_ref().and_then(Grant::effective);
        let (needs_review, scopes, bot_ids) = match saved {
            Some((shared, scopes)) => {
                let changed = shared.is_none() || home.is_some() && shared != home;
                (changed, scopes, allowed(grant))
            }
            None => (false, ALL, None),
        };
        let snapshot = Snapshot {
            origin: origin.to_owned(),
            state: String::new(),
            can_apply: true,
            home_available: home.is_some(),
            needs_review,
            bots,
            bot_ids,
            scopes,
            granted_scopes,
            effective_scopes,
            node_id: link.node_id,
            problem: None,
            home,
            device_id: link.device_id,
            revision: (stops, run),
            running: false,
            resume: record.as_ref().map(|record| record.resume),
        };
        // Outdated when something was started or stopped meanwhile.
        self.shared.running(stops, run, |state| state.settle(rest));
        Ok(self.shared.state.borrow().show(snapshot))
    }

    /// Runs [`folder::usable_home`].
    async fn usable_home(&self) -> Result<String, &'static str> {
        let home = self.home.clone().ok_or(FOLDER)?;
        let program = self.program.clone().ok_or(UNSUPPORTED)?;
        blocking(move || folder::usable_home(&home, &program)).await
    }

    /// The home folder, if it is still the one that `shown` was about.
    async fn shown_home(&self, shown: &Snapshot) -> Result<String, &'static str> {
        let home = self.usable_home().await?;
        if shown.home.as_ref() == Some(&home) {
            Ok(home)
        } else {
            Err(FORBIDDEN)
        }
    }

    /// Starts the node that `shown` describes, or with `setup` sets it up or
    /// changes it first. Success means only that the node was launched, and
    /// will be with the app from now on; the status tells how it goes on.
    /// Without `setup` a running node stays as it is.
    pub(crate) async fn start(
        &self,
        session: &Session,
        shown: &Snapshot,
        setup: Option<Setup>,
    ) -> Result<(), &'static str> {
        let stops = self.shared.stops();
        let order = match setup {
            Some(setup) => Order::Setup(shown, setup.checked()?),
            None => Order::Start(shown),
        };
        self.request(session, order, stops).await
    }

    /// A tray click gets its own fresh snapshot. A stop during the lookup
    /// or review cancels this start too, even before the first async poll.
    #[cfg(any(windows, test))]
    pub(crate) async fn start_from_tray(
        &self,
        session: &Session,
        shown: &Snapshot,
    ) -> Result<(), &'static str> {
        if !shown.can_start() {
            return Err(FORBIDDEN);
        }
        self.request(session, Order::Start(shown), shown.revision.0)
            .await
    }

    /// Applies only the change that the user reviewed. Never starts a node
    /// that is off, nor changes whether it will start with the app.
    pub(crate) async fn apply(
        &self,
        session: &Session,
        shown: &Snapshot,
        setup: Setup,
    ) -> Result<(), &'static str> {
        let setup = setup.checked()?;
        let action = shown.application(&setup)?;
        let order = Order::Apply(shown, setup, action);
        self.request(session, order, shown.revision.0).await
    }

    async fn request(
        &self,
        session: &Session,
        order: Order<'_>,
        stops: u64,
    ) -> Result<(), &'static str> {
        let _work = self.until_stopped(session, stops, self.turn()).await?;
        self.carry_out(session, order, stops).await
    }

    async fn turn(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, &'static str> {
        self.saved_stops().await;
        Ok(self.work.lock().await)
    }

    /// Starts the node again if the user had it on last. Success also when
    /// not; after an error the node is not running, and stays wanted for the
    /// next launch. Sets nothing up, and neither asks for nor changes a
    /// grant.
    pub(crate) async fn resume_on_launch(&self, session: &Session) -> Result<(), &'static str> {
        let stops = self.shared.stops();
        let _work = self.until_stopped(session, stops, self.turn()).await?;
        let load = load(session.engine().origin.as_str());
        let stored = self.until_stopped(session, stops, load).await?;
        if !stored.is_some_and(|record| record.resume && record.home) {
            return Ok(());
        }
        self.shared.during(stops, State::stored);
        self.carry_out(session, Order::Resume, stops).await
    }

    /// Does what `order` says. To be called while holding `work`.
    async fn carry_out(
        &self,
        session: &Session,
        order: Order<'_>,
        stops: u64,
    ) -> Result<(), &'static str> {
        let resuming = matches!(order, Order::Resume | Order::Start(_));
        let launch = self.launch(session, order, stops);
        let result = self.until_stopped(session, stops, launch).await;
        if let Err(code) = result {
            self.shared.during(stops, |state| {
                // A child from before may still be running.
                if !state.child && state.phase.live() {
                    state.phase = state.rest;
                    // A setup that is refused leaves the node as it was.
                    if code == FOLDER && resuming {
                        state.phase = Phase::Error;
                        state.problem = Some(FOLDER);
                    }
                }
            });
        }
        result
    }

    /// Turns the node off: ends it as [`Manager::stop`] does, at once, and
    /// keeps it from starting with the app until the user starts it again.
    /// Needs no network. After an error the node is off now, but may start
    /// with the app again.
    pub(crate) fn stop_by_user(
        &self,
        session: &Session,
    ) -> impl Future<Output = Result<(), &'static str>> + use<> {
        // Stop synchronously, before giving control back to the event loop.
        // Older writes check the stop count under the record lock. Later
        // starts must wait for this write, even after pairing a new device.
        let pending = self.saving_off.subscribe();
        self.stop();
        let origin = session.engine().origin.as_str().to_owned();
        blocking(move || {
            let _pending = pending;
            record::keep_off(&origin)
        })
    }

    pub(crate) async fn saved_stops(&self) {
        self.saving_off.closed().await;
    }

    /// Ends the node and any start in progress, for now: whether it starts
    /// with the app stays as it is. Never waits: the child ends as soon as
    /// its input is closed, or is killed soon after.
    pub(crate) fn stop(&self) {
        self.shared.update(|state| {
            state.stops += 1;
            state.child = false;
            if state.phase.live() {
                state.phase = state.rest;
            }
        });
    }

    /// Stops the node and forgets its state, but nothing that is stored.
    /// For when the device key has changed or the window leaves the engine.
    pub(crate) fn reset(&self) {
        self.shared.update(|state| {
            *state = State {
                stops: state.stops + 1,
                run: state.run,
                ..State::default()
            };
        });
    }

    /// Stops the node and removes its key from this computer. The engine
    /// keeps the node until it or the device is removed there.
    pub(crate) async fn forget(&self, session: &Session) -> Result<(), &'static str> {
        self.reset();
        let _work = self.work.lock().await;
        let origin = session.engine().origin.as_str().to_owned();
        blocking(move || record::clear(&origin)).await
    }

    /// Removes the unfinished node that `shown` describes from the engine, or
    /// makes sure that a setup in progress adds none.
    pub(crate) async fn cancel(
        &self,
        session: &Session,
        shown: &Snapshot,
    ) -> Result<(), &'static str> {
        if !self.shared.state.borrow().child {
            self.stop();
        }
        let stops = self.shared.stops();
        let lock = async { Ok(self.work.lock().await) };
        let _work = self.until_stopped(session, stops, lock).await?;
        self.until_stopped(session, stops, self.withdraw(session, shown, stops))
            .await
    }

    /// Runs `work` until it is done, the session closes, or the user stops.
    async fn until_stopped<T>(
        &self,
        session: &Session,
        stops: u64,
        work: impl Future<Output = Result<T, &'static str>>,
    ) -> Result<T, &'static str> {
        tokio::select! {
            biased;
            () = self.shared.stopped(stops) => Err(STOPPED),
            () = session.closed() => Err(FORBIDDEN),
            result = work => result,
        }
    }

    async fn launch(
        &self,
        session: &Session,
        order: Order<'_>,
        stops: u64,
    ) -> Result<(), &'static str> {
        let origin = session.engine().origin.as_str();
        let shown = order.shown();
        if shown.is_some_and(|shown| shown.origin != origin) {
            return Err(FORBIDDEN);
        }
        match order {
            Order::Resume | Order::Start(_) if self.shared.state.borrow().child => return Ok(()),
            Order::Apply(shown, ..) if !self.shared.state.borrow().same_run(shown) => {
                return Err(FORBIDDEN);
            }
            _ => {}
        }
        // Before anything changes: a build can lack the node.
        let program = self
            .program
            .as_deref()
            .filter(|program| program.is_file())
            .ok_or(UNSUPPORTED)?;
        if !matches!(order, Order::Apply(..)) {
            self.shared.during(stops, |state| {
                if !state.child {
                    state.phase = Phase::Connecting;
                    state.problem = None;
                }
            });
        }

        let key = device_key(session).await?;
        let engine = Engine::new(&session.engine().origin, key)?;
        let link = engine.link().await?;
        if shown.is_some_and(|shown| shown.device_id != link.device_id) {
            return Err(FORBIDDEN);
        }
        let (rest, record) = judge(link, load(origin).await?);
        self.shared.during(stops, |state| state.rest = rest);
        if shown.is_some_and(|shown| shown.node_id != link.node_id) {
            return Err(match (link.node_id, &record) {
                // Not added again before the user saw that it is gone.
                (None, _) => REMOVED,
                (Some(_), None) => ORPHAN,
                (Some(_), Some(_)) => FORBIDDEN,
            });
        }

        let mut record = match order {
            Order::Resume | Order::Start(_) => {
                let record = record.ok_or(match rest {
                    Phase::Removed => REMOVED,
                    Phase::Orphan => ORPHAN,
                    _ => INVALID,
                })?;
                let home = match shown {
                    Some(shown) => {
                        let grant = engine.grant_of(record.node_id).await?;
                        if !shown.same_access(&record, grant) {
                            return Err(FORBIDDEN);
                        }
                        self.shown_home(shown).await?
                    }
                    None => self.usable_home().await?,
                };
                // See `Snapshot::needs_review`.
                if !record.home || record.root != home {
                    return Err(FORBIDDEN);
                }
                record
            }
            Order::Apply(shown, setup, action) => {
                let record = record.ok_or(FORBIDDEN)?;
                let restart = self.edit(&engine, shown, setup, action, record).await?;
                let Some(record) = restart else {
                    return Ok(());
                };
                record
            }
            Order::Setup(shown, setup) => {
                let bots = engine.bots().await?;
                let known: HashSet<i64> = bots.iter().map(|bot| bot.id).collect();
                if !setup.bot_ids.iter().flatten().all(|id| known.contains(id)) {
                    return Err(INVALID);
                }
                let home = self.shown_home(shown).await?;
                self.halt(stops, None).await?;
                let mut record = match record {
                    Some(record) => record,
                    None => self.join(&engine, link, origin, program, stops).await?,
                };
                record.root = home;
                record.home = true;
                record.scopes = setup.scopes;
                engine
                    .grant(record.node_id, setup.scopes, setup.bot_ids.as_deref(), None)
                    .await?;
                self.save(origin, record, stops).await?
            }
        };

        let process = Arc::clone(&self.process).lock_owned().await;
        let child = child::run(program, origin, &record.key, &record.root, record.scopes).await?;
        let mut run = 0;
        let current = self.shared.during(stops, |state| {
            state.run += 1;
            run = state.run;
            state.child = true;
            state.rest = Phase::Stopped;
            state.phase = Phase::Connecting;
        });
        if !current {
            return Err(STOPPED);
        }
        tauri::async_runtime::spawn(supervise(
            Arc::clone(&self.shared),
            (stops, run),
            child,
            engine,
            record.node_id,
            record.scopes,
            process,
        ));

        if !record.resume {
            record.resume = true;
            if let Err(code) = self.save(origin, record, stops).await {
                // A running node is always one that starts with the app.
                self.shared.running(stops, run, |state| {
                    state.run += 1;
                    state.child = false;
                });
                return Err(code);
            }
        }
        Ok(())
    }

    /// Returns a record to launch only for a confirmed restart of the same
    /// child. `work` excludes another launch; Stop and child exit still race us.
    async fn edit(
        &self,
        engine: &Engine,
        shown: &Snapshot,
        setup: Setup,
        action: Apply,
        mut record: Record,
    ) -> Result<Option<Record>, &'static str> {
        if !record.home || shown.resume != Some(record.resume) || shown.running && !record.resume {
            return Err(FORBIDDEN);
        }
        let bots = async {
            // The review numbers equal names using the whole roster. "All"
            // includes future bots and names none of them individually.
            if setup.bot_ids.is_some() && engine.bots().await? != shown.bots {
                return Err(FORBIDDEN);
            }
            Ok(())
        };
        let (grant, home, ()) = tokio::try_join!(
            engine.grant_of(record.node_id),
            self.shown_home(shown),
            bots
        )?;
        if record.root != home
            || grant.is_none()
            || !shown.same_access(&record, grant)
            || !self.shared.state.borrow().same_run(shown)
        {
            return Err(FORBIDDEN);
        }

        // Commit the conditional grant before interrupting work. Until a
        // restart the old child can offer at most the old limit intersected
        // with the new grant, never more than the user just allowed.
        let scopes = if action == Apply::Bots {
            shown.granted_scopes
        } else {
            setup.scopes
        };
        engine
            .grant(
                record.node_id,
                scopes,
                setup.bot_ids.as_deref(),
                Some(shown),
            )
            .await?;
        if action == Apply::Bots || record.scopes == scopes {
            return Ok(None);
        }
        let stops = shown.revision.0;
        if action == Apply::Restart {
            self.halt(stops, Some(shown)).await?;
        }
        record.scopes = scopes;
        let saved = self.save(&shown.origin, record, stops).await?;
        Ok((action == Apply::Restart).then_some(saved))
    }

    /// Has the engine add a node for this device, in place of an orphan.
    async fn join(
        &self,
        engine: &Engine,
        link: Link,
        origin: &str,
        program: &Path,
        stops: u64,
    ) -> Result<Record, &'static str> {
        if let Some(orphan) = link.node_id {
            engine.revoke(orphan).await?;
            self.shared.during(stops, |state| state.rest = Phase::Off);
        }
        let token = engine.invite().await?;
        // From here on the engine may have a node that nobody holds a key of.
        self.shared
            .during(stops, |state| state.rest = Phase::Orphan);
        let paired = child::pair(program, origin, &token).await?;
        let expected = Link {
            device_id: link.device_id,
            node_id: Some(paired.id),
        };
        if engine.link().await? != expected {
            return Err(ORPHAN);
        }
        Ok(Record {
            device_id: link.device_id,
            node_id: paired.id,
            key: paired.key.clone(),
            root: String::new(),
            home: false,
            scopes: 0,
            resume: false,
        })
    }

    /// Ends the running child, and waits until it is gone. An edit may
    /// replace only the child that was still running when we took it over.
    async fn halt(&self, stops: u64, replace: Option<&Snapshot>) -> Result<(), &'static str> {
        let mut result = Err(STOPPED);
        self.shared.during(stops, |state| {
            if replace.is_some_and(|shown| !state.same_run(shown)) {
                result = Err(FORBIDDEN);
                return;
            }
            state.run += 1;
            state.child = false;
            state.phase = Phase::Connecting;
            state.problem = None;
            result = Ok(());
        });
        result?;
        drop(self.process.lock().await);
        Ok(())
    }

    /// Stores `record`, unless there was a stop since `stops`.
    async fn save(&self, origin: &str, record: Record, stops: u64) -> Result<Record, &'static str> {
        let origin = origin.to_owned();
        let shared = Arc::clone(&self.shared);
        let record = blocking(move || {
            if record::save(&origin, &record, || shared.stops() == stops)? {
                Ok(record)
            } else {
                Err(STOPPED)
            }
        })
        .await?;
        self.shared
            .during(stops, |state| state.rest = Phase::Stopped);
        Ok(record)
    }

    async fn withdraw(
        &self,
        session: &Session,
        shown: &Snapshot,
        stops: u64,
    ) -> Result<(), &'static str> {
        let origin = session.engine().origin.as_str();
        if shown.origin != origin {
            return Err(FORBIDDEN);
        }
        let key = device_key(session).await?;
        let engine = Engine::new(&session.engine().origin, key)?;
        let link = engine.link().await?;
        if link.device_id != shown.device_id {
            return Err(FORBIDDEN);
        }
        let (_, record) = judge(link, load(origin).await?);
        if record.is_some() {
            // Its setup was completed.
            return Err(INVALID);
        }
        match link.node_id {
            Some(orphan) if shown.node_id == Some(orphan) => engine.revoke(orphan).await?,
            Some(_) => return Err(ORPHAN),
            // Replaces a token that a setup may have left behind.
            None => drop(engine.invite().await?),
        }
        let origin = origin.to_owned();
        blocking(move || record::clear(&origin)).await?;
        self.shared.during(stops, |state| state.settle(Phase::Off));
        Ok(())
    }
}

impl Setup {
    /// With the bots in ascending order, each once. Both setup and edits
    /// take it only like this; whoever asks the user first must do the same.
    pub(crate) fn checked(mut self) -> Result<Self, &'static str> {
        if self.scopes == 0 || self.scopes & !ALL != 0 {
            return Err(INVALID);
        }
        if let Some(bots) = &mut self.bot_ids {
            bots.sort_unstable();
            bots.dedup();
            if bots.is_empty() || bots.len() > MAX_BOTS {
                return Err(INVALID);
            }
        }
        Ok(self)
    }
}

/// What the engine's `link` and the `stored` record mean together, and the
/// record if it is of this device's node.
fn judge(link: Link, stored: Option<Record>) -> (Phase, Option<Record>) {
    let stored = stored.filter(|record| record.device_id == link.device_id);
    match (link.node_id, stored) {
        (Some(node), Some(record)) if record.node_id == node => (Phase::Stopped, Some(record)),
        (Some(_), _) => (Phase::Orphan, None),
        (None, Some(_)) => (Phase::Removed, None),
        (None, None) => (Phase::Off, None),
    }
}

/// The bots that `grant` lets use the node, as in [`Snapshot::bot_ids`].
fn allowed(grant: Option<Grant>) -> Option<Vec<i64>> {
    match grant {
        Some(grant) if grant.scopes != 0 => grant.bot_ids,
        _ => Some(Vec::new()),
    }
}

/// See [`Snapshot::granted_scopes`].
fn granted(grant: Option<&Grant>) -> u32 {
    grant.map_or(0, |grant| grant.scopes)
}

/// Follows a running child, which offers `scopes`, until it ends or has to.
/// `_process` is released once it is gone.
async fn supervise(
    shared: Arc<Shared>,
    (stops, run): (u64, u64),
    mut child: Child,
    engine: Engine,
    node: i64,
    scopes: u32,
    _process: OwnedMutexGuard<()>,
) {
    let mut review: Option<Pin<Box<dyn Future<Output = Phase> + Send + '_>>> = None;
    let ended = loop {
        let reviewed = async {
            match &mut review {
                Some(review) => review.await,
                None => std::future::pending().await,
            }
        };
        let phase = tokio::select! {
            biased;
            () = shared.superseded(stops, run) => break None,
            report = child.report() => {
                review = None;
                match report {
                    Some(Report::Connecting) => Phase::Connecting,
                    Some(Report::Ready) => Phase::Ready,
                    Some(Report::Busy) => Phase::Busy,
                    Some(Report::Waiting) => {
                        review = Some(Box::pin(withheld(&engine, node, scopes)));
                        Phase::Waiting
                    }
                    Some(Report::Rejected) => break Some(Phase::Removed),
                    Some(Report::Error) | None => break Some(Phase::Error),
                }
            }
            phase = reviewed => {
                review = None;
                phase
            }
        };
        shared.running(stops, run, |state| state.phase = phase);
    };
    let code = child.end().await;
    if let Some(phase) = ended {
        shared.running(stops, run, |state| {
            state.child = false;
            state.phase = phase;
            if phase == Phase::Error {
                state.problem = Some(child::problem(code));
            } else {
                state.rest = phase;
            }
        });
    }
}

/// Why the engine lets a linked node, which offers `scopes`, do nothing.
async fn withheld(engine: &Engine, node: i64, scopes: u32) -> Phase {
    match engine.grant_of(node).await {
        Ok(Some(grant)) if grant.scopes != 0 && grant.scopes & scopes == 0 => Phase::Denied,
        _ => Phase::Waiting,
    }
}

async fn device_key(session: &Session) -> Result<Zeroizing<String>, &'static str> {
    let engine = Arc::clone(session.engine());
    let key = blocking(move || {
        engine.keys.load().map_err(|error| match error {
            KeyError::Corrupt => UNPAIRED,
            _ => STORE,
        })
    });
    key.await?.map(Zeroizing::new).ok_or(UNPAIRED)
}

async fn load(origin: &str) -> Result<Option<Record>, &'static str> {
    let origin = origin.to_owned();
    blocking(move || record::load(&origin)).await
}

/// Runs `operation` off the async workers: disks and credential stores may
/// block, also on a question to the user.
async fn blocking<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Result<T, &'static str> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .unwrap_or(Err(UNAVAILABLE))
}

#[cfg(test)]
mod tests;
