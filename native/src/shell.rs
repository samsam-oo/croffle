//! Which engine the main window shows, and until when.
//!
//! On Windows and Apple's systems the window opens the saved engine
//! directly. Elsewhere the engine is fixed at the start. The launcher, a page
//! inside the app, asks for the first address, checks a run-time override,
//! and comes back when the user wants another engine or the page does not
//! start. The launcher and an engine's page are never trusted at the same time.
//!
//! Tauri can add capabilities but not remove them, so an engine that was open
//! before still has one. What counts is the [`Session`]: every command and
//! navigation is checked against the one that is open now.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::utils::acl::ExecutionContext;
use tokio::sync::watch;
use url::Url;

use crate::keystore::KeyStore;
use crate::origin::EngineOrigin;

/// The address of the launcher in the app's own assets.
pub const LAUNCHER: &str = if cfg!(windows) {
    "http://tauri.localhost/"
} else {
    "tauri://localhost/"
};

/// How the fragment of a pairing link begins; its token follows.
pub(crate) const PAIR: &str = "pair=";

/// Whether `url` is the launcher itself.
pub fn is_launcher(url: &Url) -> bool {
    if cfg!(windows) {
        matches!(url.as_str(), LAUNCHER | "http://tauri.localhost/index.html")
    } else {
        matches!(
            url.as_str(),
            LAUNCHER | "tauri://localhost" | "tauri://localhost/index.html"
        )
    }
}

/// An engine and what belongs to its origin alone.
pub struct Engine {
    pub origin: EngineOrigin,
    /// The execution context of the capability granted to the engine page.
    pub context: ExecutionContext,
    pub keys: KeyStore,
}

impl Engine {
    /// `None` when the origin cannot be used as an IPC origin.
    fn new(origin: EngineOrigin) -> Option<Self> {
        Some(Self {
            keys: KeyStore::new(origin.as_str()),
            context: ExecutionContext::Remote {
                url: origin.ipc_pattern().parse().ok()?,
            },
            origin,
        })
    }
}

/// The session that is open now, if any.
#[derive(Clone, Copy)]
struct Current {
    /// Never used twice: also counts attempts to connect and closed sessions.
    id: u64,
    /// Whether the engine's page has started.
    ready: bool,
    /// Whether the engine takes the place of the one used before; `None`
    /// until that is decided soon after the page has started.
    settled: Option<bool>,
}

/// One stay of the window at one engine. Keeps naming that engine after the
/// window has left it, so that work started for one engine never continues
/// with the next one's data.
#[derive(Clone)]
pub struct Session {
    engine: Arc<Engine>,
    id: u64,
    current: watch::Receiver<Current>,
}

impl Session {
    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    /// Whether the window is still at the engine.
    pub fn is_open(&self) -> bool {
        self.current.borrow().id == self.id
    }

    /// Waits until the window has left the engine.
    pub async fn closed(&self) {
        let mut current = self.current.clone();
        // An error means that the app is ending.
        let _ = current.wait_for(|current| current.id != self.id).await;
    }

    /// Whether the engine takes the place of the one used before; see
    /// [`Shell::settle`]. Waits only until that is decided, not for pairing.
    /// `false` also when the window left the engine.
    pub async fn settled(&self) -> bool {
        let mut current = self.current.clone();
        let decided = current
            .wait_for(|current| current.id != self.id || current.settled.is_some())
            .await;
        decided.is_ok_and(|current| current.id == self.id && current.settled == Some(true))
    }
}

/// Why the launcher is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// No engine was chosen yet.
    Setup,
    /// The launcher checks the engine chosen for this run only.
    Resume,
    /// The user wants to change the engine.
    Edit,
    /// The engine did not answer, or its page did not start.
    Failed,
    /// The engine's page has no device key.
    Pair,
    /// The engine's page could not pair with the link it was opened with.
    PairFailed,
}

/// What an engine's page may say about why it asks for the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pairing {
    Required,
    Failed,
}

/// What the launcher shows.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ServerInfo {
    pub address: String,
    pub mode: Mode,
    /// The engine that the next start connects to.
    pub saved: Option<String>,
}

