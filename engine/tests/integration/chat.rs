//! Shared chat against a real database: one roster and conversation for
//! every active device, AI turns stored as events with a fake Claude CLI,
//! turns of an unconfigured AI failed `unauthorized` while commands still
//! work, one turn per session, turns left open failed before the next one
//! and on recovery, cancellation and approvals bound to the running turn,
//! approvals decided by any active device with the deciding device
//! recorded, revoked or node keys locked out, typed channel commands
//! treated as chat, a turn whose run panics failed `unavailable`, risky
//! typed and AI actions run without approvals in the default automatic
//! approval mode, and a bot's stored approval policy deciding its typed
//! and AI actions over that fallback.

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::{self, Channels, Command, Sink};
use croffle_engine::chat::{self, Action, Bot, Chat};
use croffle_engine::config::ApprovalMode;
use croffle_engine::events::Events;
use croffle_engine::nodes::Hub;
use croffle_engine::{Fault, db, risk, settings};
use croffle_proto::v1;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::fakes::{CLAUDE_ALPHA, Fakes, TOKEN_A};
use crate::support::TestDb;

/// Deletes a path: the classifier must hold it for approval.
const RISKY: &str = "/run rm -rf /srv/data";
/// Profile directory of the signed-in fake Claude account.
const DIR: &str = "c4a7c4a7c4a7c4a7c4a7c4a7c4a7c4a7";
/// What the fake Claude account answers every prompt with.
const REPLY: &str = "Hello from alpha";

/// A linked room that records every command sent to it and never
/// receives anything.
pub struct Linked {
    platform: &'static str,
    room: &'static str,
    sent: Mutex<Vec<String>>,
}

impl Linked {
    pub fn new(platform: &'static str, room: &'static str) -> Arc<Self> {
        Arc::new(Self {
            platform,
            room,
            sent: Mutex::default(),
        })
    }

    pub fn sent(&self) -> Vec<String> {
        self.sent.lock().expect("sent lock").clone()
    }
}

#[async_trait::async_trait]
impl channels::Adapter for Linked {
    fn platform(&self) -> &'static str {
        self.platform
    }

    fn room(&self) -> &str {
        self.room
    }

    async fn receive(&self, _sink: &dyn Sink) -> Result<(), Fault> {
        std::future::pending().await
    }

    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let line = match command {
            Command::Say(text) => text.to_owned(),
            Command::React { message, emoji } => format!("{message} {emoji}"),
        };
        self.sent.lock().expect("sent lock").push(line);
        Ok(())
    }
}

/// A linked room whose adapter panics on every command, as a bug in a
/// turn's tool call would.
struct Panicking;

#[async_trait::async_trait]
impl channels::Adapter for Panicking {
    fn platform(&self) -> &'static str {
        "slack"
    }

    fn room(&self) -> &str {
        "C-PANIC"
    }

    async fn receive(&self, _sink: &dyn Sink) -> Result<(), Fault> {
        std::future::pending().await
    }

    async fn send(&self, _command: Command<'_>) -> Result<(), Fault> {
        panic!("channel adapter bug");
    }
}

/// Channels linking `rooms`, sponsored by `sponsor`.
pub fn linked(sponsor: i64, rooms: &[&Arc<Linked>]) -> Channels {
    let adapters = rooms
        .iter()
        .map(|room| Arc::clone(*room) as Arc<dyn channels::Adapter>)
        .collect();
    Channels::new(sponsor, adapters).expect("valid channels")
}

/// (kind, actor, bot, session, approval, text) of one stored event.
type Row = (String, i64, i64, i64, i64, String);

/// Every category of a bot's approval policy.
const CATEGORIES: [&str; 9] = [
    "commands",
    "computer",
    "channels",
    "soul",
    "skills",
    "schedules",
    "bots",
    "mcp",
    "mcp_setup",
];

/// Stores `bot`'s approval policy as `device` saves it: the categories in
/// `manual` wait for a device's decision, every other one is `auto`.
pub async fn store_approvals(pool: &PgPool, device: i64, bot: i64, manual: &[&str]) {
    let policy: serde_json::Map<String, Value> = CATEGORIES
        .iter()
        .map(|category| {
            let mode = if manual.contains(category) {
                "manual"
            } else {
                "auto"
            };
            ((*category).to_owned(), json!(mode))
        })
        .collect();
    let mut tx = pool.begin().await.expect("begin");
    let written = settings::put(
        &mut tx,
        device,
        &format!("bot.{bot}.approvals"),
        &Value::Object(policy),
        false,
    )
    .await;
    assert_eq!(written, Ok(true), "store approvals of bot {bot}");
    tx.commit().await.expect("commit approvals");
}

struct Fixture {
    db: TestDb,
    pool: PgPool,
    auth: Auth,
    events: Events,
    chat: Chat,
    paired: u8,
    /// The fake CLIs answering AI turns, removed when the fixture is.
    fakes: Option<Fakes>,
}

impl Fixture {
    /// A migrated database without an AI provider, so every AI turn fails
    /// `unauthorized`.
    async fn start() -> Self {
        // An unconfigured AI never touches the AI root.
        Self::with_ai(Ai::new(PathBuf::from("/nonexistent/croffle-ai")), None).await
    }

    /// A migrated database whose default provider is Claude with one
    /// signed-in fake account, so every bot answers with [`REPLY`].
    async fn answered() -> Self {
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
        fakes.sign_in("claude", DIR, TOKEN_A);
        let fx = Self::with_ai(ai, Some(fakes)).await;
        settings::seed_ai(&fx.pool, "claude")
            .await
            .expect("default provider");
        sqlx::query(
            "INSERT INTO croffle.ai_accounts (provider, label, dir) VALUES ('claude', 'alpha', $1)",
        )
        .bind(DIR)
        .execute(&fx.pool)
        .await
        .expect("add account");
        fx
    }

