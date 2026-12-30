//! Sign-in through the vendor CLIs, and the account status probe.
//!
//! `POST /api/ai/login` `{"account_id":n,"action":"…","code":"…"?,
//! "bot_id":n?}` answers `{"phase":"waiting"|"done"|"failed","url":…,
//! "code":…}`:
//!
//! - `start` runs the CLI's own login in the account's profile directory
//!   (`codex login --device-auth`, `claude auth login --claudeai`) as a
//!   background flow owned by the calling device and waits briefly for the
//!   sign-in prompt. A waiting flow of the same device is answered again,
//!   one of another device is `conflict`. The optional `bot_id` (only here)
//!   names an existing bot whose chat the login was started from; it only
//!   lets the engine's first sign-in pick the default provider
//!   ([`data::login_succeeded`]).
//! - `poll` answers the flow of the calling device.
//! - `submit` (Claude Code only, with `code`) writes the code shown after
//!   the browser sign-in to the CLI's stdin.
//! - `cancel` stops the flow of the calling device in any phase, waits
//!   until its CLI is gone and its cleanup is done, and forgets it. It
//!   answers `done` when the login was already recorded as signed in (the
//!   login won), otherwise `failed`.
//! - `check` probes the account status again: `done` when signed in,
//!   `failed` when signed out, `conflict` while a login of the account
//!   runs. It never changes a setting.
//!
//! Only two values ever leave the CLI output: a sign-in URL on an
//! allowlisted vendor host and path (https, no user info, port, or
//! fragment; for Claude Code either the short link whose whole query is one
//! opaque request handle, or a query with a single vendor callback that
//! shows the code, never a local one) and, for Codex, the device code
//! (letters, digits, and `-`) printed alone on the line after the
//! "one-time code" line. Both live in memory only (buffers holding CLI
//! output are wiped when dropped), are shown to the device that started
//! the flow and to no other, and are dropped when the flow ends, expires
//! after [`LIFETIME`], or its device is revoked (checked every second).
//! Nothing of the CLI output, the URL, or a code is logged, stored, or put
//! in an error.
//!
//! The flow ends `done` only when the CLI exits successfully and the status
//! probe then reports the account signed in; the flow alone records that
//! result, through [`data::login_succeeded`], before it reports `done`. The
//! probe runs `codex login status` or `claude auth status --json` in the
//! profile directory with the scrubbed environment of
//! [`super::Ai::command`], so it never sees the engine's own environment.
//! However a flow ends, its CLI's whole process group is killed and reaped
//! before the end is reported.
//!
//! Every flow holds the account's profile lock, so an account cannot be
//! removed while one runs. `start` takes it exclusively (`conflict` while a
//! run, check, or other login uses the account), creates the private
//! profile directory before the CLI starts, records the account as signed
//! out without a label once the CLI has started, so an old e-mail never
//! stands for the new sign-in, and shares the lock once the prompt is shown
//! (or after five seconds). While the flow runs, the account is marked as
//! signing in ([`Ai::signing`]): runs skip it and `check` is refused, so no
//! other probe records a status (or uses up the first sign-in) mid-login.
//!
//! A login into a new profile (no directory before `start`, and the
//! account never signed in nor kept from before sign-in tracking, see
//! [`data::keeps_profile`]) that ends any other way than `done` (cancel,
//! failure, signed-out probe, expiry, revocation) erases the profile
//! directory before the end is reported, keeping the account so a retry
//! works. It waits at most [`CLEAN_WAIT`] for a run or check still using
//! the account and checks again under the exclusive lock that the account
//! never signed in; otherwise the directory stays. A login into an
//! existing profile never deletes anything.

use std::collections::HashMap;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::db::PgPool;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use zeroize::{Zeroize, Zeroizing};

use super::data::{self, Profile, Provider};
use super::{Ai, Exclusive, Hold, Process, Signer};
use crate::auth::{Auth, Kind};
use crate::events::Events;
use crate::http::{self, AppState};
use crate::{Fault, api};

/// How long a login flow and its prompt live.
pub const LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Time limit of one status probe.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest wait of an ended login of a new profile for the account's
/// other users before it erases the directory.
pub const CLEAN_WAIT: Duration = Duration::from_secs(30);
/// How long `start` waits for the sign-in prompt before answering.
const START_WAIT: Duration = Duration::from_secs(5);
/// Longest wait for a killed CLI's process group to be reaped.
const REAP_WAIT: Duration = Duration::from_secs(5);
/// How often a flow checks that its device is still active.
const RECHECK: Duration = Duration::from_secs(1);
/// Longest output line considered; longer lines are skipped.
const MAX_LINE: usize = 4096;
/// Bytes read from a CLI stream at once.
const CHUNK: usize = 4096;
/// Most output read from one login stream; more fails the flow.
const MAX_STREAM: usize = 256 * 1024;
/// Most output read from one status stream; more fails the probe.
const MAX_STATUS: usize = 64 * 1024;
/// Longest sign-in URL passed on.
const MAX_URL: usize = 2048;
/// Longest code accepted by `submit`.
const MAX_CODE: usize = 512;

