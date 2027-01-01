//! Shell commands that keep running while the engine does something else.
//!
//! [`Commands`] holds every background command of this process. One starts
//! like any other shell command (see [`super::spawn`]) and then runs on its
//! own until it exits, [`Commands::stop`] ends it, or the time it was given
//! has passed. Whichever comes first, everything left in its process group or
//! job is killed. At most [`Limits::running`] run at a time. The last
//! [`MAX_TAIL`] bytes of combined output are kept, also of a command that
//! ended, for [`Limits::keep`] after its end; of those that ended, only the
//! newest [`Limits::ended`] are kept.
//!
//! The engine names each command with a fresh random [`is_id`] when it asks
//! for it, before it knows whether the request arrives. A name says nothing
//! about other commands and is never used again: one this process does not
//! know was never started here, has expired, or belongs to an earlier run of
//! the node, and is answered as [`UNKNOWN`].
//!
//! Commands outlive the link to the engine, not this process: dropping
//! [`Commands`] kills them all.

use std::collections::VecDeque;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::{sleep, timeout};

use super::masks::Patterns;
use super::{Group, Pipes, drain, spawn, spawn_private};

/// Bytes of output kept of each command.
const MAX_TAIL: usize = 64 * 1024;
/// How long the output pipes may stay open once a command was killed or has
/// exited: a process that left its group can hold them.
const DRAIN: Duration = Duration::from_secs(2);
/// How long [`Commands::stop`] waits for the command to be gone.
const STOP: Duration = Duration::from_secs(5);

/// The error for a command this process does not know.
pub(in crate::ops) const UNKNOWN: &str = "no such command";
const LIMITED: &str = "too many background commands are running on this node";
const BAD_ID: &str = "id must be 32 lowercase hex digits";
const USED_ID: &str = "id is already in use";

/// Whether `id` can name a command: 128 random bits in lowercase hex.
fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Clone, Copy)]
struct Limits {
    /// How long a command that ended is remembered.
    keep: Duration,
    /// Most commands running at a time.
    running: usize,
    /// Most ended commands remembered.
    ended: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // As long as the engine keeps the output, so that a command that
            // ends while the link is down is not lost.
            keep: Duration::from_secs(24 * 60 * 60),
            running: 8,
            ended: 64,
        }
    }
}

/// How far a command got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Running,
    /// It ended by itself, with a status or by a signal.
    Ended(ExitStatus),
    /// It was killed because the engine asked for it.
    Stopped,
    /// It was killed at its time limit.
    TimedOut,
}

/// What [`Commands::poll`] answers.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) state: State,
    /// The latest output, as text.
    pub(crate) output: String,
    /// Whether there was output before `output` that is left out.
    pub(crate) cut: bool,
}

/// The background commands of one node process.
#[derive(Default)]
pub(in crate::ops) struct Commands {
    limits: Limits,
    entries: Arc<Mutex<VecDeque<Entry>>>,
}

/// One command, oldest first in [`Commands::entries`]. Dropping it, as that
/// does, kills the command.
struct Entry {
    id: String,
    state: watch::Receiver<State>,
    /// Told to kill the command.
    stop: watch::Sender<bool>,
    tail: Arc<Mutex<Tail>>,
    task: AbortHandle,
}

impl Drop for Entry {
    fn drop(&mut self) {
        // Drops the command's `Group`, which kills what is left of it.
        self.task.abort();
    }
}

fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Commands {
    pub(in crate::ops) fn busy(&self) -> bool {
        locked(&self.entries)
            .iter()
            .any(|entry| *entry.state.borrow() == State::Running)
    }

    /// Starts `line` in `root` as `id`, to be killed after `limit`, and
    /// returns once it runs.
    pub(in crate::ops) async fn start(
        &self,
        root: &Path,
        id: &str,
        line: &str,
        limit: Duration,
    ) -> Result<(), &'static str> {
        if !is_id(id) {
            return Err(BAD_ID);
        }
        let (group, stdout, stderr) = spawn(root, line).await?;
        self.insert(id, group, (stdout, stderr), None, limit)
    }

    /// Starts a native argv, masking output before any tail is kept.
    pub(in crate::ops) async fn start_private(
        &self,
        root: &Path,
        id: &str,
        argv: &[&str],
        masks: &[&str],
        limit: Duration,
    ) -> Result<(), &'static str> {
        if !is_id(id) {
            return Err(BAD_ID);
        }
        let patterns = Patterns::new(masks)?;
        let (group, stdout, stderr) = spawn_private(root, argv).await?;
        self.insert(id, group, (stdout, stderr), patterns, limit)
    }

    fn insert(
        &self,
        id: &str,
        group: Group,
        pipes: Pipes,
        patterns: Option<Arc<Patterns>>,
        limit: Duration,
    ) -> Result<(), &'static str> {
        // From here on nothing awaits, so the checks hold for the insert. A
        // refused command is killed as `group` drops.
        let mut entries = locked(&self.entries);
        if entries.iter().any(|entry| entry.id == id) {
            return Err(USED_ID);
        }
        let running = entries
            .iter()
            .filter(|entry| *entry.state.borrow() == State::Running)
            .count();
        if running >= self.limits.running {
            return Err(LIMITED);
        }
        while entries.len() - running >= self.limits.ended {
            let Some(oldest) = entries
                .iter()
                .position(|entry| *entry.state.borrow() != State::Running)
            else {
                break;
            };
            entries.remove(oldest);
        }
        let (told, state) = watch::channel(State::Running);
        let (stop, stopped) = watch::channel(false);
        let tail = Arc::<Mutex<Tail>>::default();
        let supervised = Supervised {
            group,
            tail: tail.clone(),
            stop: stopped,
            state: told,
        };
        let expiry = Expiry {
            entries: Arc::downgrade(&self.entries),
            id: id.to_owned(),
        };
        let keep = self.limits.keep;
        let task = tokio::spawn(async move {
            supervised.finish(pipes, patterns, limit).await;
            sleep(keep).await;
            expiry.forget();
        })
        .abort_handle();
        entries.push_back(Entry {
            id: id.to_owned(),
            state,
            stop,
            tail,
            task,
        });
        Ok(())
    }

    /// How far the command `id` got, with at most `tail` bytes of its latest
    /// output.
    pub(in crate::ops) fn poll(&self, id: &str, tail: usize) -> Result<Report, &'static str> {
        let entries = locked(&self.entries);
        let entry = find(&entries, id)?;
        // Before the output, so that an ended command's output is complete.
        let state = *entry.state.borrow();
        let (output, cut) = locked(&entry.tail).last(tail);
        Ok(Report { state, output, cut })
    }

    /// Kills the command `id`, if it still runs, and answers how it ended.
    pub(in crate::ops) async fn stop(&self, id: &str) -> Result<State, &'static str> {
        let mut state = {
            let entries = locked(&self.entries);
            let entry = find(&entries, id)?;
            entry.stop.send_replace(true);
            entry.state.clone()
        };
        match timeout(STOP, state.wait_for(|state| *state != State::Running)).await {
            Ok(Ok(ended)) => Ok(*ended),
            _ => Err("the command could not be stopped"),
        }
    }

    /// Kills every command that still runs, without waiting; each is then
    /// remembered as stopped.
    pub(in crate::ops) fn stop_all(&self) {
        for entry in locked(&self.entries).iter() {
            entry.stop.send_replace(true);
        }
    }

    /// Kills every command and forgets them all, once their processes were
    /// sent the signal.
    pub(in crate::ops) async fn close(&self) {
        self.stop_all();
        let entries = std::mem::take(&mut *locked(&self.entries));
        for entry in &entries {
            let mut state = entry.state.clone();
            let _ = timeout(STOP, state.wait_for(|state| *state != State::Running)).await;
        }
    }
}

fn find<'a>(entries: &'a VecDeque<Entry>, id: &str) -> Result<&'a Entry, &'static str> {
    entries.iter().find(|entry| entry.id == id).ok_or(UNKNOWN)
}

/// Forgets one command.
struct Expiry {
    entries: Weak<Mutex<VecDeque<Entry>>>,
    id: String,
}

impl Expiry {
    fn forget(self) {
        if let Some(entries) = self.entries.upgrade() {
            locked(&entries).retain(|entry| entry.id != self.id);
        }
    }
}

/// A running command and what its [`Entry`] shares with it.
struct Supervised {
    group: Group,
    tail: Arc<Mutex<Tail>>,
    stop: watch::Receiver<bool>,
    state: watch::Sender<State>,
}