    async fn with_ai(ai: Ai, fakes: Option<Fakes>) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let events = Events::new(pool.clone());
        Self {
            auth: Auth::new(pool.clone()),
            chat: Chat::new(pool.clone(), events.clone(), ai, Hub::default()),
            events,
            pool,
            db,
            paired: 0,
            fakes,
        }
    }

    /// The fakes of an [`Fixture::answered`] fixture.
    fn fakes(&self) -> &Fakes {
        self.fakes.as_ref().expect("an answered fixture")
    }

    /// Pairs a new device of `kind`, each from its own documentation address.
    async fn pair(&mut self, kind: Kind) -> i64 {
        self.paired += 1;
        let token = self.auth.issue(kind).await.expect("issue pairing token");
        self.auth
            .redeem(
                &token,
                kind,
                IpAddr::V4(Ipv4Addr::new(192, 0, 2, self.paired)),
            )
            .await
            .expect("redeem pairing token")
            .id
    }

    async fn log(&self) -> Vec<Row> {
        let mut log = Vec::new();
        loop {
            let after = log.last().map_or(0, |(cursor, _)| *cursor);
            let page = self.events.page(after).await.expect("read events");
            if page.is_empty() {
                return log.into_iter().map(|(_, row)| row).collect();
            }
            log.extend(page.into_iter().map(|e| {
                (
                    e.cursor,
                    (
                        e.kind,
                        e.actor_id,
                        e.bot_id,
                        e.session_id,
                        e.approval_id,
                        e.text,
                    ),
                )
            }));
        }
    }

    async fn approval(&self, id: i64) -> (String, i64, Option<i64>) {
        sqlx::query_as(
            "SELECT state, requested_by, decided_by FROM croffle.approvals WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .expect("read approval")
    }

    /// (ai_turn, cancel_requested, lease held) of `session`.
    async fn session(&self, session: i64) -> (Option<i64>, bool, bool) {
        sqlx::query_as(
            "SELECT ai_turn, cancel_requested, lease IS NOT NULL \
             FROM croffle.sessions WHERE id = $1",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await
        .expect("read session")
    }

    /// Bootstraps through `device` and returns the default bot.
    async fn default_bot(&self, device: i64) -> Bot {
        self.chat.bootstrap(device).await.expect("bootstrap");
        let bots = self.chat.list(device).await.expect("list bots");
        bots.into_iter().next().expect("default bot exists")
    }

    /// Sends `RISKY` from `device` in manual approval mode and returns the
    /// pending approval's ID; any chat decides it.
    async fn request_approval(&self, device: i64, bot: &Bot) -> i64 {
        let sent = self
            .chat
            .clone()
            .with_approval_mode(ApprovalMode::Manual)
            .send(device, bot.session_id, RISKY, None, &Channels::default())
            .await;
        assert_eq!(sent, Ok(None));
        let log = self.log().await;
        let (kind, actor, bot_id, session_id, approval_id, text) =
            log.last().expect("approval event").clone();
        assert_eq!(
            (kind.as_str(), actor, bot_id, session_id, text.as_str()),
            ("approval_requested", device, bot.id, bot.session_id, RISKY)
        );
        assert!(approval_id > 0);
        approval_id
    }

    /// Marks an AI turn of `device` running in `bot`'s session, as a run
    /// in progress or one whose engine died would leave it, and returns it.
    async fn open_turn(&self, device: i64, bot: &Bot) -> i64 {
        let started = self
            .events
            .append(
                device,
                v1::Event {
                    kind: "ai_started".into(),
                    bot_id: bot.id,
                    session_id: bot.session_id,
                    ..v1::Event::default()
                },
            )
            .await
            .expect("append ai_started");
        sqlx::query("UPDATE croffle.sessions SET ai_turn = $2 WHERE id = $1")
            .bind(bot.session_id)
            .bind(started.cursor)
            .execute(&self.pool)
            .await
            .expect("open turn");
        started.cursor
    }

    /// A pending approval of an AI tool call in `turn`.
    async fn tool_approval(&self, device: i64, bot: &Bot, turn: i64) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(bot.session_id)
        .bind(device)
        .bind(RISKY)
        .bind(turn)
        .fetch_one(&self.pool)
        .await
        .expect("insert tool approval")
    }

    async fn finish(self) {
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

fn kinds(log: &[Row]) -> Vec<&str> {
    log.iter().map(|row| row.0.as_str()).collect()
}

/// The log without streamed `ai_delta` events, whose cut is not fixed.
fn settled(log: Vec<Row>) -> Vec<Row> {
    log.into_iter().filter(|row| row.0 != "ai_delta").collect()
}

/// Checks that every turn's `ai_delta` texts start its reply.
fn assert_deltas_start_replies(log: &[Row]) {
    let mut streamed = String::new();
    for (kind, _, _, _, _, text) in log {
        match kind.as_str() {
            "ai_started" => streamed.clear(),
            "ai_delta" => streamed.push_str(text),
            "assistant" => assert!(text.starts_with(&streamed), "{log:?}"),
            _ => {}
        }
    }
}

#[tokio::test]
async fn devices_share_one_roster_and_conversation() {
    let mut fx = Fixture::answered().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);

    let (first, second) = tokio::join!(fx.chat.bootstrap(a), fx.chat.bootstrap(b));
    assert_eq!((first, second), (Ok(()), Ok(())));
    assert_eq!(fx.chat.bootstrap(a).await, Ok(()));
    let roster = fx.chat.list(a).await.expect("list");
    assert_eq!(roster.len(), 1, "one default bot for all devices");
    assert_eq!(roster[0].name, "croffle");
    assert_eq!(fx.chat.list(b).await, Ok(roster.clone()));
    let default = roster[0].clone();
    assert_eq!(
        fx.chat.session_bot(b, default.session_id).await,
        Ok(default.id)
    );

    let research = fx.chat.create(b, "  Research  ").await.expect("create");
    let roster = fx.chat.list(a).await.expect("list");
    assert_eq!(roster.len(), 2);
    assert_eq!(
        (roster[1].name.as_str(), roster[1].session_id),
        ("Research", research)
    );

    // A writes in the default session, B answers in the same one; each
    // send returns once its reply is stored.
    for (device, text) in [(a, "hello there"), (b, "again and again")] {
        assert_eq!(
            fx.chat
                .send(device, default.session_id, text, None, &Channels::default())
                .await,
            Ok(None)
        );
        let prompt = fx.fakes().record("turn-claude-alpha");
        assert!(prompt.contains(text), "{prompt}");
    }
    assert_eq!(fx.session(default.session_id).await, (None, false, false));
    // B's turn continues the conversation A started.
    assert_eq!(
        fx.fakes().lines("threads-claude"),
        [
            format!("alpha start {CLAUDE_ALPHA} -"),
            format!("alpha resume {CLAUDE_ALPHA} -"),
        ]
    );

    let full = fx.log().await;
    assert_deltas_start_replies(&full);
    let log = settled(full);
    assert_eq!(
        kinds(&log),
        [
            "bot",
            "session",
            "bot",
            "session",
            "user",
            "ai_started",
            "assistant",
            "user",
            "ai_started",
            "assistant"
        ]
    );
    let bootstrapper = log[0].1;
    assert!(bootstrapper == a || bootstrapper == b);
    assert_eq!(
        log[0],
        (
            "bot".into(),
            bootstrapper,
            default.id,
            0,
            0,
            "croffle".into()
        )
    );
    assert_eq!(log[3].1, b, "B created the second bot");
    let turn = |row: &Row| (row.0.clone(), row.1, row.2, row.3, row.5.clone());
    let event = |kind: &str, device: i64, text: &str| {
        (
            kind.to_owned(),
            device,
            default.id,
            default.session_id,
            text.to_owned(),
        )
    };
    assert_eq!(
        log[4..].iter().map(turn).collect::<Vec<_>>(),
        [
            event("user", a, "hello there"),
            event("ai_started", a, ""),
            event("assistant", a, REPLY),
            event("user", b, "again and again"),
            event("ai_started", b, ""),
            event("assistant", b, REPLY),
        ]
    );
    fx.finish().await;
}

#[tokio::test]
async fn unconfigured_ai_fails_turns_and_commands_still_work() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;

    // No default stored at all, then the empty one an unset `CROFFLE_AI`
    // seeds: either way the turn fails without a reply.
    assert_eq!(
        fx.chat
            .send(a, bot.session_id, "hello", None, &Channels::default())
            .await,
        Ok(None)
    );
    settings::seed_ai(&fx.pool, "")
        .await
        .expect("seed no provider");
    assert_eq!(
        fx.chat
            .send(
                b,
                bot.session_id,
                "anyone there",
                None,
                &Channels::default()
            )
            .await,
        Ok(None)
    );
    assert_eq!(fx.session(bot.session_id).await, (None, false, false));
    let row = |kind: &str, device: i64, text: &str| {
        (
            kind.to_owned(),
            device,
            bot.id,
            bot.session_id,
            0,
            text.to_owned(),
        )
    };
    assert_eq!(
        fx.log().await[2..],
        [
            row("user", a, "hello"),
            row("ai_started", a, ""),
            row("ai_failed", a, "unauthorized"),
            row("user", b, "anyone there"),
            row("ai_started", b, ""),
            row("ai_failed", b, "unauthorized"),
        ]
    );

    // Node actions need no AI: an allowed one is returned for dispatch and
    // a risky one waits for approval, neither starting a turn.
    assert_eq!(
        fx.chat
            .send(a, bot.session_id, "/run pwd", None, &Channels::default())
            .await,
        Ok(Some(Action {
            session_id: bot.session_id,
            bot_id: bot.id,
            text: "/run pwd".into(),
        }))
    );
    fx.request_approval(b, &bot).await;
    assert_eq!(
        kinds(&fx.log().await)[8..],
        ["user", "user", "approval_requested"]
    );
    fx.finish().await;
}