/// Sign-in pages, as (host, path); queries are checked separately.
const CODEX_PAGES: &[(&str, &str)] = &[("auth.openai.com", "/codex/device")];
const CLAUDE_PAGES: &[(&str, &str)] = &[
    ("claude.ai", "/oauth/authorize"),
    ("claude.com", "/cai/oauth/authorize"),
    ("platform.claude.com", "/oauth/authorize"),
];
/// The page Claude Code 2.1.352 prints: its whole query is one opaque
/// request handle, so the vendor holds the callback.
const CLAUDE_SHORT: &[(&str, &str)] = &[("claude.ai", "/oauth/authorize")];
/// Length bounds of that handle.
const MIN_HANDLE: usize = 16;
const MAX_HANDLE: usize = 256;
/// Where Claude Code's manual sign-in shows the code to paste.
const CLAUDE_CALLBACKS: &[(&str, &str)] = &[("platform.claude.com", "/oauth/code/callback")];
/// Codex prints its device code alone on the first non-blank line after
/// the line holding this phrase.
const CODE_CUE: &str = "one-time code";
/// Longest device code passed on.
const MAX_DEVICE_CODE: usize = 32;

/// Login flows in memory, at most one per account.
#[derive(Clone, Default)]
pub struct Logins {
    flows: Arc<Mutex<HashMap<i64, Flow>>>,
}

/// A login flow. Dropping it (with `stop`) ends its task, which still
/// kills the CLI and cleans up.
struct Flow {
    device: i64,
    started: Instant,
    prompt: watch::Receiver<Prompt>,
    /// Codes for the CLI's stdin; `None` for Codex.
    submit: Option<mpsc::Sender<Zeroizing<String>>>,
    /// Closed when the flow is dropped, which stops it.
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Waiting,
    Done,
    Failed,
}

/// The answer of every action; `url` and `code` only while waiting.
#[derive(Clone, Serialize)]
struct Prompt {
    phase: Phase,
    url: Option<String>,
    code: Option<String>,
}

impl Drop for Prompt {
    fn drop(&mut self) {
        self.url.zeroize();
        self.code.zeroize();
    }
}

impl Prompt {
    fn ended(phase: Phase) -> Self {
        Self {
            phase,
            url: None,
            code: None,
        }
    }

    /// Whether the whole sign-in prompt of `provider` is known.
    fn shown(&self, provider: Provider) -> bool {
        self.url.is_some() && (provider != Provider::Codex || self.code.is_some())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    account_id: i64,
    action: Action,
    code: Option<String>,
    bot_id: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Start,
    Poll,
    Cancel,
    Check,
    Submit,
}

/// `POST /api/ai/login`.
pub(crate) async fn handle(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let body: LoginRequest = match api::read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let code = body.code.map(Zeroizing::new);
    match state
        .logins
        .act(
            &state,
            device,
            body.account_id,
            body.action,
            code,
            body.bot_id,
        )
        .await
    {
        Ok(prompt) => api::respond(StatusCode::OK, &prompt),
        Err(fault) => http::fault(fault),
    }
}

impl Logins {
    async fn act(
        &self,
        state: &AppState,
        device: i64,
        account: i64,
        action: Action,
        code: Option<Zeroizing<String>>,
        bot: Option<i64>,
    ) -> Result<Prompt, Fault> {
        if account <= 0
            || code.is_some() != (action == Action::Submit)
            || bot.is_some_and(|bot| action != Action::Start || bot <= 0)
        {
            return Err(Fault::Invalid);
        }
        self.expire();
        match action {
            Action::Start => self.start(state, device, account, bot).await,
            Action::Poll => self.owned(device, account, |flow| Ok(flow.prompt.borrow().clone())),
            Action::Cancel => self.cancel(device, account).await,
            Action::Submit => {
                let code = code.ok_or(Fault::Invalid)?;
                if code.is_empty()
                    || code.len() > MAX_CODE
                    || !code.bytes().all(|byte| byte.is_ascii_graphic())
                {
                    return Err(Fault::Invalid);
                }
                self.owned(device, account, |flow| {
                    let submit = flow.submit.as_ref().ok_or(Fault::Invalid)?;
                    if flow.prompt.borrow().phase != Phase::Waiting {
                        return Err(Fault::Conflict);
                    }
                    submit.try_send(code).map_err(|_| Fault::Conflict)?;
                    Ok(flow.prompt.borrow().clone())
                })
            }
            Action::Check => {
                let _hold = state.ai.hold(account).await;
                // Only the login itself records its outcome.
                if state.ai.signing_in(account) {
                    return Err(Fault::Conflict);
                }
                let profile = data::profile(&state.pool, account).await?;
                let phase = if signed_in(&state.ai, &state.pool, &profile).await? {
                    Phase::Done
                } else {
                    Phase::Failed
                };
                Ok(Prompt::ended(phase))
            }
        }
    }