enum Phase {
    Launcher { mode: Mode, address: String },
    Engine(Arc<Engine>),
}

struct State {
    phase: Phase,
    /// Every engine opened since the start. Each has its capability already,
    /// and one lock around its key.
    known: Vec<Arc<Engine>>,
    saved: Option<String>,
    /// The engine chosen for this run only, which is not remembered.
    chosen: Option<String>,
    /// Whether the window may go to a pairing link of the open engine. Next to
    /// a launcher only for the page opened with one, until it has started:
    /// the history may keep the link of a page that never did.
    offer: bool,
}

impl State {
    fn known(&self, origin: &EngineOrigin) -> Option<Arc<Engine>> {
        self.known
            .iter()
            .find(|engine| engine.origin.as_str() == origin.as_str())
            .cloned()
    }
}

/// What to load after the system ended the page's process.
pub enum Restart {
    Launcher,
    /// The engine's page, afresh when it had not started yet.
    Engine {
        session: Session,
        started: bool,
    },
}

/// The state of the main window, kept as managed state.
pub struct Shell {
    /// Held while [`Shell::current`] changes. Never held while asking the
    /// webview something: it answers on the main thread, where
    /// [`Shell::allows`] takes this lock.
    state: Mutex<State>,
    current: watch::Sender<Current>,
}

impl Shell {
    /// A window that shows one engine only. `None` when its origin cannot be
    /// used as an IPC origin.
    pub fn fixed(origin: EngineOrigin) -> Option<Self> {
        Some(Self::at_engine(Engine::new(origin)?, true))
    }

    /// Only a fixed engine has no `server_ready` to wait for.
    fn at_engine(engine: Engine, fixed: bool) -> Self {
        let saved = (!fixed).then(|| engine.origin.as_str().to_owned());
        let engine = Arc::new(engine);
        Self {
            state: Mutex::new(State {
                phase: Phase::Engine(Arc::clone(&engine)),
                known: vec![engine],
                saved,
                chosen: None,
                offer: fixed,
            }),
            current: watch::Sender::new(Current {
                id: 0,
                ready: fixed,
                settled: fixed.then_some(true),
            }),
        }
    }

    /// A window with a launcher. It checks `chosen`, given for this run
    /// only. Otherwise the window opens `saved` directly, or asks for an
    /// address with `hint` filled in if there is no usable saved engine.
    pub fn launcher(
        chosen: Option<&EngineOrigin>,
        saved: Option<EngineOrigin>,
        hint: Option<&EngineOrigin>,
    ) -> Self {
        let text = |origin: &EngineOrigin| origin.as_str().to_owned();
        let (mode, address, saved) = if let Some(origin) = chosen {
            (Mode::Resume, text(origin), saved.as_ref().map(text))
        } else if let Some(engine) = saved.and_then(Engine::new) {
            return Self::at_engine(engine, false);
        } else {
            (Mode::Setup, hint.map(text).unwrap_or_default(), None)
        };
        Self {
            state: Mutex::new(State {
                phase: Phase::Launcher { mode, address },
                known: Vec::new(),
                saved,
                chosen: chosen.map(text),
                offer: false,
            }),
            current: watch::Sender::new(Current {
                id: 0,
                ready: false,
                settled: None,
            }),
        }
    }

    /// The session that is open now.
    pub fn session(&self) -> Option<Session> {
        let state = self.lock();
        match &state.phase {
            Phase::Engine(engine) => Some(self.current_session(engine)),
            Phase::Launcher { .. } => None,
        }
    }

    /// Asked at the start of the app: waits until the first page of an engine
    /// has started. `None` when that is not the engine that the app started
    /// with, or when the window left it already.
    pub async fn launched(&self) -> Option<Session> {
        let initial = match &self.lock().phase {
            Phase::Engine(engine) => engine.origin.as_str().to_owned(),
            Phase::Launcher {
                mode: Mode::Resume,
                address,
            } => address.clone(),
            Phase::Launcher { .. } => return None,
        };
        let mut current = self.current.subscribe();
        let id = current.wait_for(|current| current.ready).await.ok()?.id;
        self.session()
            .filter(|session| session.id == id && session.engine.origin.as_str() == initial)
    }