#[tokio::test]
async fn another_device_approves_and_the_first_decision_wins() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;
    assert!(risk::requires_approval(RISKY), "test premise");

    let approval = fx.request_approval(a, &bot).await;
    assert_eq!(fx.approval(approval).await, ("pending".into(), a, None));

    let action = Action {
        session_id: bot.session_id,
        bot_id: bot.id,
        text: RISKY.into(),
    };
    assert_eq!(fx.chat.decide(b, approval, true).await, Ok(Some(action)));
    assert_eq!(
        fx.chat.decide(a, approval, false).await,
        Err(Fault::Conflict)
    );
    assert_eq!(
        fx.chat.decide(b, approval, true).await,
        Err(Fault::Conflict)
    );
    assert_eq!(fx.approval(approval).await, ("approved".into(), a, Some(b)));

    let log = fx.log().await;
    assert_eq!(
        log.last(),
        Some(&(
            "approval_approved".into(),
            b,
            bot.id,
            bot.session_id,
            approval,
            String::new()
        ))
    );
    assert_eq!(
        kinds(&log)[2..],
        ["user", "approval_requested", "approval_approved"],
        "one decision event, no AI turn"
    );

    // Concurrent answers from two devices: exactly one is recorded.
    let approval = fx.request_approval(a, &bot).await;
    let (from_a, from_b) = tokio::join!(
        fx.chat.decide(a, approval, false),
        fx.chat.decide(b, approval, true)
    );
    let (state, winner) = match (from_a, from_b) {
        (Ok(None), Err(Fault::Conflict)) => ("denied", a),
        (Err(Fault::Conflict), Ok(Some(_))) => ("approved", b),
        other => panic!("exactly one decision must win: {other:?}"),
    };
    assert_eq!(fx.approval(approval).await, (state.into(), a, Some(winner)));
    let decisions: Vec<_> = fx
        .log()
        .await
        .into_iter()
        .filter(|row| row.4 == approval && row.0 != "approval_requested")
        .collect();
    assert_eq!(decisions.len(), 1);
    assert_eq!(
        (decisions[0].0.as_str(), decisions[0].1),
        (format!("approval_{state}").as_str(), winner)
    );
    fx.finish().await;
}