    async fn start(
        &self,
        state: &AppState,
        device: i64,
        account: i64,
        bot: Option<i64>,
    ) -> Result<Prompt, Fault> {
        if let Some(bot) = bot
            && !bot_exists(&state.pool, bot).await?
        {
            return Err(Fault::Invalid);
        }
        if let Some(prompt) = self.waiting(device, account)? {
            return Ok(prompt);
        }
        // Exclusive until the CLI shows its prompt, by which time it has
        // dropped the old login: no run, check, or other login of this
        // account overlaps with replacing the signed-in identity.
        let exclusive = state.ai.exclusive(account)?;
        // The account may have been removed before the lock was taken.
        let profile = data::profile(&state.pool, account).await?;
        // Decided before anything is created: only a directory this login
        // creates, of an account that never held a login, may be erased.
        let fresh = !state.ai.profile_exists(&profile)?
            && !data::keeps_profile(&state.pool, account).await?;
        let signer = state.ai.signing(&exclusive);
        let child = match launch(state, &profile).await {
            Ok(child) => child,
            Err(fault) => {
                if fresh {
                    // Best effort; the account stays either way.
                    let _ = state.ai.erase(&exclusive, &profile).await;
                }
                return Err(fault);
            }
        };
        let (prompt, mut answer) = watch::channel(Prompt::ended(Phase::Waiting));
        let (submit, codes) = mpsc::channel(1);
        let (stop, stopped) = oneshot::channel();
        let started = Instant::now();
        let provider = profile.provider;
        let run = Run {
            ai: state.ai.clone(),
            pool: state.pool.clone(),
            auth: state.auth.clone(),
            events: state.events.clone(),
            device,
            bot,
            scanner: Scanner::new(profile.provider),
            profile,
            fresh,
            prompt,
            codes,
            exclusive: Some(exclusive),
            _hold: None,
            _signer: Some(signer),
        };
        let task = tokio::spawn(run.drive(child, started + LIFETIME, stopped));
        let flow = Flow {
            device,
            started,
            prompt: answer.clone(),
            submit: (provider == Provider::Claude).then_some(submit),
            stop,
            task,
        };
        // The account lock keeps any other flow of this account from
        // running, so this replaces only an ended one.
        self.lock().insert(account, flow);
        let ready = |prompt: &Prompt| prompt.phase != Phase::Waiting || prompt.shown(provider);
        // Answering without the prompt is fine; the device polls for it.
        let _ = tokio::time::timeout(START_WAIT, answer.wait_for(ready)).await;
        let prompt = answer.borrow().clone();
        Ok(prompt)
    }

    /// Stops and forgets the flow of `device`, once its task has ended.
    async fn cancel(&self, device: i64, account: i64) -> Result<Prompt, Fault> {
        let flow = {
            let mut flows = self.lock();
            let owner = flows.get(&account).ok_or(Fault::Conflict)?.device;
            if owner != device {
                return Err(Fault::Forbidden);
            }
            flows.remove(&account).ok_or(Fault::Conflict)?
        };
        let Flow {
            prompt, stop, task, ..
        } = flow;
        drop(stop);
        // The task kills the CLI, records nothing new, and erases a new
        // profile before it ends; a panic leaves the phase unsettled.
        let _ = task.await;
        let phase = match prompt.borrow().phase {
            Phase::Done => Phase::Done,
            _ => Phase::Failed,
        };
        Ok(Prompt::ended(phase))
    }

    /// The prompt of a waiting flow of `device`; another device's waiting
    /// flow is a conflict.
    fn waiting(&self, device: i64, account: i64) -> Result<Option<Prompt>, Fault> {
        let flows = self.lock();
        match flows.get(&account) {
            Some(flow) if flow.prompt.borrow().phase == Phase::Waiting => {
                if flow.device == device {
                    Ok(Some(flow.prompt.borrow().clone()))
                } else {
                    Err(Fault::Conflict)
                }
            }
            _ => Ok(None),
        }
    }

    /// Runs `act` on the flow of `account` if `device` started it.
    fn owned<T>(
        &self,
        device: i64,
        account: i64,
        act: impl FnOnce(&Flow) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let flows = self.lock();
        let flow = flows.get(&account).ok_or(Fault::Conflict)?;
        if flow.device != device {
            return Err(Fault::Forbidden);
        }
        act(flow)
    }

    /// The device that started the flow of `account`, if there is one.
    pub(super) fn starter(&self, account: i64) -> Option<i64> {
        self.lock().get(&account).map(|flow| flow.device)
    }