    /// Whether the window may go to `url`: pages of the open engine, or the
    /// launcher while none is open. So neither the page nor its history leads
    /// to the launcher, to an earlier engine, or to a used pairing link.
    pub fn allows(&self, url: &Url) -> bool {
        let state = self.lock();
        match &state.phase {
            Phase::Engine(engine) => {
                let pairs = url.fragment().is_some_and(|text| text.starts_with(PAIR));
                engine.origin.allows(url) && (state.offer || !pairs)
            }
            Phase::Launcher { .. } => is_launcher(url),
        }
    }

    /// The session whose page asks for `url`, if that is a link out of the
    /// app. `None` before the page has started, when only a redirect can lead
    /// elsewhere, and for every engine opened so far: the history leads back
    /// to them, also with a used pairing link.
    pub fn leaving(&self, url: &Url) -> Option<Session> {
        let state = self.lock();
        let Phase::Engine(engine) = &state.phase else {
            return None;
        };
        let leaves = self.current.borrow().ready
            && !state.known.iter().any(|known| known.origin.allows(url));
        leaves.then(|| self.current_session(engine))
    }

    /// What the launcher shows, `None` while an engine is open.
    pub fn info(&self) -> Option<ServerInfo> {
        let state = self.lock();
        match &state.phase {
            Phase::Engine(_) => None,
            Phase::Launcher { mode, address } => Some(ServerInfo {
                address: address.clone(),
                mode: *mode,
                saved: state.saved.clone(),
            }),
        }
    }

    /// Whether the launcher connects to `origin` by itself: it is the engine
    /// chosen for this run, and no attempt has failed or opened it yet.
    pub fn resumes(&self, origin: &EngineOrigin) -> bool {
        matches!(
            &self.lock().phase,
            Phase::Launcher { mode: Mode::Resume, address } if address == origin.as_str()
        )
    }

    /// The engine at `origin`, without opening it: the one known already, so
    /// that its key keeps one lock. `None` like for [`Shell::fixed`].
    pub fn engine(&self, origin: &EngineOrigin) -> Option<Arc<Engine>> {
        let known = self.lock().known(origin);
        known.or_else(|| Engine::new(origin.clone()).map(Arc::new))
    }

    /// Starts an attempt to connect, which replaces an earlier one that is
    /// still running. `None` while an engine is open.
    pub fn attempt(&self) -> Option<u64> {
        let state = self.lock();
        match state.phase {
            Phase::Launcher { .. } => Some(self.advance()),
            Phase::Engine(_) => None,
        }
    }

    /// Notes that `attempt` did not reach the engine, so that a launcher
    /// loaded again asks instead of trying again by itself.
    pub fn unreached(&self, attempt: u64) {
        let mut state = self.lock();
        if self.id() == attempt
            && let Phase::Launcher { mode, .. } = &mut state.phase
            && *mode == Mode::Resume
        {
            *mode = Mode::Failed;
        }
    }

    /// Opens a session at `origin` for `attempt`; `None` when that is not the
    /// latest one anymore. `offer` says that its page opens with a pairing
    /// link. `grant` adds the capability of an engine that has none yet and
    /// returns whether that worked.
    pub fn open(
        &self,
        attempt: u64,
        origin: EngineOrigin,
        offer: bool,
        grant: impl FnOnce(&EngineOrigin) -> bool,
    ) -> Option<Session> {
        let mut state = self.lock();
        if self.id() != attempt || !matches!(state.phase, Phase::Launcher { .. }) {
            return None;
        }
        let engine = match state.known(&origin) {
            Some(engine) => engine,
            None => {
                let engine = Arc::new(Engine::new(origin)?);
                if !grant(&engine.origin) {
                    return None;
                }
                state.known.push(Arc::clone(&engine));
                engine
            }
        };
        self.advance();
        let session = self.current_session(&engine);
        state.phase = Phase::Engine(engine);
        state.offer = offer;
        Some(session)
    }