#[tokio::test]
async fn denial_is_final_and_never_dispatches() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;
    let approval = fx.request_approval(a, &bot).await;

    assert_eq!(fx.chat.decide(b, approval, false).await, Ok(None));
    assert_eq!(
        fx.chat.decide(a, approval, true).await,
        Err(Fault::Conflict)
    );
    assert_eq!(fx.approval(approval).await, ("denied".into(), a, Some(b)));
    let log = fx.log().await;
    assert_eq!(
        log.last(),
        Some(&(
            "approval_denied".into(),
            b,
            bot.id,
            bot.session_id,
            approval,
            String::new()
        ))
    );

    assert_eq!(
        fx.chat.decide(a, approval + 1000, true).await,
        Err(Fault::Invalid)
    );
    assert_eq!(fx.chat.decide(a, 0, true).await, Err(Fault::Invalid));

    // A decision cannot be rewritten or removed in the database either.
    let rewrite = sqlx::query("UPDATE croffle.approvals SET state = 'approved' WHERE id = $1")
        .bind(approval)
        .execute(&fx.pool)
        .await;
    assert!(rewrite.is_err());
    let delete = sqlx::query("DELETE FROM croffle.approvals WHERE id = $1")
        .bind(approval)
        .execute(&fx.pool)
        .await;
    assert!(delete.is_err());
    assert_eq!(fx.log().await, log, "failed calls store nothing");
    fx.finish().await;
}

#[tokio::test]
async fn revoked_and_node_keys_are_locked_out() {
    let mut fx = Fixture::start().await;
    let (a, b, c) = (
        fx.pair(Kind::Device).await,
        fx.pair(Kind::Device).await,
        fx.pair(Kind::Device).await,
    );
    let node = fx.pair(Kind::Node).await;
    let bot = fx.default_bot(a).await;
    let approval = fx.request_approval(a, &bot).await;
    let turn = fx.open_turn(a, &bot).await;

    fx.auth.revoke(b).await.expect("revoke b");
    let log = fx.log().await;
    for (device, fault) in [
        (b, Fault::Unauthorized),
        (node, Fault::Forbidden),
        (i64::MAX, Fault::Unauthorized),
    ] {
        assert_eq!(fx.chat.bootstrap(device).await, Err(fault));
        assert_eq!(fx.chat.list(device).await, Err(fault));
        assert_eq!(fx.chat.create(device, "intruder").await, Err(fault));
        assert_eq!(
            fx.chat.session_bot(device, bot.session_id).await,
            Err(fault)
        );
        assert_eq!(
            fx.chat
                .send(device, bot.session_id, "hi", None, &Channels::default())
                .await,
            Err(fault)
        );
        assert_eq!(fx.chat.decide(device, approval, true).await, Err(fault));
        assert_eq!(
            fx.chat.cancel(device, bot.session_id, turn).await,
            Err(fault)
        );
    }
    assert_eq!(fx.approval(approval).await, ("pending".into(), a, None));
    assert_eq!(fx.session(bot.session_id).await, (Some(turn), false, false));
    assert_eq!(fx.log().await, log, "locked-out keys store nothing");

    // The requester is revoked too; a third active device can still decide.
    fx.auth.revoke(a).await.expect("revoke a");
    assert_eq!(
        fx.chat.decide(a, approval, true).await,
        Err(Fault::Unauthorized)
    );
    let action = Action {
        session_id: bot.session_id,
        bot_id: bot.id,
        text: RISKY.into(),
    };
    assert_eq!(fx.chat.decide(c, approval, true).await, Ok(Some(action)));
    assert_eq!(fx.approval(approval).await, ("approved".into(), a, Some(c)));
    fx.finish().await;
}

#[tokio::test]
async fn allowed_actions_and_invalid_input() {
    let mut fx = Fixture::start().await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    assert!(!risk::requires_approval("/run pwd"), "test premise");

    let sent = fx
        .chat
        .send(a, bot.session_id, "/run pwd", None, &Channels::default())
        .await;
    assert_eq!(
        sent,
        Ok(Some(Action {
            session_id: bot.session_id,
            bot_id: bot.id,
            text: "/run pwd".into(),
        }))
    );
    let log = fx.log().await;
    assert_eq!(kinds(&log)[2..], ["user"], "no approval and no AI turn");

    let oversized = "x".repeat(croffle_proto::MAX_CHAT_TEXT_BYTES + 1);
    // Built here so that no credential-shaped literal sits in the source.
    let credential = format!("use Authorization: Bearer {}", "Zq9vT2".repeat(8));
    for (session, text) in [
        (bot.session_id, ""),
        (bot.session_id, " \n\t"),
        (bot.session_id, "nul\0byte"),
        (bot.session_id, oversized.as_str()),
        (bot.session_id, credential.as_str()),
        (bot.session_id + 1000, "hello"),
        (0, "hello"),
    ] {
        assert_eq!(
            fx.chat
                .send(a, session, text, None, &Channels::default())
                .await,
            Err(Fault::Invalid)
        );
    }
    assert_eq!(
        fx.chat.session_bot(a, bot.session_id + 1000).await,
        Err(Fault::Invalid)
    );
    let long = "n".repeat(65);
    for name in ["", "   ", "a\nb", "tab\there", long.as_str()] {
        assert_eq!(
            fx.chat.create(a, name).await,
            Err(Fault::Invalid),
            "{name:?}"
        );
    }
    assert_eq!(fx.log().await, log, "rejected input stores nothing");

    for n in 1..64 {
        fx.chat
            .create(a, &format!("bot {n}"))
            .await
            .expect("create");
    }
    assert_eq!(fx.chat.create(a, "one too many").await, Err(Fault::Limited));
    fx.finish().await;
}