    /// Forgets flows older than [`LIFETIME`], stopping any still running.
    fn expire(&self) {
        self.lock()
            .retain(|_, flow| flow.started.elapsed() < LIFETIME);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Flow>> {
        // The map stays consistent even if a holder panicked.
        self.flows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

async fn bot_exists(pool: &PgPool, bot: i64) -> Result<bool, Fault> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.bots WHERE id = $1)")
            .bind(bot)
            .fetch_one(pool)
            .await?,
    )
}

/// Starts the login CLI of `profile` in its private profile directory
/// (created first: Codex refuses a missing `CODEX_HOME`) and records the
/// account as signed out without a label.
async fn launch(state: &AppState, profile: &Profile) -> Result<Process, Fault> {
    let mut command = state.ai.command(profile)?;
    let stdin = match profile.provider {
        Provider::Codex => {
            command.args(["login", "--device-auth"]);
            Stdio::null()
        }
        Provider::Claude => {
            command.args(["auth", "login", "--claudeai"]);
            Stdio::piped()
        }
    };
    command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = super::spawn(command)?;
    // The old account label must not outlive a new sign-in, which may be
    // another vendor account; until it ends the account counts as signed
    // out. A refused start changes nothing.
    data::checked(&state.pool, profile.id, false, None).await?;
    Ok(child)
}

/// One running login, owned by its background task.
struct Run {
    ai: Ai,
    pool: PgPool,
    auth: Auth,
    events: Events,
    device: i64,
    /// The bot whose chat started the login, if any.
    bot: Option<i64>,
    profile: Profile,
    /// Whether this login created the profile directory of an account
    /// that never held a login; see the module documentation.
    fresh: bool,
    prompt: watch::Sender<Prompt>,
    codes: mpsc::Receiver<Zeroizing<String>>,
    scanner: Scanner,
    /// The account lock: exclusive until the prompt is shown or
    /// [`START_WAIT`] passed, then shared.
    exclusive: Option<Exclusive>,
    _hold: Option<Hold>,
    /// Marks the account as signing in until the flow has ended.
    _signer: Option<Signer>,
}

impl Run {
    async fn drive(
        mut self,
        mut child: Process,
        deadline: Instant,
        mut stopped: oneshot::Receiver<()>,
    ) {
        let share_at = Instant::now() + START_WAIT;
        let outcome = {
            let attempt = async {
                if !self.follow(&mut child, share_at).await? {
                    return Ok(None);
                }
                let probed = status(&self.ai, &self.profile).await?;
                Ok::<_, Fault>(Some(probed))
            };
            tokio::select! {
                outcome = tokio::time::timeout_at(deadline, attempt) => {
                    outcome.unwrap_or(Err(Fault::Unavailable))
                }
                // Cancelled, expired, or forgotten.
                _ = &mut stopped => Err(Fault::Conflict),
            }
        };
        // Whatever the CLI started goes with it, before anything is erased
        // or reported.
        let _ = child.start_kill();
        let _ = tokio::time::timeout(REAP_WAIT, child.wait()).await;
        drop(child);
        let phase = match outcome {
            Ok(Some((true, label))) => self.record(label.as_deref()).await,
            Ok(Some((false, _))) => {
                if let Err(fault) = data::checked(&self.pool, self.profile.id, false, None).await {
                    self.log(fault);
                }
                Phase::Failed
            }
            Ok(None) => Phase::Failed,
            Err(fault) => {
                self.log(fault);
                Phase::Failed
            }
        };
        // Released before the end is reported, so a retry can start at once.
        let exclusive = self.exclusive.take();
        self._hold = None;
        if phase != Phase::Done && self.fresh {
            self.clean(exclusive).await;
        } else {
            drop(exclusive);
        }
        self._signer = None;
        self.prompt.send_replace(Prompt::ended(phase));
    }

    /// Records a signed-in result as the login's success, announcing a
    /// changed default provider.
    async fn record(&self, label: Option<&str>) -> Phase {
        // The CLI can exit before the next recheck, and the final probe
        // can outlive a suspension or device revocation.
        if let Err(fault) = self.auth.check(self.device, Kind::Device).await {
            self.log(fault);
            return Phase::Failed;
        }
        match data::login_succeeded(&self.pool, self.device, self.bot, &self.profile, label).await {
            Ok(switched) => {
                if switched {
                    self.events.notify();
                }
                Phase::Done
            }
            Err(fault) => {
                self.log(fault);
                // The commit may have landed before its answer was lost.
                if self.fresh && data::keeps_profile(&self.pool, self.profile.id).await == Ok(true)
                {
                    self.events.notify();
                    Phase::Done
                } else {
                    Phase::Failed
                }
            }
        }
    }

    /// Erases the profile directory this login created, unless the account
    /// has held a login meanwhile or is still in use after [`CLEAN_WAIT`].
    async fn clean(&self, exclusive: Option<Exclusive>) {
        let cleaned = async {
            let lock = match exclusive {
                Some(lock) => lock,
                None => self.ai.claim(self.profile.id, CLEAN_WAIT).await?,
            };
            match data::keeps_profile(&self.pool, self.profile.id).await {
                Ok(false) => self.ai.erase(&lock, &self.profile).await,
                // Removed meanwhile, which erased the directory.
                Ok(true) | Err(Fault::Invalid) => Ok(()),
                Err(fault) => Err(fault),
            }
        };
        if let Err(fault) = cleaned.await {
            tracing::warn!(
                ai.account = self.profile.id,
                fault = fault.code(),
                "ai login kept a new profile"
            );
        }
    }

    fn log(&self, fault: Fault) {
        tracing::info!(
            ai.account = self.profile.id,
            fault = fault.code(),
            "ai login ended"
        );
    }

