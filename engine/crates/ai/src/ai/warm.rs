//! One-use CLI starts for the next direct turn, whatever starts it. Nothing from a running
//! protocol is pooled. Until checkout there is no handshake, prompt, or
//! helper socket. The idle child owns neither a turn nor a profile lock.

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::{self, JoinHandle};
use tokio::time::{Instant, sleep_until};

use super::data::{Attempt, Profile, Provider};
use super::helper::{Active, Helper};
use super::{Ai, Process, Settings, Turn, claude, codex};
use crate::Fault;

/// Count launches too, across all workspaces. Never queue speculative work.
pub(super) static SLOTS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(2)));
const LIFETIME: Duration = Duration::from_secs(180);

/// Each workspace has its own entries, even when account numbers repeat.
#[derive(Clone, Default)]
pub struct Pool(Arc<Mutex<Vec<Entry>>>);

struct Key {
    settings: Arc<Settings>,
    dir: String,
    bot: i64,
    session: i64,
    attempt: Attempt,
    remote: String,
    web: bool,
    painter: Option<i64>,
}

impl Key {
    fn matches(&self, ai: &Ai, profile: &Profile, bot: i64, turn: &Turn<'_>) -> bool {
        !turn.unsaved()
            && Arc::ptr_eq(&self.settings, &ai.settings)
            && self.bot == bot
            && self.dir == profile.dir
            && self.attempt.provider == profile.provider
            && self.attempt.account_id == profile.id
            && self.attempt.model == turn.model
            && self.attempt.effort.as_deref() == turn.effort
            && self.attempt.fast == turn.fast
            && self.web == turn.web
            && self.painter == turn.painter
            && turn.resume == Some(self.remote.as_str())
    }
}

struct Entry {
    key: Key,
    expires: Instant,
    child: Process,
    helper: Helper,
    _slot: OwnedSemaphorePermit,
    watch: Watch,
}

impl Entry {
    /// A protocol child must wait silently for initialize. Discard even a
    /// live child with unsolicited output: it cannot belong to a new turn.
    fn waiting(&mut self, cx: &mut Context<'_>) -> bool {
        Instant::now() < self.expires
            && matches!(self.child.try_wait(), Ok(None))
            && self.child.stdout().as_mut().is_some_and(|stdout| {
                Pin::new(stdout)
                    .poll_read(cx, &mut ReadBuf::new(&mut [0]))
                    .is_pending()
            })
    }
}