    /// Notes that the engine's page has started. `true` the first time in a
    /// session that is still open.
    pub fn started(&self, session: &Session) -> bool {
        let mut state = self.lock();
        let first = session.is_open() && !self.current.borrow().ready;
        if first {
            state.offer = false;
            self.current.send_modify(|current| current.ready = true);
        }
        first
    }

    /// Whether the engine of `session` is the one that the next start
    /// connects to.
    pub fn is_saved(&self, session: &Session) -> bool {
        self.lock().saved.as_deref() == Some(session.engine.origin.as_str())
    }

    /// Decides whether the engine of `session` takes the place of the one used
    /// before, which otherwise stays saved and keeps its notifications: a
    /// pairing link may turn out to be used or expired. Nothing happens before
    /// the page has started, and a later `false` changes nothing. `true` the
    /// first time that `replaces` is, in a session that is still open.
    pub fn settle(&self, session: &Session, replaces: bool) -> bool {
        let _state = self.lock();
        let current = *self.current.borrow();
        if current.id != session.id || !current.ready || current.settled == Some(true) {
            return false;
        }
        self.current
            .send_modify(|current| current.settled = Some(replaces));
        replaces
    }

    /// Remembers the engine of `session` for the next start by `save`, unless
    /// it was chosen for this run only or is remembered already.
    pub fn remember<E>(
        &self,
        session: &Session,
        save: impl FnOnce(&EngineOrigin) -> Result<(), E>,
    ) -> Result<(), E> {
        // Held while saving, so that a later session is also saved later.
        let mut state = self.lock();
        let origin = &session.engine.origin;
        let settled = [&state.chosen, &state.saved]
            .into_iter()
            .flatten()
            .any(|known| known == origin.as_str());
        if settled || !session.is_open() {
            return Ok(());
        }
        save(origin)?;
        state.saved = Some(origin.as_str().to_owned());
        Ok(())
    }

    /// Ends `session` because the user wants to change the engine, or because
    /// its page needs a pairing link; `false` when it had ended already.
    pub fn leave(&self, session: &Session, pairing: Option<Pairing>) -> bool {
        let mode = match pairing {
            None => Mode::Edit,
            Some(Pairing::Required) => Mode::Pair,
            Some(Pairing::Failed) => Mode::PairFailed,
        };
        self.close(session, mode, |_| true)
    }

    /// Ends `session` if the engine's page has not started; `false` when it
    /// has, or when the session had ended already.
    pub fn expire(&self, session: &Session) -> bool {
        self.close(session, Mode::Failed, |current| !current.ready)
    }

    /// Prepares loading the page again after the system ended its process. An
    /// open engine gets a new session, so that nothing asked for by the old
    /// page reaches the new one, and no pairing link is opened twice.
    pub fn restart(&self) -> Restart {
        let mut state = self.lock();
        let engine = match &state.phase {
            Phase::Launcher { .. } => return Restart::Launcher,
            Phase::Engine(engine) => Arc::clone(engine),
        };
        state.offer = false;
        let started = self.current.borrow().ready;
        self.advance();
        Restart::Engine {
            session: self.current_session(&engine),
            started,
        }
    }

    fn close(
        &self,
        session: &Session,
        mode: Mode,
        condition: impl FnOnce(Current) -> bool,
    ) -> bool {
        let mut state = self.lock();
        let current = *self.current.borrow();
        if current.id != session.id || !condition(current) {
            return false;
        }
        state.phase = Phase::Launcher {
            mode,
            address: session.engine.origin.as_str().to_owned(),
        };
        self.advance();
        true
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn id(&self) -> u64 {
        self.current.borrow().id
    }

    /// Ends the current session or attempt and returns the next number.
    fn advance(&self) -> u64 {
        let id = self.id() + 1;
        self.current.send_replace(Current {
            id,
            ready: false,
            settled: None,
        });
        id
    }

    fn current_session(&self, engine: &Arc<Engine>) -> Session {
        Session {
            engine: Arc::clone(engine),
            id: self.id(),
            current: self.current.subscribe(),
        }
    }
}

#[cfg(test)]
mod tests {
    use tauri::async_runtime::block_on;