#[tokio::test]
async fn one_turn_per_session_across_devices() {
    let mut fx = Fixture::answered().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;
    let other = fx.chat.create(a, "other").await.expect("create");

    // Another turn holds the session's lease.
    let hold = |expires: &'static str| {
        sqlx::query(
            "UPDATE croffle.sessions SET lease = nextval('croffle.session_leases'), \
             lease_expires = now() + $2::interval WHERE id = $1",
        )
        .bind(bot.session_id)
        .bind(expires)
        .execute(&fx.pool)
    };
    hold("1 hour").await.expect("hold lease");
    let log = fx.log().await;
    for device in [a, b] {
        assert_eq!(
            fx.chat
                .send(device, bot.session_id, "second", None, &Channels::default())
                .await,
            Err(Fault::Conflict)
        );
    }
    assert_eq!(fx.log().await, log, "a refused turn stores nothing");

    // Other bots answer meanwhile.
    assert_eq!(
        fx.chat
            .send(b, other, "elsewhere", None, &Channels::default())
            .await,
        Ok(None)
    );

    // An expired lease belongs to a dead engine and is free again, and a
    // finished turn frees its lease at once.
    hold("-1 second").await.expect("expire lease");
    for text in ["third", "fourth"] {
        assert_eq!(
            fx.chat
                .send(b, bot.session_id, text, None, &Channels::default())
                .await,
            Ok(None)
        );
        assert_eq!(fx.session(bot.session_id).await, (None, false, false));
    }

    let replies: Vec<_> = fx
        .log()
        .await
        .into_iter()
        .filter(|row| row.0 == "assistant")
        .map(|row| (row.1, row.3, row.5))
        .collect();
    assert_eq!(
        replies,
        [
            (b, other, REPLY.into()),
            (b, bot.session_id, REPLY.into()),
            (b, bot.session_id, REPLY.into()),
        ]
    );
    fx.finish().await;
}

#[tokio::test]
async fn cancellation_names_the_running_turn() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;

    // Nothing runs yet.
    assert_eq!(
        fx.chat.cancel(b, bot.session_id, 1).await,
        Err(Fault::Conflict)
    );
    for (session, turn) in [(0, 1), (bot.session_id, 0), (bot.session_id + 1000, 1)] {
        assert_eq!(fx.chat.cancel(b, session, turn).await, Err(Fault::Invalid));
    }

    // Any active device may cancel the running turn, named by its cursor;
    // a stale cursor is refused.
    let turn = fx.open_turn(a, &bot).await;
    assert_eq!(
        fx.chat.cancel(b, bot.session_id, turn - 1).await,
        Err(Fault::Conflict)
    );
    assert_eq!(fx.session(bot.session_id).await, (Some(turn), false, false));
    assert_eq!(fx.chat.cancel(b, bot.session_id, turn).await, Ok(()));
    assert_eq!(fx.chat.cancel(a, bot.session_id, turn).await, Ok(()));
    assert_eq!(fx.session(bot.session_id).await, (Some(turn), true, false));
    fx.finish().await;
}

#[tokio::test]
async fn tool_approvals_are_decided_only_for_their_running_turn() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;
    let turn = fx.open_turn(a, &bot).await;
    let current = fx.tool_approval(a, &bot, turn).await;
    let stale = fx.tool_approval(a, &bot, turn - 1).await;
    let cancelled = fx.tool_approval(a, &bot, turn).await;

    // The waiting turn dispatches an approved tool call, not the caller.
    assert_eq!(fx.chat.decide(b, current, true).await, Ok(None));
    assert_eq!(fx.approval(current).await, ("approved".into(), a, Some(b)));
    assert_eq!(
        fx.log().await.last(),
        Some(&(
            "approval_approved".into(),
            b,
            bot.id,
            bot.session_id,
            current,
            String::new()
        ))
    );

    // An earlier turn's call, or one of a turn being cancelled, is not
    // decided at all.
    let log = fx.log().await;
    assert_eq!(fx.chat.decide(b, stale, true).await, Err(Fault::Conflict));
    fx.chat
        .cancel(b, bot.session_id, turn)
        .await
        .expect("cancel");
    assert_eq!(
        fx.chat.decide(b, cancelled, true).await,
        Err(Fault::Conflict)
    );
    for approval in [stale, cancelled] {
        assert_eq!(fx.approval(approval).await, ("pending".into(), a, None));
    }
    assert_eq!(fx.log().await, log);
    fx.finish().await;
}

#[tokio::test]
async fn turns_left_open_fail_before_the_next_turn_and_on_recovery() {
    let mut fx = Fixture::answered().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;

    // A run that was dropped left its turn and a tool approval open; the
    // next message closes both first, on behalf of the turn's device.
    let turn = fx.open_turn(a, &bot).await;
    let approval = fx.tool_approval(a, &bot, turn).await;
    let before = fx.log().await.len();
    assert_eq!(
        fx.chat
            .send(b, bot.session_id, "next one", None, &Channels::default())
            .await,
        Ok(None)
    );
    let log = settled(fx.log().await);
    let row = |kind: &str, device: i64, approval: i64, text: &str| {
        (
            kind.to_owned(),
            device,
            bot.id,
            bot.session_id,
            approval,
            text.to_owned(),
        )
    };
    assert_eq!(
        log[before..],
        [
            row("approval_denied", a, approval, "expired"),
            row("ai_failed", a, 0, "unavailable"),
            row("user", b, 0, "next one"),
            row("ai_started", b, 0, ""),
            row("assistant", b, 0, REPLY),
        ]
    );
    assert_eq!(fx.approval(approval).await, ("denied".into(), a, Some(a)));
    assert_eq!(fx.session(bot.session_id).await, (None, false, false));

    // An engine that stopped mid-turn left the turn, its cancel request,
    // and its lease; startup recovery fails the turn as interrupted, not
    // as a provider failure, and frees the lease.
    let turn = fx.open_turn(b, &bot).await;
    sqlx::query(
        "UPDATE croffle.sessions SET cancel_requested = true, \
         lease = nextval('croffle.session_leases'), lease_expires = now() + interval '1 hour' \
         WHERE id = $1",
    )
    .bind(bot.session_id)
    .execute(&fx.pool)
    .await
    .expect("leave lease");
    let before = fx.log().await.len();
    chat::recover(&fx.pool).await.expect("recover");
    chat::recover(&fx.pool).await.expect("recover again");
    let log = fx.log().await;
    assert_eq!(log[before..], [row("ai_failed", b, 0, chat::INTERRUPTED)]);
    assert_eq!(fx.session(bot.session_id).await, (None, false, false));
    assert_eq!(
        fx.chat.cancel(a, bot.session_id, turn).await,
        Err(Fault::Conflict)
    );
    assert_eq!(
        fx.chat
            .send(
                a,
                bot.session_id,
                "after restart",
                None,
                &Channels::default()
            )
            .await,
        Ok(None)
    );
    fx.finish().await;
}