    /// Follows the CLI until it exits; whether it exited successfully.
    async fn follow(&mut self, child: &mut Process, share_at: Instant) -> Result<bool, Fault> {
        let mut stdin = child.stdin().take();
        let mut out = Lines::new(child.stdout().take().ok_or(Fault::Unavailable)?);
        let mut err = Lines::new(child.stderr().take().ok_or(Fault::Unavailable)?);
        let mut recheck = tokio::time::interval(RECHECK);
        let status = loop {
            tokio::select! {
                line = out.next(), if !out.done => {
                    if let Some(line) = line? {
                        self.scan(&line, true);
                    }
                }
                line = err.next(), if !err.done => {
                    if let Some(line) = line? {
                        self.scan(&line, false);
                    }
                }
                Some(code) = self.codes.recv() => {
                    feed(stdin.as_mut().ok_or(Fault::Invalid)?, &code).await?;
                }
                _ = recheck.tick() => {
                    self.auth.check(self.device, Kind::Device).await?;
                }
                () = tokio::time::sleep_until(share_at), if self.exclusive.is_some() => {
                    self.share();
                }
                status = child.wait() => break status.map_err(|_| Fault::Unavailable)?,
            }
        };
        drop(stdin);
        Ok(status.success())
    }

    /// Adds what `line` reveals of the sign-in prompt.
    fn scan(&mut self, line: &str, stdout: bool) {
        let (url, code) = self.scanner.scan(line, stdout);
        self.prompt.send_if_modified(|prompt| {
            let mut changed = false;
            if prompt.code.is_none()
                && let Some(code) = code
            {
                prompt.code = Some(code);
                changed = true;
            }
            if prompt.url.is_none()
                && let Some(url) = url
            {
                prompt.url = Some(url);
                changed = true;
            }
            changed
        });
        if self.prompt.borrow().shown(self.profile.provider) {
            self.share();
        }
    }

    /// Lets runs and checks of the account proceed alongside the login.
    fn share(&mut self) {
        if let Some(exclusive) = self.exclusive.take() {
            self._hold = Some(exclusive.downgrade());
        }
    }
}

/// Finds the sign-in URL and, for Codex, the device code in CLI output.
struct Scanner {
    provider: Provider,
    /// Whether the next non-blank line holds the Codex device code.
    cued: bool,
}

impl Scanner {
    fn new(provider: Provider) -> Self {
        Self {
            provider,
            cued: false,
        }
    }

    /// The first allowlisted URL of `line` and, for Codex on standard
    /// output, the device code.
    fn scan(&mut self, line: &str, stdout: bool) -> (Option<String>, Option<String>) {
        let line = Zeroizing::new(plain(line));
        let codex = self.provider == Provider::Codex && stdout;
        let code = if codex && std::mem::take(&mut self.cued) {
            let mut tokens = line.split_whitespace();
            match (tokens.next(), tokens.next()) {
                // Still waiting for the first non-blank line.
                (None, _) => {
                    self.cued = true;
                    None
                }
                (Some(token), None) => device_code(token).then(|| token.to_owned()),
                _ => None,
            }
        } else {
            None
        };
        if codex && line.contains(CODE_CUE) {
            self.cued = true;
        }
        let url = line.split_whitespace().find_map(|token| {
            let token = token.trim_matches(|c: char| "<>()[]{}\"'`,;.!".contains(c));
            sign_in_url(self.provider, token)
        });
        (url, code)
    }
}

async fn feed(stdin: &mut ChildStdin, code: &str) -> Result<(), Fault> {
    let mut line = Zeroizing::new(Vec::with_capacity(code.len() + 1));
    line.extend_from_slice(code.as_bytes());
    line.push(b'\n');
    stdin
        .write_all(&line)
        .await
        .map_err(|_| Fault::Unavailable)?;
    stdin.flush().await.map_err(|_| Fault::Unavailable)
}

/// Whether `profile` is signed in, by the CLI's own status command, and
/// records the answer. The caller holds the profile lock, and no login of
/// the account runs ([`Ai::signing_in`]).
pub(super) async fn signed_in(ai: &Ai, pool: &PgPool, profile: &Profile) -> Result<bool, Fault> {
    let (signed_in, label) = status(ai, profile).await?;
    data::checked(pool, profile.id, signed_in, label.as_deref()).await?;
    Ok(signed_in)
}

/// Probe under the profile lock without publishing a change to the account.
pub(super) async fn status(ai: &Ai, profile: &Profile) -> Result<(bool, Option<String>), Fault> {
    tokio::time::timeout(PROBE_TIMEOUT, probe(ai, profile))
        .await
        .map_err(|_| Fault::Unavailable)?
}

async fn probe(ai: &Ai, profile: &Profile) -> Result<(bool, Option<String>), Fault> {
    let mut command = ai.command(profile)?;
    match profile.provider {
        Provider::Codex => command.args(["login", "status"]),
        Provider::Claude => command.args(["auth", "status", "--json"]),
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = super::spawn(command)?;
    let stdout = child.stdout().take().ok_or(Fault::Unavailable)?;
    let stderr = child.stderr().take().ok_or(Fault::Unavailable)?;
    let (out, err) = tokio::join!(read_bounded(stdout), read_bounded(stderr));
    let (out, err) = (out?, err?);
    let status = child.wait().await.map_err(|_| Fault::Unavailable)?;
    match profile.provider {
        Provider::Codex => codex_status(status, &out, &err).map(|signed_in| (signed_in, None)),
        _ => claude_status(status, &out),
    }
}

/// `codex login status`: exit 0 with "Logged in …" or "API key configured
/// …", or exit 1 with exactly "Not logged in", on either stream.
fn codex_status(status: ExitStatus, out: &[u8], err: &[u8]) -> Result<bool, Fault> {
    let text = Zeroizing::new(
        [out, err]
            .iter()
            .map(|bytes| std::str::from_utf8(bytes).map(str::trim))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Fault::Unavailable)?
            .concat(),
    );
    match status.code() {
        Some(0) if text.starts_with("Logged in") || text.starts_with("API key configured") => {
            Ok(true)
        }
        Some(1) if *text == "Not logged in" => Ok(false),
        _ => Err(Fault::Unavailable),
    }
}

/// `claude auth status --json`: one object whose `loggedIn` is a boolean;
/// signed in also needs exit 0. The label is its `email`, if any.
fn claude_status(status: ExitStatus, out: &[u8]) -> Result<(bool, Option<String>), Fault> {
    #[derive(Deserialize)]
    struct Status {
        #[serde(rename = "loggedIn")]
        logged_in: bool,
        email: Option<String>,
    }
    let parsed: Status = serde_json::from_slice(out).map_err(|_| Fault::Unavailable)?;
    match (parsed.logged_in, status.success()) {
        (true, true) => Ok((true, parsed.email)),
        (true, false) => Err(Fault::Unavailable),
        (false, _) => Ok((false, None)),
    }
}

/// All of a status stream, at most [`MAX_STATUS`] bytes, in a buffer sized
/// up front so no copy is left behind unwiped.
async fn read_bounded(reader: impl AsyncRead + Unpin) -> Result<Zeroizing<Vec<u8>>, Fault> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_STATUS + 64));
    reader
        .take(MAX_STATUS as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| Fault::Unavailable)?;
    if bytes.len() > MAX_STATUS {
        return Err(Fault::Unavailable);
    }
    Ok(bytes)
}