impl Supervised {
    /// Collects the output until the command exits, is stopped, or ran for
    /// `limit`, kills what is left of its group, and then tells its state.
    async fn finish(self, pipes: Pipes, patterns: Option<Arc<Patterns>>, limit: Duration) {
        let Self {
            mut group,
            tail,
            mut stop,
            state,
        } = self;
        let (stdout, stderr) = pipes;
        let drain = drain(stdout, stderr, patterns, |chunk| locked(&tail).push(chunk));
        let limit = sleep(limit);
        tokio::pin!(drain, limit);
        let mut open = true;
        let ended = loop {
            tokio::select! {
                _ = &mut drain, if open => open = false,
                status = group.child.wait() => break match status {
                    Ok(status) => State::Ended(status),
                    // Nothing more can be known of it, so it must not go on.
                    Err(_) => State::Stopped,
                },
                () = &mut limit => break State::TimedOut,
                // An error means that the entry is gone, with this task.
                _ = stop.wait_for(|stop| *stop) => break State::Stopped,
            }
        };
        group.kill();
        if open {
            let _ = timeout(DRAIN, &mut drain).await;
        }
        if !matches!(ended, State::Ended(_)) {
            // Reaps what was killed.
            let _ = timeout(DRAIN, group.child.wait()).await;
        }
        state.send_replace(ended);
    }
}

/// The last [`MAX_TAIL`] bytes of an output.
#[derive(Default)]
struct Tail {
    bytes: VecDeque<u8>,
    cut: bool,
}

impl Tail {
    fn push(&mut self, chunk: &[u8]) {
        let chunk = match chunk.len().checked_sub(MAX_TAIL) {
            Some(over) if over > 0 => {
                self.cut = true;
                &chunk[over..]
            }
            _ => chunk,
        };
        let over = (self.bytes.len() + chunk.len()).saturating_sub(MAX_TAIL);
        if over > 0 {
            self.cut = true;
            self.bytes.drain(..over);
        }
        self.bytes.extend(chunk);
    }