struct Watch(JoinHandle<()>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Wake on output, EOF, or expiry. Only the pool owns the process and its
/// helper, so closing the workspace or evicting an account drops both
/// synchronously. An old watcher can never remove a replacement.
async fn watch(pool: Weak<Mutex<Vec<Entry>>>, expires: Instant) {
    let deadline = sleep_until(expires);
    tokio::pin!(deadline);
    poll_fn(|cx| {
        let Some(pool) = pool.upgrade() else {
            return Poll::Ready(());
        };
        let mut entries = pool.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(index) = entries.iter().position(|e| e.watch.0.id() == task::id()) else {
            return Poll::Ready(());
        };
        if deadline.as_mut().poll(cx).is_pending() && entries[index].waiting(cx) {
            return Poll::Pending;
        }
        entries.swap_remove(index);
        Poll::Ready(())
    })
    .await;
}

impl Pool {
    fn entries(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Called under the exclusive profile lock before login or removal.
    /// Preparing and checking out both happen under a shared profile lock.
    pub(super) fn evict(&self, account: i64) {
        self.entries()
            .retain(|e| e.key.attempt.account_id != account);
    }

    pub(super) fn evict_bot(&self, bot: i64) {
        self.entries().retain(|e| e.key.bot != bot);
    }

    fn put(
        &self,
        key: Key,
        child: Process,
        helper: Helper,
        slot: OwnedSemaphorePermit,
        expires: Instant,
    ) {
        let mut entries = self.entries();
        entries.retain(|e| e.key.session != key.session);
        entries.push(Entry {
            key,
            expires,
            child,
            helper,
            _slot: slot,
            watch: Watch(tokio::spawn(watch(Arc::downgrade(&self.0), expires))),
        });
    }

    fn take(&self, session: i64) -> Option<Entry> {
        let mut entries = self.entries();
        let index = entries.iter().position(|e| e.key.session == session)?;
        Some(entries.swap_remove(index))
    }
}

impl Ai {
    /// The caller has saved the completed turn, checked the preference and
    /// resolved Fast mode, web access and whether the CLI makes pictures
    /// itself. A failed start never changes that turn's result.
    pub(super) fn prepare_next(
        &self,
        profile: &Profile,
        bot: i64,
        session: i64,
        attempt: &Attempt,
        remote: &str,
        (web, painter): (bool, Option<i64>),
    ) {
        let Ok(slot) = self.settings.spares.clone().try_acquire_owned() else {
            return;
        };
        let expires = Instant::now() + LIFETIME;
        let Ok(helper) = Helper::prepare(bot, session) else {
            return;
        };
        let run = Some((attempt.model.as_str(), attempt.fast));
        let Ok(command) = self.build(profile, Some(&helper), run) else {
            return;
        };
        // Only launch flags are used here. In particular --resume must
        // name the newly saved session, not the one the last turn resumed.
        let (tx, _) = mpsc::channel(1);
        let mut turn = Turn::new("", &attempt.model, Some(remote), &tx, self.settings.idle);
        turn.web = web;
        turn.painter = painter;
        turn.effort = attempt.effort.as_deref();
        turn.fast = attempt.fast;
        let child = match profile.provider {
            Provider::Codex => codex::launch(command, &turn),
            Provider::Claude => claude::launch(command, &turn, true),
        };
        if let Ok(child) = child {
            let key = Key {
                settings: self.settings.clone(),
                dir: profile.dir.clone(),
                bot,
                session,
                attempt: attempt.clone(),
                remote: remote.to_owned(),
                web,
                painter,
            };
            self.warm.put(key, child, helper, slot, expires);
        }
    }

    fn checkout(
        &self,
        profile: &Profile,
        bot: i64,
        session: i64,
        turn: &Turn<'_>,
    ) -> Option<(Process, Active)> {
        let mut entry = self.warm.take(session)?;
        if !entry.key.matches(self, profile, bot, turn)
            || !entry.waiting(&mut Context::from_waker(Waker::noop()))
        {
            return None;
        }
        let helper = entry.helper.activate().ok()?;
        Some((entry.child, helper))
    }

    /// Called only after the usual account and sign-in checks. A miss is a
    /// regular cold attempt. After handing the child to the adapter, never
    /// replay the prompt here, even if its first write fails.
    pub(super) async fn interactive_attempt(
        &self,
        profile: &Profile,
        bot: i64,
        session: i64,
        turn: &Turn<'_>,
    ) -> Result<String, Fault> {
        let Some((child, helper)) = self.checkout(profile, bot, session, turn) else {
            return self.attempt(profile, bot, session, turn).await;
        };
        let run = async {
            match profile.provider {
                Provider::Codex => codex::run_child(child, turn).await,
                Provider::Claude => claude::run_child(child, turn).await,
            }
        };
        tokio::select! {
            reply = run => reply,
            fault = helper.serve(turn) => Err(fault),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Stdio;

    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;
    use tokio::time::timeout;

    use super::*;
    use crate::ai::{IDLE, spawn};

    fn profile() -> Profile {
        Profile {
            id: 5,
            provider: Provider::Codex,
            dir: "a".repeat(32),
        }
    }

    fn key(ai: &Ai) -> Key {
        let profile = profile();
        Key {
            settings: ai.settings.clone(),
            dir: profile.dir,
            bot: 7,
            session: 8,
            remote: "remote".to_owned(),
            web: false,
            painter: None,
            attempt: Attempt {
                account_id: profile.id,
                provider: profile.provider,
                model: "model".to_owned(),
                effort: Some("high".to_owned()),
                fast: true,
                step: 0,
            },
        }
    }

    #[test]
    fn stale_account_session_and_launch_flags_do_not_match() {
        let ai = Ai::new(PathBuf::new());
        let mut key = key(&ai);
        key.web = true;
        let (tx, _) = mpsc::channel(1);
        let mut turn = Turn::new("new prompt", "model", Some("remote"), &tx, IDLE);
        turn.web = true;
        turn.effort = Some("high");
        turn.fast = true;
        let mut account = profile();
        assert!(key.matches(&ai.clone(), &account, 7, &turn));
        assert!(!key.matches(&Ai::new(PathBuf::new()), &account, 7, &turn));
        assert!(!key.matches(&ai, &account, 9, &turn));
        account.id += 1;
        assert!(!key.matches(&ai, &account, 7, &turn));
        account = profile();
        account.dir = "b".repeat(32);
        assert!(!key.matches(&ai, &account, 7, &turn));
        account = profile();
        let matches = |turn: &Turn<'_>| key.matches(&ai, &account, 7, turn);
        turn.web = false;
        assert!(!matches(&turn));
        turn.web = true;
        // The picture setting changed since the spare was started.
        turn.painter = Some(5);
        assert!(!matches(&turn));
        turn.painter = None;
        turn.fast = false;
        assert!(!matches(&turn));
        turn.fast = true;
        turn.effort = None;
        assert!(!matches(&turn));
        turn.effort = Some("high");
        turn.model = "other";
        assert!(!matches(&turn));
        turn.model = "model";
        turn.resume = Some("fork");
        assert!(!matches(&turn));
        turn.resume = Some("remote");
        turn.group = true;
        assert!(!matches(&turn));
    }

    fn waiting(
        ai: &Ai,
        session: i64,
        program: &str,
        slots: &Arc<Semaphore>,
        lifetime: Duration,
    ) -> PathBuf {
        let helper = Helper::with_program(&std::env::current_exe().expect("binary"), 7, session)
            .expect("private helper");
        let bin = helper.bin().to_owned();
        let mut cmd = Command::new(program);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
        let child = spawn(cmd).expect("start child");
        let mut key = key(ai);
        key.session = session;
        ai.warm.put(
            key,
            child,
            helper,
            slots.clone().try_acquire_owned().expect("free slot"),
            Instant::now() + lifetime,
        );
        bin
    }

    #[tokio::test]
    async fn checkout_is_one_use_and_login_and_opt_out_reclaim_capacity() {
        let limit = Arc::new(Semaphore::new(1));
        let ai = Ai::new(PathBuf::new());
        let bin = waiting(&ai, 8, "/bin/cat", &limit, LIFETIME);
        assert!(limit.try_acquire().is_err());
        assert!(ai.warm.take(9).is_none());
        let (tx, _) = mpsc::channel(1);
        let mut turn = Turn::new("next prompt", "model", Some("remote"), &tx, IDLE);
        turn.effort = Some("high");
        turn.fast = true;
        let running = ai.checkout(&profile(), 7, 8, &turn).expect("same chat");
        assert!(ai.checkout(&profile(), 7, 8, &turn).is_none());
        assert!(bin.exists());
        drop(running);
        assert!(!bin.exists());

        let bin = waiting(&ai, 8, "/bin/cat", &limit, LIFETIME);
        ai.warm.evict(6);
        assert!(bin.exists());
        let lock = ai.exclusive(5).expect("idle CLI cannot block removal");
        assert!(!bin.exists());
        drop(lock);
        let bin = waiting(&ai, 8, "/bin/cat", &limit, LIFETIME);
        ai.warm.evict_bot(7);
        assert!(!bin.exists());
        let bin = waiting(&ai, 8, "/bin/cat", &limit, LIFETIME);
        drop(ai);
        assert!(!bin.exists());
        assert!(limit.try_acquire().is_ok());
    }

    #[tokio::test]
    async fn independent_same_bot_chats_and_workspaces_keep_their_own_warm_children() {
        let root = tempfile::tempdir().expect("AI root");
        let ai = Ai::new(root.path().join("ai"));
        let member = ai.for_member(&"a".repeat(32)).expect("member workspace");
        let limit = Arc::new(Semaphore::new(3));
        // Even the same remote ID, bot and account cannot cross the local
        // session or workspace boundary.
        let first = waiting(&ai, 8, "/bin/cat", &limit, LIFETIME);
        let second = waiting(&ai, 9, "/bin/cat", &limit, LIFETIME);
        let other = waiting(&member, 8, "/bin/cat", &limit, LIFETIME);
        let (tx, _) = mpsc::channel(1);
        let mut turn = Turn::new("next prompt", "model", Some("remote"), &tx, IDLE);
        turn.effort = Some("high");
        turn.fast = true;

        drop(ai.checkout(&profile(), 7, 9, &turn).expect("second chat"));
        assert!(!second.exists() && first.exists() && other.exists());
        assert!(ai.checkout(&profile(), 7, 9, &turn).is_none());

        drop(ai.checkout(&profile(), 7, 8, &turn).expect("first chat"));
        assert!(!first.exists() && other.exists());
        drop(
            member
                .checkout(&profile(), 7, 8, &turn)
                .expect("member chat"),
        );
        assert!(!other.exists());
        assert_eq!(limit.available_permits(), 3);
    }

    #[tokio::test]
    async fn expired_dead_or_talking_children_free_their_slot_without_a_checkout() {
        let limit = Arc::new(Semaphore::new(1));
        let ai = Ai::new(PathBuf::new());
        for (program, lifetime) in [
            ("/bin/cat", Duration::ZERO),
            ("/bin/true", LIFETIME),
            ("/bin/cat", LIFETIME),
        ] {
            let bin = waiting(&ai, 8, program, &limit, lifetime);
            // Keep stdin open: the last child must be discarded for its
            // unsolicited output alone, not because it saw EOF and exited.
            let _input = if program == "/bin/cat" && !lifetime.is_zero() {
                let mut stdin = ai.warm.entries()[0].child.stdin().take().expect("stdin");
                stdin.write_all(b"unsolicited\n").await.expect("input");
                Some(stdin)
            } else {
                None
            };
            let _available = timeout(Duration::from_secs(3), limit.acquire())
                .await
                .expect("reclaimed before the next turn")
                .expect("open");
            assert!(!bin.exists());
            assert!(ai.warm.take(8).is_none());
        }
    }
}