/// Lines of a CLI stream, split at `\n` or `\r`, at most [`MAX_LINE`]
/// bytes each (longer ones are skipped) and [`MAX_STREAM`] bytes in total.
/// A partial last line (such as a prompt waiting for input) is returned only
/// when the stream ends. Its buffers are wiped when dropped.
struct Lines<R> {
    reader: R,
    /// Sized up front for the longest line plus one read, so it never moves.
    buf: Zeroizing<Vec<u8>>,
    total: usize,
    skipping: bool,
    done: bool,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            buf: Zeroizing::new(Vec::with_capacity(MAX_LINE + CHUNK + 1)),
            total: 0,
            skipping: false,
            done: false,
        }
    }

    /// The next complete line, or `None` once the stream ended. Cancel
    /// safe: the only await point is a read whose data is kept.
    async fn next(&mut self) -> Result<Option<Zeroizing<String>>, Fault> {
        loop {
            if let Some(end) = self.buf.iter().position(|&b| b == b'\n' || b == b'\r') {
                let line = Zeroizing::new(self.buf.drain(..=end).collect::<Vec<u8>>());
                if std::mem::take(&mut self.skipping) {
                    continue;
                }
                return Ok(Some(text(&line[..end])));
            }
            if self.buf.len() > MAX_LINE {
                self.buf.clear();
                self.skipping = true;
            }
            let mut chunk = Zeroizing::new([0_u8; CHUNK]);
            let read = self
                .reader
                .read(&mut chunk[..])
                .await
                .map_err(|_| Fault::Unavailable)?;
            if read == 0 {
                self.done = true;
                let rest = (!self.buf.is_empty() && !self.skipping).then(|| text(&self.buf));
                self.buf.clear();
                return Ok(rest);
            }
            self.total += read;
            if self.total > MAX_STREAM {
                return Err(Fault::Unavailable);
            }
            self.buf.extend_from_slice(&chunk[..read]);
        }
    }
}

fn text(bytes: &[u8]) -> Zeroizing<String> {
    Zeroizing::new(String::from_utf8_lossy(bytes).into_owned())
}