#[tokio::test]
async fn a_panicking_turn_fails_unavailable_and_the_session_goes_on() {
    let mut fx = Fixture::answered().await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    let channels = Channels::new(a, vec![Arc::new(Panicking) as Arc<dyn channels::Adapter>])
        .expect("valid channels");
    fx.fakes().plan("claude", TOKEN_A, "tool");
    fx.fakes().action("/say slack hello");
    let start = fx.log().await.len();

    // The tool call panics inside the running turn.
    assert_eq!(
        fx.chat
            .send(a, bot.session_id, "greet the room", None, &channels)
            .await,
        Ok(None)
    );
    let turn: Vec<_> = settled(fx.log().await.split_off(start))
        .into_iter()
        .map(|(kind, actor, bot_id, session, _, text)| (kind, actor, bot_id, session, text))
        .collect();
    let expected = [
        ("user", "greet the room"),
        ("ai_started", ""),
        ("ai_tool", "/say slack hello"),
        ("ai_failed", "unavailable"),
    ]
    .map(|(kind, text)| (kind.to_owned(), a, bot.id, bot.session_id, text.to_owned()));
    assert_eq!(turn, expected);
    assert_eq!(fx.session(bot.session_id).await, (None, false, false));

    fx.fakes().plan("claude", TOKEN_A, "reply");
    let start = fx.log().await.len();
    assert_eq!(
        fx.chat
            .send(a, bot.session_id, "again", None, &channels)
            .await,
        Ok(None)
    );
    let next = settled(fx.log().await.split_off(start));
    assert_eq!(
        kinds(&next),
        ["user", "ai_started", "assistant"],
        "nothing of the panicked turn is closed again"
    );
    assert_eq!(next[2].5, REPLY);
    assert_eq!(fx.session(bot.session_id).await, (None, false, false));
    fx.finish().await;
}

#[tokio::test]
async fn typed_channel_commands_are_chat() {
    let mut fx = Fixture::answered().await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    let room = Linked::new("slack", "C-FIRST");
    let channels = linked(a, &[&room]);

    for text in [
        "/say slack hello",
        "/react slack 1712345678.000100 thumbsup",
        "/say slack the token rotated",
        "/say@1 slack hello",
        "/say irc hello",
        "/say discord hello",
    ] {
        assert_eq!(
            fx.chat.send(a, bot.session_id, text, None, &channels).await,
            Ok(None),
            "{text}"
        );
        // The command reached the AI as its prompt.
        let prompt = fx.fakes().record("turn-claude-alpha");
        assert!(prompt.contains(text), "{text}: {prompt}");
    }
    let replies: Vec<_> = settled(fx.log().await)
        .into_iter()
        .filter(|row| row.0 == "assistant")
        .map(|row| row.5)
        .collect();
    assert_eq!(replies, [REPLY; 6]);
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&fx.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0, "no approval, nothing to dispatch");
    assert_eq!(room.sent(), Vec::<String>::new());
    fx.finish().await;
}

#[tokio::test]
async fn automatic_mode_dispatches_risky_typed_actions() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let node = fx.pair(Kind::Node).await;
    let bot = fx.default_bot(a).await;
    assert!(risk::requires_approval(RISKY), "test premise");

    let action = Action {
        session_id: bot.session_id,
        bot_id: bot.id,
        text: RISKY.into(),
    };
    assert_eq!(
        fx.chat
            .send(a, bot.session_id, RISKY, None, &Channels::default())
            .await,
        Ok(Some(action.clone()))
    );
    let ticket = fx.chat.queue(bot.session_id).expect("queue");
    assert_eq!(
        fx.chat
            .send_queued(ticket, b, RISKY, None, &Channels::default())
            .await,
        Ok(Some(action))
    );
    let row = |device: i64| {
        (
            "user".to_owned(),
            device,
            bot.id,
            bot.session_id,
            0,
            RISKY.to_owned(),
        )
    };
    let log = fx.log().await;
    assert_eq!(log[2..], [row(a), row(b)], "no approval and no AI turn");
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&fx.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);

    // Revoked devices and node keys still dispatch nothing.
    fx.auth.revoke(b).await.expect("revoke b");
    for (device, fault) in [(b, Fault::Unauthorized), (node, Fault::Forbidden)] {
        assert_eq!(
            fx.chat
                .send(device, bot.session_id, RISKY, None, &Channels::default())
                .await,
            Err(fault)
        );
    }
    assert_eq!(fx.log().await, log, "locked-out keys store nothing");
    fx.finish().await;
}