    use super::*;

    const HOME: &str = "https://home.example.com";
    const WORK: &str = "https://work.example.com";

    fn origin(text: &str) -> EngineOrigin {
        EngineOrigin::parse(text).expect("origin")
    }

    fn url(text: &str) -> Url {
        Url::parse(text).expect("URL")
    }

    fn open(shell: &Shell, engine: &str) -> Session {
        let attempt = shell.attempt().expect("attempt");
        shell
            .open(attempt, origin(engine), false, |_| true)
            .expect("session")
    }

    fn info(shell: &Shell) -> (Mode, String, Option<String>) {
        let info = shell.info().expect("launcher");
        (info.mode, info.address, info.saved)
    }

    #[test]
    fn only_a_run_time_override_connects_through_the_launcher_at_start() {
        let home = origin(HOME);
        let start = |chosen, saved, hint| info(&Shell::launcher(chosen, saved, hint));
        for saved in [None, Some(HOME), Some(WORK)] {
            assert_eq!(
                start(Some(&home), saved.map(origin), None),
                (Mode::Resume, HOME.to_owned(), saved.map(str::to_owned))
            );
        }
        assert_eq!(
            start(None, None, Some(&home)),
            (Mode::Setup, HOME.to_owned(), None)
        );
        assert_eq!(start(None, None, None), (Mode::Setup, String::new(), None));
    }

    #[test]
    fn a_saved_engine_opens_directly_but_still_has_to_start() {
        let shell = Shell::launcher(None, Some(origin(HOME)), Some(&origin(WORK)));
        let home = shell.session().expect("saved engine");
        assert_eq!(home.engine().origin.as_str(), HOME);
        assert!(shell.allows(&url(HOME)));
        assert!(!shell.allows(&url("https://home.example.com:8443")));
        assert!(!shell.allows(&url(WORK)));
        assert!(!shell.allows(&url(LAUNCHER)));
        assert!(shell.attempt().is_none());
        assert!(shell.started(&home));
        assert!(!shell.expire(&home));
        let saved = shell.remember(&home, |_| -> Result<(), ()> { panic!("saved twice") });
        assert_eq!(saved, Ok(()));
    }

    #[test]
    fn a_saved_engine_that_does_not_start_can_be_retried() {
        let shell = Shell::launcher(None, Some(origin(HOME)), None);
        let home = shell.session().expect("saved engine");
        assert!(shell.expire(&home));
        assert!(shell.allows(&url(LAUNCHER)));
        assert!(!shell.allows(&url(HOME)));
        assert_eq!(
            info(&shell),
            (Mode::Failed, HOME.to_owned(), Some(HOME.to_owned()))
        );

        let attempt = shell.attempt().expect("retry");
        let retry = shell
            .open(attempt, origin(HOME), false, |_| panic!("granted twice"))
            .expect("reopened");
        assert!(!shell.started(&home));
        assert!(shell.started(&retry));
        assert!(!shell.expire(&retry));
    }

    #[test]
    fn the_app_launches_only_with_the_engine_it_started_with() {
        let fixed = Shell::fixed(origin(HOME)).expect("engine");
        assert!(block_on(fixed.launched()).is_some());
        // Set up only now.
        assert!(block_on(Shell::launcher(None, None, Some(&origin(HOME))).launched()).is_none());

        // The page of the saved engine does not start in time at first.
        for (next, launches) in [(HOME, true), (WORK, false)] {
            let shell = Shell::launcher(None, Some(origin(HOME)), None);
            let go_on = async {
                assert!(shell.expire(&shell.session().expect("saved engine")));
                let session = open(&shell, next);
                assert!(shell.started(&session));
                session.id
            };
            let (launched, id) = block_on(async { tokio::join!(biased; shell.launched(), go_on) });
            assert_eq!(
                launched.map(|session| session.id),
                launches.then_some(id),
                "{next}"
            );
        }

        // The engine of this run opens through the launcher.
        let shell = Shell::launcher(Some(&origin(WORK)), Some(origin(HOME)), None);
        let go_on = async { assert!(shell.started(&open(&shell, WORK))) };
        let (launched, ()) = block_on(async { tokio::join!(biased; shell.launched(), go_on) });
        assert!(launched.is_some());
    }