/// `line` without terminal escape sequences; other control characters
/// become spaces.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameters up to a final byte.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC (also hyperlinks): up to BEL or ESC \.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                // Other escapes are two characters long.
                _ => {}
            },
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// `token` as an allowlisted sign-in URL of `provider`, re-serialized.
fn sign_in_url(provider: Provider, token: &str) -> Option<String> {
    if token.len() > MAX_URL {
        return None;
    }
    let url = url::Url::parse(token).ok()?;
    let pages = match provider {
        Provider::Codex => CODEX_PAGES,
        Provider::Claude => CLAUDE_PAGES,
    };
    if !vendor(&url, pages) {
        return None;
    }
    let mut redirects = url
        .query_pairs()
        .filter(|(key, _)| key == "redirect_uri")
        .map(|(_, value)| url::Url::parse(&value).is_ok_and(|uri| vendor(&uri, CLAUDE_CALLBACKS)));
    let query = match provider {
        // The device page takes no parameters.
        Provider::Codex => url.query().is_none(),
        // The short link: the vendor holds the whole request, callback
        // included, behind one opaque handle.
        _ if vendor(&url, CLAUDE_SHORT) && url.query().is_some_and(request_handle) => true,
        // Exactly one redirect, to a vendor page showing the code; the
        // automatic flow's local callback cannot work from another device.
        _ => redirects.next() == Some(true) && redirects.next().is_none(),
    };
    query.then(|| url.into())
}

/// A whole query that is one opaque request handle: URL-safe base64
/// characters only, so no parameter, callback, or second value.
fn request_handle(query: &str) -> bool {
    (MIN_HANDLE..=MAX_HANDLE).contains(&query.len())
        && query
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// An https URL on one of `pages`, without user info, port, or fragment.
fn vendor(url: &url::Url, pages: &[(&str, &str)]) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && url
            .host_str()
            .is_some_and(|host| pages.contains(&(host, url.path())))
}