    /// The last at most `limit` bytes as text, and whether anything before
    /// them is missing. A character cut in half at the start is left out;
    /// other bytes that are no UTF-8 are replaced.
    fn last(&self, limit: usize) -> (String, bool) {
        let mut start = self.bytes.len().saturating_sub(limit);
        let mut cut = self.cut || start > 0;
        if cut {
            // At most three bytes continue a character that began earlier.
            start += self
                .bytes
                .range(start..)
                .take(3)
                .take_while(|byte| **byte & 0b1100_0000 == 0b1000_0000)
                .count();
        }
        let bytes: Vec<u8> = self.bytes.range(start..).copied().collect();
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        // Replacement characters can make the text longer than its bytes.
        if text.len() > limit {
            text.drain(..text.ceil_char_boundary(text.len() - limit));
            cut = true;
        }
        (text, cut)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use super::super::tests::{gone, root};
    use super::{Commands, LIMITED, Limits, MAX_TAIL, State, Tail, UNKNOWN};

    const WAIT: Duration = Duration::from_secs(10);
    /// A time limit no test reaches.
    const LONG: Duration = Duration::from_secs(60 * 60);

    fn commands(limits: Limits) -> Commands {
        Commands {
            limits,
            ..Commands::default()
        }
    }

    fn id(n: u8) -> String {
        format!("{n:032x}")
    }

    /// The state of `id` once it ended.
    async fn ended(commands: &Commands, id: &str) -> State {
        let started = Instant::now();
        loop {
            let state = commands.poll(id, 0).expect("known command").state;
            if state != State::Running {
                return state;
            }
            assert!(started.elapsed() < WAIT, "still running");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn code(state: State) -> Option<i32> {
        match state {
            State::Ended(status) => status.code(),
            _ => None,
        }
    }

    /// Starts `line`, which must write its shell's process ID to `pid`.
    async fn start_with_pid(commands: &Commands, root: &Path, id: &str, line: &str) {
        commands.start(root, id, line, LONG).await.expect("starts");
        let started = Instant::now();
        while std::fs::read_to_string(root.join("pid")).map_or(true, |pid| !pid.ends_with('\n')) {
            assert!(started.elapsed() < WAIT, "no pid file");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    async fn private_poll_withholds_prefixes_and_keeps_only_masked_output() {
        let dir = root();
        let commands = Commands::default();
        commands.start_private(
            dir.path(),
            &id(1),
            &[
                "/bin/sh", "-c",
                "printf 'ready\\n'; printf %s \"$1\"; printf 'notice\\n' >&2; while [ ! -e go ]; do sleep 0.02; done; printf '%s\\ndone\\n' \"$2\"",
                "test", "example-", "secret",
            ],
            &["example-secret"],
            LONG,
        ).await.expect("starts");
        let started = Instant::now();
        loop {
            let report = commands.poll(&id(1), 100).expect("known");
            assert!(!report.output.contains("example-"), "{report:?}");
            if report.output.contains("ready\n") && report.output.contains("notice\n") {
                assert_eq!(report.state, State::Running);
                break;
            }
            assert!(started.elapsed() < WAIT, "missing progress");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        std::fs::write(dir.path().join("go"), "").expect("release");
        assert_eq!(code(ended(&commands, &id(1)).await), Some(0));
        let report = commands.poll(&id(1), 100).expect("known");
        assert!(report.output.contains("[redacted]\ndone\n"), "{report:?}");
        assert!(!report.output.contains("example-"), "{report:?}");
        assert_eq!(commands.poll(&id(1), 5).expect("tail").output, "done\n");
    }

    #[tokio::test]
    async fn private_tail_is_scrubbed_before_eviction_and_scope_stop() {
        let dir = root();
        let commands = Commands::default();
        commands
            .start_private(
                dir.path(),
                &id(1),
                &[
                    "/bin/sh",
                    "-c",
                    "head -c 70000 /dev/zero | tr '\\0' x; printf ' %s done\\n' \"$1\"; sleep 60",
                    "test",
                    "Basic dXNlcjpwYXNz",
                ],
                &["Basic dXNlcjpwYXNz", "dXNlcjpwYXNz"],
                LONG,
            )
            .await
            .expect("starts");
        let started = Instant::now();
        loop {
            let report = commands.poll(&id(1), 100).expect("known");
            if report.output.ends_with(" [redacted] done\n") {
                assert!(report.cut);
                break;
            }
            assert!(!report.output.contains("dXNlcj"), "{report:?}");
            assert!(started.elapsed() < WAIT, "missing output");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        commands.stop_all();
        assert_eq!(ended(&commands, &id(1)).await, State::Stopped);
        let report = commands.poll(&id(1), 100).expect("known");
        assert!(report.output.ends_with(" [redacted] done\n"), "{report:?}");
        assert!(!report.output.contains("dXNlcj"));
    }

    #[tokio::test]
    async fn starts_at_once_and_keeps_output_and_status() {
        let dir = root();
        let commands = Commands::default();
        let started = Instant::now();
        let line = "echo first; while [ ! -e go ]; do sleep 0.05; done; echo last >&2; exit 3";
        commands
            .start(dir.path(), &id(1), line, LONG)
            .await
            .expect("starts");
        assert!(started.elapsed() < Duration::from_secs(5));
        while commands.poll(&id(1), 100).expect("known").output != "first\n" {
            assert!(started.elapsed() < WAIT, "no output");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            commands.poll(&id(1), 0).expect("known").state,
            State::Running
        );
        std::fs::write(dir.path().join("go"), "").expect("release");
        assert_eq!(code(ended(&commands, &id(1)).await), Some(3));
        let report = commands.poll(&id(1), 100).expect("known");
        assert_eq!(
            (report.output.as_str(), report.cut),
            ("first\nlast\n", false)
        );
        let report = commands.poll(&id(1), 5).expect("known");
        assert_eq!((report.output.as_str(), report.cut), ("last\n", true));
        // It ended by itself: stopping it changes nothing.
        let stopped = commands.stop(&id(1)).await.expect("known");
        assert_eq!(code(stopped), Some(3));
    }

    #[tokio::test]
    async fn the_time_limit_kills_the_whole_group() {
        let dir = root();
        let commands = Commands::default();
        let line = "sleep 60 & echo $! > pid; wait";
        let limit = Duration::from_millis(500);
        commands
            .start(dir.path(), &id(1), line, limit)
            .await
            .expect("starts");
        assert_eq!(ended(&commands, &id(1)).await, State::TimedOut);
        assert!(gone(dir.path()).await, "background process survived");
    }

    #[tokio::test]
    async fn stop_kills_the_whole_group_and_answers_the_end() {
        let dir = root();
        let commands = Commands::default();
        let line = "echo out; sleep 60 & echo $! > pid; wait";
        start_with_pid(&commands, dir.path(), &id(1), line).await;
        assert_eq!(commands.stop(&id(1)).await, Ok(State::Stopped));
        assert!(gone(dir.path()).await, "background process survived");
        let report = commands.poll(&id(1), 100).expect("still known");
        assert_eq!(
            (report.state, report.output.as_str()),
            (State::Stopped, "out\n")
        );
        assert_eq!(commands.stop(&id(2)).await, Err(UNKNOWN));
    }

    #[tokio::test]
    async fn an_exit_kills_what_it_left_behind() {
        let dir = root();
        let commands = Commands::default();
        start_with_pid(&commands, dir.path(), &id(1), "sleep 60 & echo $! > pid").await;
        assert_eq!(code(ended(&commands, &id(1)).await), Some(0));
        assert!(gone(dir.path()).await, "background process survived");
    }

    #[tokio::test]
    async fn dropping_or_closing_kills_every_command() {
        for close in [true, false] {
            let dir = root();
            let commands = Commands::default();
            start_with_pid(
                &commands,
                dir.path(),
                &id(1),
                "sleep 60 & echo $! > pid; wait",
            )
            .await;
            if close {
                commands.close().await;
                assert_eq!(commands.poll(&id(1), 0), Err(UNKNOWN));
            } else {
                drop(commands);
            }
            assert!(gone(dir.path()).await, "command survived, close: {close}");
        }
    }

    #[tokio::test]
    async fn stop_all_keeps_the_commands_as_stopped() {
        let dir = root();
        let commands = Commands::default();
        for n in [1, 2] {
            commands
                .start(dir.path(), &id(n), "sleep 60", LONG)
                .await
                .expect("starts");
        }
        commands.stop_all();
        for n in [1, 2] {
            assert_eq!(ended(&commands, &id(n)).await, State::Stopped);
        }
    }

    #[tokio::test]
    async fn only_so_many_run_and_a_name_is_used_once() {
        let dir = root();
        let commands = commands(Limits {
            running: 2,
            ended: 1,
            ..Limits::default()
        });
        let start = async |n: u8, line| commands.start(dir.path(), &id(n), line, LONG).await;
        assert_eq!(start(1, "sleep 60").await, Ok(()));
        assert_eq!(
            start(1, "touch twice").await,
            Err("id is already in use"),
            "a repeated request starts nothing"
        );
        assert_eq!(start(2, "sleep 60").await, Ok(()));
        assert_eq!(start(3, "sleep 60").await, Err(LIMITED));
        assert_eq!(commands.poll(&id(3), 0), Err(UNKNOWN));
        // One that ended makes room and is remembered, but only the newest.
        for n in [1, 2] {
            assert_eq!(commands.stop(&id(n)).await, Ok(State::Stopped));
        }
        assert_eq!(start(4, "true").await, Ok(()));
        assert_eq!(commands.poll(&id(1), 0), Err(UNKNOWN));
        assert_eq!(commands.poll(&id(2), 0), Err(UNKNOWN));
        for bad in ["", "1", &"A".repeat(32), &"a".repeat(33)] {
            assert_eq!(
                commands.start(dir.path(), bad, "true", LONG).await,
                Err("id must be 32 lowercase hex digits")
            );
        }
        assert_eq!(start(5, " ").await, Err("command is empty"));
    }

    #[tokio::test]
    async fn an_ended_command_expires() {
        let dir = root();
        let commands = commands(Limits {
            keep: Duration::from_millis(200),
            ..Limits::default()
        });
        commands
            .start(dir.path(), &id(1), "true", LONG)
            .await
            .expect("starts");
        let started = Instant::now();
        while commands.poll(&id(1), 0) != Err(UNKNOWN) {
            assert!(started.elapsed() < WAIT, "never expired");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    async fn a_long_output_keeps_its_end_and_never_blocks_the_command() {
        let dir = root();
        let commands = Commands::default();
        let line = "head -c 300000 /dev/zero | tr '\\0' a; echo the end";
        commands
            .start(dir.path(), &id(1), line, LONG)
            .await
            .expect("starts");
        assert_eq!(code(ended(&commands, &id(1)).await), Some(0));
        let report = commands.poll(&id(1), usize::MAX).expect("known");
        assert_eq!(report.output.len(), MAX_TAIL);
        assert!(report.cut && report.output.ends_with("athe end\n"));
    }

    #[test]
    fn a_tail_is_cut_between_characters_and_within_its_limit() {
        let mut tail = Tail::default();
        tail.push("가나다".as_bytes());
        assert_eq!(tail.last(9), ("가나다".to_owned(), false));
        for (limit, text) in [(8, "나다"), (6, "나다"), (4, "다"), (2, ""), (0, "")] {
            assert_eq!(tail.last(limit), (text.to_owned(), true), "{limit}");
        }
        let mut wild = Tail::default();
        wild.push(&[0xff; 30]);
        let (text, cut) = wild.last(20);
        assert!(text.len() <= 20 && cut, "{text:?}");

        let mut full = Tail::default();
        full.push(&vec![b'a'; MAX_TAIL + 5]);
        full.push(b"bc");
        assert_eq!(full.bytes.len(), MAX_TAIL);
        assert_eq!(full.last(3), ("abc".to_owned(), true));
    }
}