    #[test]
    fn a_crash_before_the_saved_page_starts_replaces_its_watchdog() {
        let shell = Shell::launcher(None, Some(origin(HOME)), None);
        let first = shell.session().expect("saved engine");
        let Restart::Engine { session, started } = shell.restart() else {
            panic!("engine");
        };
        assert!(!started);
        assert_eq!(session.engine().origin.as_str(), HOME);
        assert!(!shell.expire(&first));
        assert!(shell.expire(&session));
        assert_eq!(info(&shell).0, Mode::Failed);
    }

    #[test]
    fn only_the_open_side_can_be_navigated_to() {
        let shell = Shell::launcher(None, None, None);
        let pages = |shell: &Shell| {
            [
                LAUNCHER,
                "https://home.example.com/a",
                "https://work.example.com/",
            ]
            .map(|page| shell.allows(&url(page)))
        };
        assert_eq!(pages(&shell), [true, false, false]);
        let home = open(&shell, HOME);
        assert_eq!(pages(&shell), [false, true, false]);
        assert!(shell.leave(&home, None));
        assert_eq!(pages(&shell), [true, false, false]);
        open(&shell, WORK);
        assert_eq!(pages(&shell), [false, false, true]);
    }

    #[test]
    fn links_leave_only_a_started_page_and_never_for_an_opened_engine() {
        let away = url("https://example.com/");
        let shell = Shell::launcher(None, None, None);
        assert!(shell.leaving(&away).is_none());
        let home = open(&shell, HOME);
        assert!(shell.leaving(&away).is_none());
        assert!(shell.started(&home));
        let session = shell.leaving(&away).expect("link");
        assert!(session.is_open());
        assert!(shell.leaving(&url("https://home.example.com/a")).is_none());
        assert!(shell.leaving(&url("https://work.example.com/")).is_some());

        assert!(shell.leave(&home, None));
        assert!(shell.leaving(&away).is_none());
        assert!(!session.is_open());
        assert!(shell.started(&open(&shell, WORK)));
        let used = url("https://home.example.com/#pair=ab");
        assert!(shell.leaving(&used).is_none());
        assert!(shell.leaving(&away).is_some());
    }

    #[test]
    fn a_pairing_link_opens_only_the_page_it_was_typed_for() {
        let link = url("https://home.example.com/#pair=ab");
        let shell = Shell::launcher(None, None, None);
        let pair = || {
            let attempt = shell.attempt().expect("attempt");
            shell
                .open(attempt, origin(HOME), true, |_| true)
                .expect("session")
        };

        // The page does not start, and its link stays in the history.
        let unstarted = pair();
        assert!(shell.allows(&link));
        assert!(!shell.allows(&url("https://work.example.com/#pair=ab")));
        assert!(shell.expire(&unstarted));
        assert!(!shell.allows(&link));
        let bare = open(&shell, HOME);
        assert!(!shell.allows(&link));
        assert!(shell.allows(&url("https://home.example.com/#other")));
        assert!(shell.leave(&bare, None));

        // The page started and took the link.
        let started = pair();
        assert!(shell.started(&started));
        assert!(!shell.allows(&link));
        assert!(shell.leave(&started, None));

        // The page is opened again after a crash, without the link.
        pair();
        assert!(matches!(
            shell.restart(),
            Restart::Engine { started: false, .. }
        ));
        assert!(!shell.allows(&link));

        let fixed = Shell::fixed(origin(HOME)).expect("engine");
        assert!(fixed.allows(&link));
    }

