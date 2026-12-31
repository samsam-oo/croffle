//! The `croffle` channel helper: a command a CLI can run during one AI turn
//! to post to, react in, or read the linked room of a channel platform.
//!
//! The helper is a sibling executable of the engine ([`PROGRAM`]). Each
//! account attempt of a protocol run ([`Helper::start`]) gets its own
//! private directory under `/tmp` (a short fixed base, so the socket path
//! stays far below the Unix socket limit on Linux and macOS):
//!
//! - the directory is `0700`, random-named, outside every profile, and
//!   removed with everything in it when the [`Helper`] is dropped;
//! - `s` is the Unix socket the engine listens on, only while the attempt
//!   runs ([`Active::serve`]); `bin/croffle` links to the helper executable,
//!   so only `croffle` goes on the CLI's `PATH`;
//! - the credential ([`TOKEN`]) is `croffle_run_` plus 64 lowercase hex
//!   digits (256 random bits), fresh per attempt. It lives only in engine
//!   memory and the CLI's environment, never in the database, an event, a
//!   log, or a file. [`guard::check`](crate::guard::check) refuses it, so a
//!   CLI echoing it is withheld like any credential.
//!
//! A call is one connection carrying one JSON line: the credential, the
//! bot and session IDs from the environment, and the command's arguments.
//! The engine accepts it only from its own user, with the attempt's
//! credential (`unauthorized` otherwise) and the attempt's bot and session
//! (`forbidden` otherwise), within [`MAX_REQUEST`] bytes read in
//! [`READ_LIMIT`], at most [`MAX_RUNNING`] at a time and [`MAX_CALLS`] per
//! attempt (`limited` beyond). The arguments must form exactly one command
//! ([`croffle_channel::USAGE`]); anything else, including a node action, is
//! `invalid` and never dispatched. A valid command becomes the action text of the turn's
//! `croffle` tool (`/say`, `/react`, `/recent`) and goes through the same
//! gate as the CLI's own tool calls, approvals and room checks included.
//! The answer is the tool's output or a [`Fault`] code, nothing else.
//!
//! Everything a call runs belongs to the [`Active::serve`] future: when the
//! attempt ends, open calls are dropped with it and their connections
//! closed; no task outlives the attempt.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, Permissions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use croffle_channel::{BOT, MAX_ANSWER, MAX_REQUEST, SESSION, SOCKET, TOKEN};
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde::Deserialize;
use serde_json::json;
use subtle::ConstantTimeEq;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use zeroize::{Zeroize, Zeroizing};

use super::Turn;
use crate::Fault;
use crate::risk::{self, Op, PLATFORMS};

/// Name of the helper executable, installed beside `croffle-engine`.
pub const PROGRAM: &str = "croffle-channel";
/// Longest wait for a request after a connection is accepted.
pub const READ_LIMIT: Duration = Duration::from_secs(5);
/// Calls served at the same time; more wait to be accepted.
pub const MAX_RUNNING: usize = 4;
/// Connections accepted per attempt.
pub const MAX_CALLS: usize = 256;

const BASE: &str = "/tmp";
const PREFIX: &str = "croffle_run_";
const SOCKET_NAME: &str = "s";
const BIN: &str = "bin";
/// Pause after a failed accept, such as running out of descriptors.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(50);
/// Longest wait to write an answer.
const WRITE_LIMIT: Duration = Duration::from_secs(5);

/// The private directory and environment of one account attempt. A CLI
/// waiting for a turn has these but no socket, not even a listen backlog.
pub struct Helper {
    socket: OsString,
    bin: PathBuf,
    token: Zeroizing<String>,
    bot: i64,
    session: i64,
    bot_text: OsString,
    session_text: OsString,
    /// The engine's user: the owner of the directory it created.
    owner: u32,
    /// Connections accepted so far.
    calls: AtomicUsize,
    _dir: TempDir,
}

/// Drop the socket before removing its directory.
pub(super) struct Active {
    listener: UnixListener,
    helper: Helper,
}

impl std::ops::Deref for Active {
    type Target = Helper;

    fn deref(&self) -> &Helper {
        &self.helper
    }
}