/// A Codex device code: its format is the service's, so only the
/// characters and length are checked.
fn device_code(token: &str) -> bool {
    (4..=MAX_DEVICE_CODE).contains(&token.len())
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    fn exit(code: i32) -> ExitStatus {
        ExitStatus::from_raw(code << 8)
    }

    #[test]
    fn strips_terminal_escapes() {
        assert_eq!(
            plain("\u{1b}[1;32mhttps://a.example/x\u{1b}[0m\tok"),
            "https://a.example/x ok"
        );
        assert_eq!(
            plain("\u{1b}]8;;https://b.example\u{1b}\\link\u{1b}]8;;\u{7} end"),
            "link end"
        );
    }

    #[test]
    fn accepts_only_vendor_sign_in_pages() {
        assert_eq!(
            sign_in_url(Provider::Codex, "https://auth.openai.com/codex/device").as_deref(),
            Some("https://auth.openai.com/codex/device")
        );
        let manual = "https://claude.com/cai/oauth/authorize?code=true&client_id=c\
                      &redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback&state=s";
        assert!(sign_in_url(Provider::Claude, manual).is_some());
        let callback = "redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback";
        let long = format!("https://claude.ai/oauth/authorize?code=true&{callback}");
        assert!(sign_in_url(Provider::Claude, &long).is_some());
        // The pinned CLI's short link: one opaque handle as the whole query.
        let handle = "Ab9_-".repeat(9);
        let short = format!("https://claude.ai/oauth/authorize?{handle}");
        assert_eq!(
            sign_in_url(Provider::Claude, &short).as_deref(),
            Some(short.as_str())
        );
        for bad in [
            "http://auth.openai.com/codex/device",
            "https://auth.openai.com:8443/codex/device",
            "https://user@auth.openai.com/codex/device",
            "https://auth.openai.com/codex/device#x",
            "https://auth.openai.com/codex/device?next=https://evil.example",
            "https://auth.openai.com.evil.example/codex/device",
            "https://auth.openai.com/other",
        ] {
            assert_eq!(sign_in_url(Provider::Codex, bad), None, "{bad}");
        }
        for bad in [
            "https://claude.com/cai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A5555%2Fcallback",
            "https://claude.com/cai/oauth/authorize?client_id=c",
            "https://claude.com/cai/oauth/authorize?redirect_uri=https%3A%2F%2Fevil.example%2Foauth%2Fcode%2Fcallback",
            "https://claude.ai/oauth/authorize?redirect_uri=https%3A%2F%2Fconsole.example%2Foauth%2Fcode%2Fcallback",
            "https://evil.example/oauth/authorize?redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback",
            "https://auth.openai.com/codex/device",
            "https://claude.ai/oauth/authorize",
        ] {
            assert_eq!(sign_in_url(Provider::Claude, bad), None, "{bad}");
        }
        let short_bad = [
            // Too short, too long, or not one bare handle.
            format!("https://claude.ai/oauth/authorize?{}", &handle[..15]),
            format!("https://claude.ai/oauth/authorize?{}", "a".repeat(257)),
            format!("https://claude.ai/oauth/authorize?{handle}="),
            format!("https://claude.ai/oauth/authorize?{handle}&x"),
            format!("https://claude.ai/oauth/authorize?{handle}.x"),
            format!("https://claude.ai/oauth/authorize?{handle}%2F"),
            format!("https://claude.ai/oauth/authorize?{handle}#x"),
            format!("https://claude.ai:444/oauth/authorize?{handle}"),
            format!("https://claude.ai/oauth/authorize/?{handle}"),
            // Only the claude.ai page uses the short form.
            format!("https://claude.com/cai/oauth/authorize?{handle}"),
            format!("https://platform.claude.com/oauth/authorize?{handle}"),
            format!("https://claude.ai.evil.example/oauth/authorize?{handle}"),
        ];
        for bad in &short_bad {
            assert_eq!(sign_in_url(Provider::Claude, bad), None, "{bad}");
        }
        assert_eq!(sign_in_url(Provider::Codex, &short), None);
    }

    /// The output shapes of the pinned CLIs, with placeholder values.
    #[test]
    fn scans_the_pinned_prompts() {
        let handle = "Ab9_-".repeat(9);
        let link = format!("https://claude.ai/oauth/authorize?{handle}");
        let mut claude = Scanner::new(Provider::Claude);
        let mut found = Vec::new();
        for line in [
            "Opening browser to sign in…",
            "If the browser didn't open, visit:",
            link.as_str(),
            "Paste code here if prompted > ",
        ] {
            found.push(claude.scan(line, true));
        }
        assert_eq!(
            found,
            [
                (None, None),
                (None, None),
                (Some(link.clone()), None),
                (None, None)
            ]
        );

        let code = "WXYZ-98765";
        let mut codex = Scanner::new(Provider::Codex);
        let mut urls = Vec::new();
        let mut codes = Vec::new();
        for line in [
            "Welcome to Codex [v0.179.0]".to_owned(),
            "Follow these steps to sign in with ChatGPT using device code authorization:"
                .to_owned(),
            "1. Open this link in your browser and sign in to your account".to_owned(),
            "   \u{1b}[94mhttps://auth.openai.com/codex/device\u{1b}[0m".to_owned(),
            String::new(),
            "2. Enter this one-time code \u{1b}[90m(expires in 15 minutes)\u{1b}[0m".to_owned(),
            format!("   \u{1b}[94m{code}\u{1b}[0m"),
            String::new(),
            "Continue only if you started this login in Codex. If a website or another \
             person gave you this code, cancel."
                .to_owned(),
        ] {
            let (url, found) = codex.scan(&line, true);
            urls.extend(url);
            codes.extend(found);
        }
        assert_eq!(urls, ["https://auth.openai.com/codex/device"]);
        assert_eq!(codes, [code]);
        // The code counts only on standard output.
        let mut codex = Scanner::new(Provider::Codex);
        assert_eq!(codex.scan("Enter this one-time code", false), (None, None));
        assert_eq!(codex.scan(code, false), (None, None));
    }

    #[tokio::test]
    async fn lines_hold_back_an_unfinished_prompt() {
        let mut input: &[u8] = b"visit:\r\nnext\nPaste code here > ";
        let mut lines = Lines::new(&mut input);
        let mut seen = Vec::new();
        while let Some(line) = lines.next().await.expect("readable") {
            seen.push(line.to_string());
        }
        // The partial prompt comes only at the end of the stream.
        assert_eq!(seen, ["visit:", "", "next", "Paste code here > "]);
        // A line still unfinished past the limit is skipped whole.
        let long = [vec![b'x'; 3 * MAX_LINE], b"\nok\n".to_vec()].concat();
        let mut input = long.as_slice();
        let mut lines = Lines::new(&mut input);
        let next = lines.next().await.expect("readable");
        assert_eq!(next.as_deref().map(String::as_str), Some("ok"));
    }

    #[test]
    fn recognizes_device_codes() {
        assert!(device_code("ABCD-12345"));
        assert!(device_code("wxyz9"));
        for bad in [
            "ABC",
            "ABCD 1234",
            "ABCD_1234",
            "https://x",
            &"A".repeat(33),
        ] {
            assert!(!device_code(bad), "{bad}");
        }
    }

    #[test]
    fn parses_status_strictly() {
        assert_eq!(
            codex_status(exit(0), b"", b"Logged in using ChatGPT\n"),
            Ok(true)
        );
        assert_eq!(codex_status(exit(1), b"", b"Not logged in\n"), Ok(false));
        assert_eq!(
            codex_status(exit(0), b"", b"API key configured - ****"),
            Ok(true)
        );
        assert_eq!(
            codex_status(exit(1), b"", b"Error checking login status: x"),
            Err(Fault::Unavailable)
        );
        assert_eq!(
            codex_status(exit(0), b"", b"Not logged in"),
            Err(Fault::Unavailable)
        );
        assert_eq!(
            codex_status(exit(1), b"", b"Logged in"),
            Err(Fault::Unavailable)
        );
        assert_eq!(codex_status(exit(2), b"", b""), Err(Fault::Unavailable));

        let signed_in =
            br#"{"loggedIn": true, "authMethod": "claude.ai", "email": "a@example.com"}"#;
        assert_eq!(
            claude_status(exit(0), signed_in),
            Ok((true, Some("a@example.com".to_owned())))
        );
        assert_eq!(claude_status(exit(1), signed_in), Err(Fault::Unavailable));
        let signed_out = br#"{"loggedIn": false, "authMethod": "none", "email": "x@example.com"}"#;
        assert_eq!(claude_status(exit(1), signed_out), Ok((false, None)));
        for bad in [&b""[..], b"Not logged in", br#"{"loggedIn":"yes"}"#, b"[]"] {
            assert_eq!(claude_status(exit(0), bad), Err(Fault::Unavailable));
        }
    }
}