#[tokio::test]
async fn automatic_mode_runs_risky_tool_calls_of_a_turn() {
    let mut fx = Fixture::answered().await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    let room = Linked::new("slack", "C-FIRST");
    let channels = linked(a, &[&room]);
    let sensitive = "/say slack the password list moved";
    assert!(risk::requires_approval(sensitive), "test premise");
    fx.fakes().plan("claude", TOKEN_A, "tool");
    fx.fakes().action(sensitive);
    let start = fx.log().await.len();

    assert_eq!(
        fx.chat
            .send(a, bot.session_id, "tell the room", None, &channels)
            .await,
        Ok(None)
    );
    let row = |kind: &str, text: &str| {
        (
            kind.to_owned(),
            a,
            bot.id,
            bot.session_id,
            0,
            text.to_owned(),
        )
    };
    assert_eq!(
        settled(fx.log().await.split_off(start)),
        [
            row("user", "tell the room"),
            row("ai_started", ""),
            row("ai_tool", sensitive),
            row("result", "sent"),
            row("assistant", "tool done"),
        ]
    );
    assert_eq!(room.sent(), ["the password list moved"]);
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&fx.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    fx.finish().await;
}

/// Typed actions follow the policy of the session's bot, category by
/// category, over the automatic fallback; a policy saved later decides the
/// next message and leaves an approval it asked for pending.
#[tokio::test]
async fn typed_actions_follow_their_bots_approval_policy() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;
    fx.chat.create(a, "second").await.expect("add bot");
    let second = fx
        .chat
        .list(a)
        .await
        .expect("list bots")
        .into_iter()
        .find(|listed| listed.id != bot.id)
        .expect("second bot");
    let click = r#"/computer {"type":"click","x":1,"y":2}"#;
    assert!(risk::requires_approval(click), "test premise");
    let action = |bot: &Bot, text: &str| {
        Some(Action {
            session_id: bot.session_id,
            bot_id: bot.id,
            text: text.into(),
        })
    };
    let send = |bot: &Bot, text: &'static str| {
        let (chat, session) = (fx.chat.clone(), bot.session_id);
        async move {
            chat.send(a, session, text, None, &Channels::default())
                .await
        }
    };
    store_approvals(&fx.pool, b, bot.id, &["commands"]).await;

    // Commands and files wait; computer use is dispatched.
    assert_eq!(send(&bot, RISKY).await, Ok(None));
    let held = fx.log().await.last().expect("approval event").clone();
    assert_eq!(
        (held.0.as_str(), held.2, held.5.as_str()),
        ("approval_requested", bot.id, RISKY)
    );
    let held = held.4;
    assert_eq!(send(&bot, click).await, Ok(action(&bot, click)));
    // A bot without a policy takes the automatic fallback.
    assert_eq!(send(&second, RISKY).await, Ok(action(&second, RISKY)));

    // A later policy decides the next message, never the waiting one.
    store_approvals(&fx.pool, b, bot.id, &[]).await;
    assert_eq!(send(&bot, RISKY).await, Ok(action(&bot, RISKY)));
    assert_eq!(fx.approval(held).await, ("pending".into(), a, None));
    assert_eq!(fx.chat.decide(b, held, true).await, Ok(action(&bot, RISKY)));
    assert_eq!(fx.approval(held).await, ("approved".into(), a, Some(b)));
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&fx.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 1);

    // Under an all-auto policy a revoked device still dispatches nothing.
    fx.auth.revoke(b).await.expect("revoke b");
    assert_eq!(
        fx.chat
            .send(b, bot.session_id, RISKY, None, &Channels::default())
            .await,
        Err(Fault::Unauthorized)
    );
    fx.finish().await;
}

/// A tool call of an AI turn follows the stored policy of the bot that
/// answers, even where the fallback is manual.
#[tokio::test]
async fn tool_calls_follow_their_bots_policy_over_a_manual_fallback() {
    let mut fx = Fixture::answered().await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    let chat = fx.chat.clone().with_approval_mode(ApprovalMode::Manual);
    let room = Linked::new("slack", "C-FIRST");
    let channels = linked(a, &[&room]);
    let sensitive = "/say slack the password list moved";
    assert!(risk::requires_approval(sensitive), "test premise");
    store_approvals(&fx.pool, a, bot.id, &["commands", "computer"]).await;
    fx.fakes().plan("claude", TOKEN_A, "tool");
    fx.fakes().action(sensitive);
    let start = fx.log().await.len();

    let sent = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        chat.send(a, bot.session_id, "tell the room", None, &channels),
    )
    .await
    .expect("the turn asks no one");
    assert_eq!(sent, Ok(None));
    let kinds: Vec<String> = settled(fx.log().await.split_off(start))
        .into_iter()
        .map(|row| row.0)
        .collect();
    assert_eq!(
        kinds,
        ["user", "ai_started", "ai_tool", "result", "assistant"],
        "no approval is requested"
    );
    assert_eq!(room.sent(), ["the password list moved"]);
    let approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
        .fetch_one(&fx.pool)
        .await
        .expect("count approvals");
    assert_eq!(approvals, 0);
    fx.finish().await;
}

impl Fixture {
    /// Adds bot `name` through `device`.
    async fn add_bot(&self, device: i64, name: &str) -> Bot {
        let session = self.chat.create(device, name).await.expect("add bot");
        self.chat
            .list(device)
            .await
            .expect("list bots")
            .into_iter()
            .find(|bot| bot.session_id == session)
            .expect("new bot listed")
    }