impl Helper {
    /// Creates the attempt's directory, socket, and credential for `bot`
    /// and `session`. The helper executable must sit beside the engine's
    /// own (or one level up, for test binaries under `deps`); missing, or
    /// any failure here, is [`Fault::Unavailable`]. Call inside the Tokio
    /// runtime.
    pub(super) fn start(bot: i64, session: i64) -> Result<Active, Fault> {
        Self::prepare(bot, session)?.activate()
    }

    pub(super) fn prepare(bot: i64, session: i64) -> Result<Self, Fault> {
        Self::with_program(&program()?, bot, session)
    }

    pub(super) fn activate(self) -> Result<Active, Fault> {
        let listener = UnixListener::bind(&self.socket).map_err(|_| Fault::Unavailable)?;
        Ok(Active {
            listener,
            helper: self,
        })
    }

    pub(super) fn with_program(program: &Path, bot: i64, session: i64) -> Result<Self, Fault> {
        let dir = tempfile::Builder::new()
            .prefix("croffle-")
            .rand_bytes(10)
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(BASE)
            .map_err(|_| Fault::Unavailable)?;
        let meta = fs::symlink_metadata(dir.path()).map_err(|_| Fault::Unavailable)?;
        if !meta.is_dir() || meta.permissions().mode() & 0o777 != 0o700 {
            return Err(Fault::Unavailable);
        }
        let bin = dir.path().join(BIN);
        DirBuilder::new()
            .mode(0o700)
            .create(&bin)
            .map_err(|_| Fault::Unavailable)?;
        std::os::unix::fs::symlink(program, bin.join("croffle")).map_err(|_| Fault::Unavailable)?;
        let socket = dir.path().join(SOCKET_NAME);
        Ok(Self {
            socket: socket.into_os_string(),
            bin,
            token: token()?,
            bot,
            session,
            bot_text: bot.to_string().into(),
            session_text: session.to_string().into(),
            owner: meta.uid(),
            calls: AtomicUsize::new(0),
            _dir: dir,
        })
    }

    /// The directory holding only `croffle`, to put first on the CLI's
    /// `PATH`.
    pub(super) fn bin(&self) -> &Path {
        &self.bin
    }

    /// The variables the CLI needs to reach this attempt.
    pub(super) fn env(&self) -> impl Iterator<Item = (&'static str, &OsStr)> {
        [
            (SOCKET, self.socket.as_os_str()),
            (TOKEN, OsStr::new(self.token.as_str())),
            (BOT, self.bot_text.as_os_str()),
            (SESSION, self.session_text.as_os_str()),
        ]
        .into_iter()
    }
}

impl Active {
    /// Serves calls through `turn`'s tool until dropped. Never returns in
    /// practice: a failed accept is retried after a short pause.
    pub(super) async fn serve(&self, turn: &Turn<'_>) -> Fault {
        let mut running = FuturesUnordered::new();
        let pause = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(pause);
        let mut paused = false;
        loop {
            tokio::select! {
                connection = self.listener.accept(), if !paused && running.len() < MAX_RUNNING => {
                    match connection {
                        Ok((stream, _)) => {
                            let over = self.calls.fetch_add(1, Ordering::Relaxed) >= MAX_CALLS;
                            running.push(self.exchange(stream, turn, over));
                        }
                        Err(_) => {
                            pause.as_mut().reset(tokio::time::Instant::now() + ACCEPT_BACKOFF);
                            paused = true;
                        }
                    }
                }
                () = &mut pause, if paused => paused = false,
                Some(()) = running.next(), if !running.is_empty() => {}
            }
        }
    }

    /// Answers one call; a client that is gone or slow gets nothing.
    async fn exchange(&self, mut stream: UnixStream, turn: &Turn<'_>, over: bool) {
        let answer = match self.call(&mut stream, turn, over).await {
            Ok(output) => json!({ "ok": output }),
            Err(fault) => json!({ "error": fault.code() }),
        };
        let Ok(mut line) = serde_json::to_vec(&answer) else {
            return;
        };
        if line.len() >= MAX_ANSWER {
            line = br#"{"error":"unavailable"}"#.to_vec();
        }
        line.push(b'\n');
        let finish = async {
            stream.write_all(&line).await?;
            stream.shutdown().await?;
            // Closing with unread input (an oversized or refused request)
            // resets the connection, which can discard the answer; read
            // and drop a bounded rest first.
            let mut rest = (&mut stream).take(MAX_REQUEST as u64);
            tokio::io::copy(&mut rest, &mut tokio::io::sink()).await
        };
        let _ = tokio::time::timeout(WRITE_LIMIT, finish).await;
    }