    #[test]
    fn a_page_that_cannot_pair_leads_back_with_a_fixed_reason_only() {
        for (reason, mode) in [("required", "pair"), ("failed", "pair_failed")] {
            let pairing = serde_json::from_value(reason.into()).expect("reason");
            let shell = Shell::launcher(None, Some(origin(HOME)), None);
            let home = shell.session().expect("saved engine");
            assert!(shell.started(&home));
            assert!(shell.leave(&home, Some(pairing)));
            // Asked again by the page that was left.
            assert!(!shell.leave(&home, None));
            let info = serde_json::to_value(shell.info()).expect("info");
            assert_eq!(
                info,
                serde_json::json!({ "address": HOME, "mode": mode, "saved": HOME })
            );
        }
        for other in ["", "edit", "Required", WORK] {
            assert!(
                serde_json::from_value::<Pairing>(other.into()).is_err(),
                "{other:?}"
            );
        }
    }

    #[test]
    fn nothing_but_the_launcher_page_is_the_launcher() {
        let shell = Shell::launcher(None, None, None);
        for page in [
            "http://tauri.localhost/",
            "http://tauri.localhost/index.html",
        ] {
            assert_eq!(shell.allows(&url(page)), cfg!(windows), "{page}");
        }
        for page in [
            "tauri://localhost",
            "tauri://localhost/",
            "tauri://localhost/index.html",
        ] {
            assert_eq!(shell.allows(&url(page)), !cfg!(windows), "{page}");
        }
        for other in [
            "http://tauri.localhost/node.html",
            "http://tauri.localhost/index.html?a",
            "http://tauri.localhost/#pair=ab",
            "http://tauri.localhost:8080/",
            "http://user@tauri.localhost/",
            "http://tauri.localhost.example.com/",
            "http://ipc.localhost/",
            "tauri://localhost/node.html",
            "tauri://localhost/other.html",
            "tauri://localhost/?a",
            "tauri://localhost/#a",
            "tauri://localhost:1/",
            "tauri://user@localhost/",
            "tauri://localhost.example.com/",
            "https://localhost/",
            "https://tauri.localhost/",
            "about:blank",
        ] {
            assert!(!is_launcher(&url(other)), "{other}");
        }
    }

    #[test]
    fn work_for_an_earlier_engine_stays_with_it_and_counts_as_closed() {
        let shell = Shell::launcher(None, None, None);
        let first = open(&shell, HOME);
        assert!(shell.started(&first));
        assert!(shell.leave(&first, None));
        assert!(!first.is_open());

        // Back at the same engine, but not in the same session.
        let again = open(&shell, HOME);
        assert!(again.is_open());
        assert!(!first.is_open());
        assert!(!shell.started(&first));
        assert!(!shell.leave(&first, None));
        assert!(!shell.expire(&first));
        assert!(again.is_open());

        assert!(shell.leave(&again, None));
        let work = open(&shell, WORK);
        assert_eq!(first.engine().origin.as_str(), HOME);
        assert_eq!(work.engine().origin.as_str(), WORK);
        assert!(!block_on(first.settled()));
        block_on(first.closed());
    }

    #[test]
    fn only_the_latest_attempt_opens_an_engine() {
        let shell = Shell::launcher(None, None, None);
        let slow = shell.attempt().expect("attempt");
        let fast = shell.attempt().expect("attempt");
        assert!(shell.open(slow, origin(HOME), true, |_| true).is_none());
        assert!(shell.session().is_none());
        assert!(shell.open(fast, origin(WORK), false, |_| true).is_some());
        // Neither twice nor while an engine is open.
        assert!(shell.open(fast, origin(HOME), true, |_| true).is_none());
        assert!(shell.attempt().is_none());
        assert!(shell.info().is_none());
    }

    #[test]
    fn an_engine_gets_its_capability_once_and_is_not_opened_without() {
        let shell = Shell::launcher(None, None, None);
        let attempt = shell.attempt().expect("attempt");
        assert!(
            shell
                .open(attempt, origin(HOME), false, |_| false)
                .is_none()
        );
        assert!(shell.session().is_none());

        let first = open(&shell, HOME);
        shell.leave(&first, None);
        let attempt = shell.attempt().expect("attempt");
        let again = shell.open(attempt, origin(HOME), false, |_| panic!("granted twice"));
        assert!(again.is_some());
    }