    /// A group chat of `members`, led by the first.
    async fn group(&self, members: &[&Bot]) -> i64 {
        let ids: Vec<i64> = members.iter().map(|bot| bot.id).collect();
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, members, is_primary, title) \
             VALUES ($1, $2, false, 'Room') RETURNING id",
        )
        .bind(ids[0])
        .bind(&ids)
        .fetch_one(&self.pool)
        .await
        .expect("add group")
    }

    /// Marks one AI turn of `device` per bot of `bots` running at once in
    /// group `session`, as a batch in progress or one whose engine died
    /// would leave them, and returns them in order: the first is the
    /// session's `ai_turn`, the others its `parallel_turns`.
    async fn open_batch(&self, device: i64, session: i64, bots: &[i64]) -> Vec<i64> {
        let mut turns = Vec::new();
        for &bot in bots {
            let started = v1::Event {
                kind: "ai_started".into(),
                bot_id: bot,
                session_id: session,
                ..v1::Event::default()
            };
            let started = self
                .events
                .append(device, started)
                .await
                .expect("append ai_started");
            turns.push(started.cursor);
        }
        sqlx::query("UPDATE croffle.sessions SET ai_turn = $2, parallel_turns = $3 WHERE id = $1")
            .bind(session)
            .bind(turns[0])
            .bind(&turns[1..])
            .execute(&self.pool)
            .await
            .expect("open batch");
        turns
    }

    /// A pending approval of a tool call of `bot` in its `turn` of group
    /// `session`, asked for as a running turn asks: with its
    /// `approval_requested` event.
    async fn member_approval(&self, device: i64, bot: i64, session: i64, turn: i64) -> i64 {
        let approval: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.approvals (session_id, requested_by, action, ai_turn) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(session)
        .bind(device)
        .bind(RISKY)
        .bind(turn)
        .fetch_one(&self.pool)
        .await
        .expect("insert tool approval");
        let requested = v1::Event {
            kind: "approval_requested".into(),
            bot_id: bot,
            session_id: session,
            approval_id: approval,
            text: RISKY.into(),
            ..v1::Event::default()
        };
        self.events
            .append(device, requested)
            .await
            .expect("append approval_requested");
        approval
    }

    /// (ai_turn, parallel_turns, cancel_requested) of `session`.
    async fn batch(&self, session: i64) -> (Option<i64>, Vec<i64>, bool) {
        sqlx::query_as(
            "SELECT ai_turn, parallel_turns, cancel_requested FROM croffle.sessions WHERE id = $1",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await
        .expect("read batch")
    }
}

/// A group batch left open by dropped runs or a stopped engine: each of its
/// turns is live, so a tool call of any is decided for its own bot until a
/// cancel of any one stops the whole batch; the next message fails every
/// open turn as `unavailable`, and startup recovery fails each as
/// interrupted, each under its own bot and actor with its own approvals
/// expired, and frees the lease.
#[tokio::test]
async fn open_group_batches_end_turn_by_turn_under_their_own_bots() {
    let mut fx = Fixture::start().await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let lead = fx.default_bot(a).await;
    let bea = fx.add_bot(a, "Bea").await;
    let room = fx.group(&[&lead, &bea]).await;
    let row = |kind: &str, device: i64, bot: &Bot, approval: i64, text: &str| {
        (
            kind.to_owned(),
            device,
            bot.id,
            room,
            approval,
            text.to_owned(),
        )
    };

    let turns = fx.open_batch(a, room, &[lead.id, bea.id]).await;
    assert_eq!(
        fx.batch(room).await,
        (Some(turns[0]), vec![turns[1]], false)
    );
    let lead_call = fx.member_approval(a, lead.id, room, turns[0]).await;
    let bea_call = fx.member_approval(a, bea.id, room, turns[1]).await;
    assert_eq!(fx.chat.decide(b, bea_call, true).await, Ok(None));
    assert_eq!(
        fx.log().await.last(),
        Some(&row("approval_approved", b, &bea, bea_call, ""))
    );

    // Cancelling Bea's turn stops the lead's too: no call of the batch is
    // decided any more, and the flag stays until the turns end.
    let bea_late = fx.member_approval(a, bea.id, room, turns[1]).await;
    assert_eq!(fx.chat.cancel(b, room, turns[1]).await, Ok(()));
    assert_eq!(fx.batch(room).await, (Some(turns[0]), vec![turns[1]], true));
    for call in [lead_call, bea_late] {
        assert_eq!(fx.chat.decide(b, call, true).await, Err(Fault::Conflict));
        assert_eq!(fx.approval(call).await, ("pending".into(), a, None));
    }

    // The next message closes both turns first, each named for its bot and
    // with its own approvals.
    let before = fx.log().await.len();
    assert_eq!(
        fx.chat
            .send(b, room, "@Bea next one", None, &Channels::default())
            .await,
        Ok(None)
    );
    let log = settled(fx.log().await);
    assert_eq!(
        log[before..before + 6],
        [
            row("approval_denied", a, &lead, lead_call, "expired"),
            row("ai_failed", a, &lead, 0, "unavailable"),
            row("approval_denied", a, &bea, bea_late, "expired"),
            row("ai_failed", a, &bea, 0, "unavailable"),
            row("user", b, &bea, 0, "@Bea next one"),
            row("ai_started", b, &bea, 0, ""),
        ]
    );
    assert_eq!(
        kinds(&log[before + 6..]),
        ["ai_failed"],
        "the unconfigured AI fails Bea's turn"
    );
    assert_eq!(log.last().map(|row| row.2), Some(bea.id));
    assert_eq!(fx.batch(room).await, (None, vec![], false));

    // An engine that stopped mid-batch left its turns, a pending call, the
    // cancel request, and the lease; recovery fails each turn once.
    let turns = fx.open_batch(b, room, &[bea.id, lead.id]).await;
    let call = fx.member_approval(b, lead.id, room, turns[1]).await;
    sqlx::query(
        "UPDATE croffle.sessions SET cancel_requested = true, \
         lease = nextval('croffle.session_leases'), lease_expires = now() + interval '1 hour' \
         WHERE id = $1",
    )
    .bind(room)
    .execute(&fx.pool)
    .await
    .expect("leave lease");
    let before = fx.log().await.len();
    chat::recover(&fx.pool).await.expect("recover");
    chat::recover(&fx.pool).await.expect("recover again");
    assert_eq!(
        fx.log().await[before..],
        [
            row("ai_failed", b, &bea, 0, chat::INTERRUPTED),
            row("approval_denied", b, &lead, call, "expired"),
            row("ai_failed", b, &lead, 0, chat::INTERRUPTED),
        ]
    );
    assert_eq!(fx.batch(room).await, (None, vec![], false));
    assert_eq!(fx.session(room).await, (None, false, false));
    for turn in turns {
        assert_eq!(fx.chat.cancel(a, room, turn).await, Err(Fault::Conflict));
    }
    fx.finish().await;
}