    async fn call(
        &self,
        stream: &mut UnixStream,
        turn: &Turn<'_>,
        over: bool,
    ) -> Result<String, Fault> {
        let peer = stream.peer_cred().map_err(|_| Fault::Unauthorized)?;
        if peer.uid() != self.owner {
            return Err(Fault::Unauthorized);
        }
        let mut line = Zeroizing::new(Vec::new());
        let limit = (MAX_REQUEST + 1) as u64;
        let mut reader = BufReader::new(stream.take(limit));
        match tokio::time::timeout(READ_LIMIT, reader.read_until(b'\n', &mut line)).await {
            Ok(Ok(_)) if line.len() <= MAX_REQUEST => {}
            _ => return Err(Fault::Invalid),
        }
        let request: Request = serde_json::from_slice(&line).map_err(|_| Fault::Invalid)?;
        let valid: bool = request.token.as_bytes().ct_eq(self.token.as_bytes()).into();
        if !valid {
            return Err(Fault::Unauthorized);
        }
        if request.bot != self.bot || request.session != self.session {
            return Err(Fault::Forbidden);
        }
        if over {
            return Err(Fault::Limited);
        }
        let action = action(&request.args).ok_or(Fault::Invalid)?;
        if action.contains(PREFIX) {
            return Err(Fault::Invalid);
        }
        // Only channel actions come here, which never answer an image.
        // Its client prints no text of the engine but the code.
        let outcome = turn.tool(&action).await;
        outcome
            .map(|output| output.text)
            .map_err(|failure| failure.fault)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: String,
    bot: i64,
    session: i64,
    args: Vec<String>,
}

impl Drop for Request {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

/// The tool action text of a helper command, or `None` when `args` are
/// not exactly one command of [`croffle_channel::USAGE`]. Only channel
/// actions can come out of here; the result is checked against
/// [`risk::parse`] so its gate sees the same command.
fn action(args: &[String]) -> Option<String> {
    let [scope, verb, platform, rest @ ..] = args else {
        return None;
    };
    let platform = PLATFORMS
        .into_iter()
        .find(|known| *known == platform.as_str())?;
    if scope != "channel" {
        return None;
    }
    let word = |arg: &String| !arg.is_empty() && !arg.contains(|c: char| c.is_whitespace());
    let (action, expected) = match (verb.as_str(), rest) {
        ("recent", []) => return Some(format!("/recent {platform}")),
        ("say", [text]) => (
            format!("/say {platform} {text}"),
            Op::Say {
                platform,
                text: text.trim(),
            },
        ),
        ("react", [message, emoji]) if word(message) && word(emoji) => (
            format!("/react {platform} {message} {emoji}"),
            Op::React {
                platform,
                message: message.as_str(),
                emoji: emoji.as_str(),
            },
        ),
        _ => return None,
    };
    let parsed = risk::parse(&action).ok().flatten()?;
    (parsed.node.is_none() && parsed.op == expected).then_some(action)
}

/// A fresh credential: [`PREFIX`] and 64 lowercase hex digits with at least
/// one digit and one letter, so the guard always recognizes it.
fn token() -> Result<Zeroizing<String>, Fault> {
    loop {
        let mut bytes = Zeroizing::new([0_u8; 32]);
        getrandom::fill(&mut bytes[..]).map_err(|_| Fault::Unavailable)?;
        let digits = Zeroizing::new(hex::encode(&bytes[..]));
        if digits.bytes().any(|b| b.is_ascii_digit())
            && digits.bytes().any(|b| b.is_ascii_alphabetic())
        {
            let mut token = Zeroizing::new(String::with_capacity(PREFIX.len() + digits.len()));
            token.push_str(PREFIX);
            token.push_str(&digits);
            return Ok(token);
        }
    }
}

/// The helper executable beside the running one, or one level up when the
/// running one is a test binary in `deps`.
fn program() -> Result<PathBuf, Fault> {
    let exe = std::env::current_exe().map_err(|_| Fault::Unavailable)?;
    let dir = exe.parent().ok_or(Fault::Unavailable)?;
    let up = (dir.file_name() == Some(OsStr::new("deps")))
        .then(|| dir.parent())
        .flatten();
    [Some(dir), up]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(PROGRAM))
        .find(|path| {
            fs::metadata(path)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
        .ok_or(Fault::Unavailable)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use croffle_channel::{Failure, call};
    use serde_json::Value;
    use tokio::sync::mpsc;

    use super::*;
    use crate::ai::Piece;
    use crate::guard;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn start(bot: i64, session: i64) -> Active {
        let program = std::env::current_exe().expect("test binary");
        Helper::with_program(&program, bot, session)
            .and_then(Helper::activate)
            .expect("helper")
    }

    fn env_of(helper: &Helper) -> HashMap<String, OsString> {
        helper
            .env()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    /// Runs the `croffle` client with `env` against `helper` serving a turn
    /// whose tool answers `"done"` and records each action it got.
    async fn run(
        helper: &Active,
        env: HashMap<String, OsString>,
        argv: Vec<String>,
    ) -> (Result<String, Failure>, Vec<String>) {
        let (tx, mut rx) = mpsc::channel(8);
        let turn = Turn::new("", "", None, &tx, Duration::from_secs(5));
        let client =
            tokio::task::spawn_blocking(move || call(&argv, |name| env.get(name).cloned()));
        let mut actions = Vec::new();
        let result = {
            let serve = helper.serve(&turn);
            tokio::pin!(serve);
            tokio::pin!(client);
            loop {
                tokio::select! {
                    fault = &mut serve => panic!("serve ended: {fault:?}"),
                    Some(piece) = rx.recv() => match piece {
                        Piece::Tool { action, reply } => {
                            actions.push(action);
                            let _ = reply.send(Ok("done".to_owned().into()));
                        }
                        other => panic!("unexpected {other:?}"),
                    },
                    result = &mut client => break result.expect("client"),
                }
            }
        };
        (result, actions)
    }

    /// Sends raw bytes as one call and returns the parsed answer.
    async fn raw(helper: &Active, bytes: Vec<u8>) -> (Value, usize) {
        let (tx, mut rx) = mpsc::channel(8);
        let turn = Turn::new("", "", None, &tx, Duration::from_secs(5));
        let socket = helper.socket.clone();
        let client = async move {
            let mut stream = UnixStream::connect(socket).await.expect("connect");
            let _ = stream.write_all(&bytes).await;
            let _ = stream.shutdown().await;
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).await.expect("answer");
            serde_json::from_slice::<Value>(&answer).expect("json answer")
        };
        let answer = tokio::select! {
            fault = helper.serve(&turn) => panic!("serve ended: {fault:?}"),
            answer = client => answer,
        };
        let mut tools = 0;
        while rx.try_recv().is_ok() {
            tools += 1;
        }
        (answer, tools)
    }

    fn request(token: &str, bot: i64, session: i64, argv: &[&str]) -> Vec<u8> {
        let mut line = serde_json::to_vec(&json!({
            "token": token,
            "bot": bot,
            "session": session,
            "args": argv,
        }))
        .expect("request");
        line.push(b'\n');
        line
    }

    #[test]
    fn only_channel_commands_parse() {
        let ok = |items: &[&str]| action(&args(items));
        assert_eq!(
            ok(&["channel", "say", "slack", "hello\nworld"]).as_deref(),
            Some("/say slack hello\nworld")
        );
        assert_eq!(
            ok(&["channel", "react", "discord", "42", "\u{1F44D}"]).as_deref(),
            Some("/react discord 42 \u{1F44D}")
        );
        assert_eq!(
            ok(&["channel", "recent", "telegram"]).as_deref(),
            Some("/recent telegram")
        );
        let longest = "a".repeat(risk::MAX_SAY_CHARS);
        assert!(ok(&["channel", "say", "slack", &longest]).is_some());
        let too_long = "a".repeat(risk::MAX_SAY_CHARS + 1);
        let long_id = "1".repeat(129);
        let refused: &[&[&str]] = &[
            &[],
            &["channel"],
            &["channel", "say"],
            &["channel", "say", "slack"],
            &["channel", "say", "slack", "   "],
            &["channel", "say", "slack", "hi", "there"],
            &["channel", "say", "irc", "hi"],
            &["channel", "say", "Slack", "hi"],
            &["channel", "say", "slack@1", "hi"],
            &["channel", "say", "slack", &too_long],
            &["channel", "react", "slack", "1"],
            &["channel", "react", "slack", "1 2", "ok"],
            &["channel", "react", "slack", "1", "o k"],
            &["channel", "react", "slack", "", "ok"],
            &["channel", "react", "slack", "1/2", "ok"],
            &["channel", "react", "slack", &long_id, "ok"],
            &["channel", "recent", "slack", "10"],
            &["channel", "recent"],
            &["channel", "run", "slack", "ls"],
            &["run", "say", "slack", "hi"],
            &["/run", "ls"],
            &["channel", "/run", "slack", "ls"],
            &["node", "run", "slack", "ls"],
            &["Channel", "say", "slack", "hi"],
        ];
        for items in refused {
            assert_eq!(ok(items), None, "{items:?}");
        }
    }

    #[test]
    fn credential_is_recognized_as_one() {
        let first = token().expect("token");
        let second = token().expect("token");
        assert_ne!(*first, *second);
        assert!(first.starts_with(PREFIX));
        assert_eq!(first.len(), PREFIX.len() + 64);
        assert!(
            first[PREFIX.len()..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert_eq!(guard::check(&first), Err(Fault::Invalid));
        assert_eq!(
            guard::check(&format!("{TOKEN}={}", first.as_str())),
            Err(Fault::Invalid)
        );
        // Split across output deltas, it is never released.
        let (head, tail) = first.split_at(PREFIX.len() + 20);
        let mut stream = guard::Stream::default();
        let mut released = String::new();
        let mut refused = false;
        for delta in ["posting ", head, tail, " now"] {
            match stream.push(delta) {
                Ok(text) => released.push_str(&text),
                Err(_) => refused = true,
            }
        }
        refused |= stream.finish().is_err();
        assert!(refused);
        assert!(!released.contains(&first[PREFIX.len()..PREFIX.len() + 20]));
    }

    #[tokio::test]
    async fn a_prepared_helper_cannot_queue_calls_for_a_future_turn() {
        let program = std::env::current_exe().expect("test binary");
        let helper = Helper::with_program(&program, 7, 9).expect("prepare");
        let socket = helper.socket.clone();
        assert!(!Path::new(&socket).exists());
        assert!(UnixStream::connect(&socket).await.is_err());
        let active = helper.activate().expect("activate");
        UnixStream::connect(&socket).await.expect("active socket");
        drop(active);
        assert!(!Path::new(&socket).exists());
    }

    #[tokio::test]
    async fn directory_is_private_short_and_removed() {
        let helper = start(7, 9);
        let dir = helper._dir.path().to_path_buf();
        let meta = fs::symlink_metadata(&dir).expect("dir");
        assert_eq!(meta.permissions().mode() & 0o777, 0o700);
        assert!(dir.starts_with(BASE));
        // sun_path holds 104 bytes on macOS, 108 on Linux.
        assert!(helper.socket.len() < 100);
        let link = helper.bin().join("croffle");
        assert_eq!(
            fs::read_link(&link).expect("link"),
            std::env::current_exe().expect("exe")
        );
        let env = env_of(&helper);
        assert_eq!(env.len(), 4);
        assert_eq!(env[BOT], "7");
        assert_eq!(env[SESSION], "9");
        assert_eq!(Path::new(&env[SOCKET]), dir.join(SOCKET_NAME));
        assert!(
            env[TOKEN]
                .to_str()
                .is_some_and(|token| token.starts_with(PREFIX))
        );
        drop(helper);
        assert!(!dir.exists());
    }

    #[tokio::test]
    async fn a_call_goes_through_the_turn_tool() {
        let helper = start(1, 2);
        let env = env_of(&helper);
        let (result, actions) = run(
            &helper,
            env.clone(),
            args(&["channel", "say", "slack", "hello there"]),
        )
        .await;
        assert_eq!(result, Ok("done".to_owned()));
        assert_eq!(actions, ["/say slack hello there"]);
        let (result, actions) = run(&helper, env, args(&["channel", "recent", "discord"])).await;
        assert_eq!(result, Ok("done".to_owned()));
        assert_eq!(actions, ["/recent discord"]);
    }

    #[tokio::test]
    async fn missing_credential_is_refused() {
        let helper = start(1, 2);
        let mut env = env_of(&helper);
        env.remove(TOKEN);
        let (result, actions) = run(&helper, env, args(&["channel", "say", "slack", "hi"])).await;
        assert_eq!(result, Err(Failure::Outside));
        assert!(actions.is_empty());
        for token in ["", PREFIX] {
            let line = request(token, 1, 2, &["channel", "say", "slack", "hi"]);
            let (answer, tools) = raw(&helper, line).await;
            assert_eq!(answer, json!({ "error": "unauthorized" }));
            assert_eq!(tools, 0);
        }
        let line = br#"{"bot":1,"session":2,"args":["channel","say","slack","hi"]}"#.to_vec();
        let (answer, tools) = raw(&helper, line).await;
        assert_eq!(answer, json!({ "error": "invalid" }));
        assert_eq!(tools, 0);
    }

    #[tokio::test]
    async fn expired_credential_is_refused() {
        let ended = start(1, 2);
        let stale = env_of(&ended);
        let dir = ended._dir.path().to_path_buf();
        drop(ended);
        assert!(!dir.exists());
        let argv = args(&["channel", "say", "slack", "hi"]);
        let gone = stale.clone();
        let result =
            tokio::task::spawn_blocking(move || call(&argv, |name| gone.get(name).cloned()))
                .await
                .expect("client");
        assert_eq!(result, Err(Failure::Ended));
        // The next attempt of the same turn has its own credential.
        let next = start(1, 2);
        let mut env = env_of(&next);
        env.insert(TOKEN.to_owned(), stale[TOKEN].clone());
        let (result, actions) = run(&next, env, args(&["channel", "say", "slack", "hi"])).await;
        assert_eq!(result, Err(Failure::Refused(Fault::Unauthorized.code())));
        assert!(actions.is_empty());
    }

    #[tokio::test]
    async fn another_bot_or_session_is_refused() {
        let mine = start(1, 2);
        let other = start(3, 4);
        let argv = &["channel", "say", "slack", "hi"];
        // The other bot's turn, credential and all, on this turn's socket.
        let mut env = env_of(&other);
        env.insert(SOCKET.to_owned(), env_of(&mine)[SOCKET].clone());
        let (result, actions) = run(&mine, env, args(argv)).await;
        assert_eq!(result, Err(Failure::Refused(Fault::Unauthorized.code())));
        assert!(actions.is_empty());
        // This turn's credential claiming another bot or session.
        for (bot, session) in [(3, 2), (1, 4), (3, 4)] {
            let mut env = env_of(&mine);
            env.insert(BOT.to_owned(), bot.to_string().into());
            env.insert(SESSION.to_owned(), session.to_string().into());
            let (result, actions) = run(&mine, env, args(argv)).await;
            assert_eq!(result, Err(Failure::Refused(Fault::Forbidden.code())));
            assert!(actions.is_empty());
        }
    }

    #[tokio::test]
    async fn malformed_and_oversized_calls_are_refused() {
        let helper = start(1, 2);
        let token = helper.token.as_str().to_owned();
        let node = request(&token, 1, 2, &["channel", "run", "slack", "ls"]);
        let leak = request(&token, 1, 2, &["channel", "say", "slack", &token]);
        let mut big = vec![b' '; MAX_REQUEST];
        big.extend(request(&token, 1, 2, &["channel", "say", "slack", "hi"]));
        let extra = format!(
            r#"{{"token":"{token}","bot":1,"session":2,"args":["channel","recent","slack"],"as":"device"}}"#
        )
        .into_bytes();
        for line in [node, leak, big, extra, b"not json\n".to_vec(), Vec::new()] {
            let (answer, tools) = raw(&helper, line).await;
            assert_eq!(answer, json!({ "error": "invalid" }));
            assert_eq!(tools, 0);
        }
        let (result, actions) = run(
            &helper,
            env_of(&helper),
            args(&["channel", "say", "irc", "hi"]),
        )
        .await;
        assert_eq!(result, Err(Failure::Usage));
        assert!(actions.is_empty());
    }

    #[tokio::test]
    async fn calls_per_attempt_are_bounded() {
        let helper = start(1, 2);
        let token = helper.token.as_str().to_owned();
        for _ in 0..MAX_CALLS {
            let (answer, _) = raw(&helper, b"\n".to_vec()).await;
            assert_eq!(answer, json!({ "error": "invalid" }));
        }
        let line = request(&token, 1, 2, &["channel", "recent", "slack"]);
        let (answer, tools) = raw(&helper, line).await;
        assert_eq!(answer, json!({ "error": "limited" }));
        assert_eq!(tools, 0);
    }
}