    fn editing_home() -> Shell {
        let shell = Shell::launcher(None, Some(origin(HOME)), None);
        let home = shell.session().expect("saved engine");
        assert!(shell.started(&home));
        assert!(shell.leave(&home, None));
        shell
    }

    #[test]
    fn a_page_that_does_not_start_leads_back_and_keeps_the_saved_engine() {
        let shell = editing_home();
        let work = open(&shell, WORK);
        assert!(shell.expire(&work));
        assert!(!shell.started(&work));
        let saved = shell.remember(&work, |_| -> Result<(), ()> { panic!("saved") });
        assert_eq!(saved, Ok(()));
        assert_eq!(
            info(&shell),
            (Mode::Failed, WORK.to_owned(), Some(HOME.to_owned()))
        );
    }

    #[test]
    fn a_started_page_stays_and_its_engine_is_remembered() {
        let shell = editing_home();
        let work = open(&shell, WORK);
        assert!(shell.started(&work));
        assert!(!shell.started(&work));
        assert!(!shell.expire(&work));

        // A failed save is not taken for a saved engine.
        assert_eq!(shell.remember(&work, |_| Err("full")), Err("full"));
        let mut written = None;
        let saved = shell.remember(&work, |origin| {
            written = Some(origin.as_str().to_owned());
            Ok::<_, ()>(())
        });
        assert_eq!((saved, written), (Ok(()), Some(WORK.to_owned())));
        assert!(shell.leave(&work, None));
        assert_eq!(
            info(&shell),
            (Mode::Edit, WORK.to_owned(), Some(WORK.to_owned()))
        );
    }

    #[test]
    fn an_engine_replaces_the_saved_one_only_once_started_and_paired() {
        let shell = editing_home();
        let work = open(&shell, WORK);
        assert!(!shell.settle(&work, true));
        assert!(shell.started(&work));
        // Decided without waiting for the pairing.
        let (settled, first) = block_on(async {
            tokio::join!(biased; work.settled(), async { shell.settle(&work, false) })
        });
        assert!(!settled && !first);

        // Paired; what was read before that no longer counts.
        assert!(shell.settle(&work, true));
        assert!(!shell.settle(&work, true));
        assert!(!shell.settle(&work, false));
        assert!(block_on(work.settled()));

        assert!(shell.leave(&work, None));
        assert!(!shell.settle(&work, true));
        assert!(!block_on(work.settled()));
    }

    #[test]
    fn the_engine_of_this_run_is_not_remembered() {
        let (home, work) = (origin(HOME), origin(WORK));
        let shell = Shell::launcher(Some(&work), Some(home), None);
        let session = open(&shell, WORK);
        shell.started(&session);
        let saved = shell.remember(&session, |_| -> Result<(), ()> { panic!("saved") });
        assert_eq!(saved, Ok(()));
    }

    #[test]
    fn an_unreached_engine_is_not_tried_again_by_itself() {
        let home = origin(HOME);
        let shell = Shell::launcher(Some(&home), None, None);
        let slow = shell.attempt().expect("attempt");
        let latest = shell.attempt().expect("attempt");
        shell.unreached(slow);
        assert_eq!(info(&shell).0, Mode::Resume);
        shell.unreached(latest);
        assert_eq!(info(&shell).0, Mode::Failed);
    }

    #[test]
    fn a_page_loaded_again_after_a_crash_has_to_start_again() {
        let shell = Shell::launcher(None, None, None);
        assert!(matches!(shell.restart(), Restart::Launcher));
        let first = open(&shell, HOME);
        shell.started(&first);
        let Restart::Engine { session, started } = shell.restart() else {
            panic!("engine");
        };
        assert!(started);
        assert!(!first.is_open());
        assert!(shell.expire(&session));
        assert_eq!(info(&shell).0, Mode::Failed);
    }
}
