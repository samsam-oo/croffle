//! Shared chat against a real database: one roster and conversation for
//! every active device, approvals decided by any active device with the
//! deciding device recorded, revoked or node keys locked out, and channel
//! commands bound to the room linked when they were requested.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use croffle_engine::ai::Adapter;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::{self, Channels, Command, Sink};
use croffle_engine::chat::{Action, Bot, Chat};
use croffle_engine::events::Events;
use croffle_engine::{Fault, db, risk};
use sqlx::PgPool;
use tokio::sync::{Notify, mpsc};

use crate::support::TestDb;

/// Deletes a path: the classifier must hold it for approval.
const RISKY: &str = "/run rm -rf /srv/data";

/// Replies with the prompt reversed, streamed as one delta. Like every
/// adapter, it ignores a client that stopped listening.
#[derive(Default)]
struct Parrot {
    calls: AtomicUsize,
}

#[async_trait::async_trait]
impl Adapter for Parrot {
    async fn complete(&self, prompt: &str, delta: mpsc::Sender<String>) -> Result<String, Fault> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let reply: String = prompt.chars().rev().collect();
        // A send fails only when the client went away; the stored reply
        // still reaches every other device.
        let _ = delta.send(reply.clone()).await;
        Ok(reply)
    }
}

/// Holds every reply until the test releases it.
#[derive(Default)]
struct Gate {
    entered: Notify,
    release: Notify,
}

#[async_trait::async_trait]
impl Adapter for Gate {
    async fn complete(&self, prompt: &str, _delta: mpsc::Sender<String>) -> Result<String, Fault> {
        self.entered.notify_one();
        self.release.notified().await;
        Ok(prompt.to_owned())
    }
}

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

struct Fixture {
    db: TestDb,
    pool: PgPool,
    auth: Auth,
    events: Events,
    chat: Chat,
    paired: u8,
}

impl Fixture {
    async fn start(adapter: Arc<dyn Adapter>) -> Self {
        let db = TestDb::create().await;
        let pool = db.pool().await;
        db::migrate(&pool).await.expect("migrate test database");
        let events = Events::new(pool.clone());
        Self {
            auth: Auth::new(pool.clone()),
            chat: Chat::new(pool.clone(), events.clone(), adapter),
            events,
            pool,
            db,
            paired: 0,
        }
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
        self.events
            .page(0)
            .await
            .expect("read events")
            .into_iter()
            .map(|e| {
                (
                    e.kind,
                    e.actor_id,
                    e.bot_id,
                    e.session_id,
                    e.approval_id,
                    e.text,
                )
            })
            .collect()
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

    /// Bootstraps through `device` and returns the default bot.
    async fn default_bot(&self, device: i64) -> Bot {
        self.chat.bootstrap(device).await.expect("bootstrap");
        let bots = self.chat.list(device).await.expect("list bots");
        bots.into_iter().next().expect("default bot exists")
    }

    /// Sends `RISKY` from `device` and returns the pending approval's ID.
    async fn request_approval(&self, device: i64, bot: &Bot) -> i64 {
        let (delta, _deltas) = mpsc::channel(8);
        let sent = self
            .chat
            .send(device, bot.session_id, RISKY, &Channels::default(), delta)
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

    async fn finish(self) {
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

fn kinds(log: &[Row]) -> Vec<&str> {
    log.iter().map(|row| row.0.as_str()).collect()
}

#[tokio::test]
async fn devices_share_one_roster_and_conversation() {
    let parrot = Arc::new(Parrot::default());
    let mut fx = Fixture::start(parrot.clone()).await;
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

    // A writes in the default session, B answers in the same one.
    let (delta, mut deltas) = mpsc::channel(8);
    assert_eq!(
        fx.chat
            .send(a, default.session_id, "hello", &Channels::default(), delta)
            .await,
        Ok(None)
    );
    assert_eq!(deltas.recv().await.as_deref(), Some("olleh"));
    // B stopped listening before its reply: the reply is still stored.
    let (delta, deltas) = mpsc::channel(8);
    drop(deltas);
    assert_eq!(
        fx.chat
            .send(b, default.session_id, "again", &Channels::default(), delta)
            .await,
        Ok(None)
    );
    assert_eq!(parrot.calls.load(Ordering::SeqCst), 2);

    let log = fx.log().await;
    assert_eq!(
        kinds(&log),
        [
            "bot",
            "session",
            "bot",
            "session",
            "user",
            "assistant",
            "user",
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
    assert_eq!(
        log[4..].iter().map(turn).collect::<Vec<_>>(),
        [
            (
                "user".into(),
                a,
                default.id,
                default.session_id,
                "hello".into()
            ),
            (
                "assistant".into(),
                a,
                default.id,
                default.session_id,
                "olleh".into()
            ),
            (
                "user".into(),
                b,
                default.id,
                default.session_id,
                "again".into()
            ),
            (
                "assistant".into(),
                b,
                default.id,
                default.session_id,
                "niaga".into()
            ),
        ]
    );
    fx.finish().await;
}

#[tokio::test]
async fn another_device_approves_and_the_first_decision_wins() {
    let parrot = Arc::new(Parrot::default());
    let mut fx = Fixture::start(parrot.clone()).await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;
    assert!(risk::requires_approval(RISKY), "test premise");

    let approval = fx.request_approval(a, &bot).await;
    assert_eq!(fx.approval(approval).await, ("pending".into(), a, None));

    let action = Action {
        session_id: bot.session_id,
        bot_id: bot.id,
        text: RISKY.into(),
        room: None,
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
        "one decision event, no AI reply"
    );
    assert_eq!(parrot.calls.load(Ordering::SeqCst), 0);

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
    let mut fx = Fixture::start(Arc::new(Parrot::default())).await;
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
    let mut fx = Fixture::start(Arc::new(Parrot::default())).await;
    let (a, b, c) = (
        fx.pair(Kind::Device).await,
        fx.pair(Kind::Device).await,
        fx.pair(Kind::Device).await,
    );
    let node = fx.pair(Kind::Node).await;
    let bot = fx.default_bot(a).await;
    let approval = fx.request_approval(a, &bot).await;

    fx.auth.revoke(b).await.expect("revoke b");
    let log = fx.log().await;
    for (device, fault) in [
        (b, Fault::Unauthorized),
        (node, Fault::Forbidden),
        (i64::MAX, Fault::Unauthorized),
    ] {
        let (delta, _deltas) = mpsc::channel(8);
        assert_eq!(fx.chat.bootstrap(device).await, Err(fault));
        assert_eq!(fx.chat.list(device).await, Err(fault));
        assert_eq!(fx.chat.create(device, "intruder").await, Err(fault));
        assert_eq!(
            fx.chat.session_bot(device, bot.session_id).await,
            Err(fault)
        );
        assert_eq!(
            fx.chat
                .send(device, bot.session_id, "hi", &Channels::default(), delta)
                .await,
            Err(fault)
        );
        assert_eq!(fx.chat.decide(device, approval, true).await, Err(fault));
    }
    assert_eq!(fx.approval(approval).await, ("pending".into(), a, None));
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
        room: None,
    };
    assert_eq!(fx.chat.decide(c, approval, true).await, Ok(Some(action)));
    assert_eq!(fx.approval(approval).await, ("approved".into(), a, Some(c)));
    fx.finish().await;
}

#[tokio::test]
async fn allowed_actions_and_invalid_input() {
    let parrot = Arc::new(Parrot::default());
    let mut fx = Fixture::start(parrot.clone()).await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    assert!(!risk::requires_approval("/run pwd"), "test premise");

    let (delta, _deltas) = mpsc::channel(8);
    let sent = fx
        .chat
        .send(a, bot.session_id, "/run pwd", &Channels::default(), delta)
        .await;
    assert_eq!(
        sent,
        Ok(Some(Action {
            session_id: bot.session_id,
            bot_id: bot.id,
            text: "/run pwd".into(),
            room: None,
        }))
    );
    let log = fx.log().await;
    assert_eq!(kinds(&log)[2..], ["user"], "no approval and no AI reply");
    assert_eq!(parrot.calls.load(Ordering::SeqCst), 0);

    let oversized = "x".repeat(croffle_proto::MAX_CHAT_TEXT_BYTES + 1);
    for (session, text) in [
        (bot.session_id, ""),
        (bot.session_id, " \n\t"),
        (bot.session_id, "nul\0byte"),
        (bot.session_id, oversized.as_str()),
        (bot.session_id + 1000, "hello"),
        (0, "hello"),
    ] {
        let (delta, _deltas) = mpsc::channel(8);
        assert_eq!(
            fx.chat
                .send(a, session, text, &Channels::default(), delta)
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
    let gate = Arc::new(Gate::default());
    let mut fx = Fixture::start(gate.clone()).await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let bot = fx.default_bot(a).await;

    let chat = fx.chat.clone();
    let session = bot.session_id;
    let first = tokio::spawn(async move {
        let (delta, _deltas) = mpsc::channel(8);
        chat.send(a, session, "first", &Channels::default(), delta)
            .await
    });
    gate.entered.notified().await;
    let (delta, _deltas) = mpsc::channel(8);
    assert_eq!(
        fx.chat
            .send(b, session, "second", &Channels::default(), delta)
            .await,
        Err(Fault::Conflict)
    );
    gate.release.notify_one();
    assert_eq!(first.await.expect("first turn"), Ok(None));

    // The lease is free again right after the turn.
    gate.release.notify_one();
    let (delta, _deltas) = mpsc::channel(8);
    assert_eq!(
        fx.chat
            .send(b, session, "third", &Channels::default(), delta)
            .await,
        Ok(None)
    );
    gate.entered.notified().await;

    // A cancelled turn frees its session in the background.
    let chat = fx.chat.clone();
    let cancelled = tokio::spawn(async move {
        let (delta, _deltas) = mpsc::channel(8);
        chat.send(a, session, "dropped", &Channels::default(), delta)
            .await
    });
    gate.entered.notified().await;
    cancelled.abort();
    assert!(cancelled.await.expect_err("cancelled").is_cancelled());
    let freed = async {
        loop {
            let held: bool =
                sqlx::query_scalar("SELECT lease IS NOT NULL FROM croffle.sessions WHERE id = $1")
                    .bind(session)
                    .fetch_one(&fx.pool)
                    .await
                    .expect("read lease");
            if !held {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), freed)
        .await
        .expect("lease released after cancellation");

    let replies: Vec<_> = fx
        .log()
        .await
        .into_iter()
        .filter(|row| row.0 == "assistant")
        .map(|row| (row.1, row.5))
        .collect();
    assert_eq!(replies, [(a, "first".into()), (b, "third".into())]);
    fx.finish().await;
}

#[tokio::test]
async fn revocation_during_a_reply_stores_no_answer() {
    let gate = Arc::new(Gate::default());
    let mut fx = Fixture::start(gate.clone()).await;
    let a = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;

    let chat = fx.chat.clone();
    let session = bot.session_id;
    let turn = tokio::spawn(async move {
        let (delta, _deltas) = mpsc::channel(8);
        chat.send(a, session, "hello", &Channels::default(), delta)
            .await
    });
    gate.entered.notified().await;
    fx.auth.revoke(a).await.expect("revoke");
    gate.release.notify_one();
    assert_eq!(turn.await.expect("turn"), Err(Fault::Unauthorized));
    assert_eq!(kinds(&fx.log().await)[2..], ["user"]);
    fx.finish().await;
}

#[tokio::test]
async fn channel_commands_bind_the_room_linked_at_request() {
    let parrot = Arc::new(Parrot::default());
    let mut fx = Fixture::start(parrot.clone()).await;
    let (a, b) = (fx.pair(Kind::Device).await, fx.pair(Kind::Device).await);
    let revoked = fx.pair(Kind::Device).await;
    let bot = fx.default_bot(a).await;
    fx.auth.revoke(revoked).await.expect("revoke");
    let first = Linked::new("slack", "C-FIRST");
    let channels = linked(a, &[&first]);
    let send = async |chat: &Chat, channels: &Channels, text: &str| {
        let (delta, _deltas) = mpsc::channel(8);
        chat.send(a, bot.session_id, text, channels, delta).await
    };
    let bound = |text: &str, room: &str| Action {
        session_id: bot.session_id,
        bot_id: bot.id,
        text: text.into(),
        room: Some(room.into()),
    };

    // Ordinary replies and reactions to the linked room never prompt.
    for text in [
        "/say slack hello",
        "/react slack 1712345678.000100 thumbsup",
    ] {
        assert!(!risk::requires_approval(text), "test premise");
        assert_eq!(
            send(&fx.chat, &channels, text).await,
            Ok(Some(bound(text, "C-FIRST")))
        );
    }
    let log = fx.log().await;
    assert_eq!(kinds(&log)[2..], ["user", "user"], "no approval, no AI");

    // Malformed commands and unlinked platforms store nothing and never
    // reach the AI.
    for (text, fault) in [
        ("/say irc hello", Fault::Invalid),
        ("/say@1 slack hello", Fault::Invalid),
        ("/react slack 1", Fault::Invalid),
        ("/say slack", Fault::Invalid),
        ("/say discord hello", Fault::Unavailable),
    ] {
        assert_eq!(send(&fx.chat, &channels, text).await, Err(fault), "{text}");
    }
    assert_eq!(
        send(&fx.chat, &Channels::default(), "/say slack hello").await,
        Err(Fault::Unavailable)
    );
    // An inactive device learns nothing about commands or linked rooms.
    for text in ["/say slack hello", "/say irc hello", "/say discord hello"] {
        let (delta, _deltas) = mpsc::channel(8);
        assert_eq!(
            fx.chat
                .send(revoked, bot.session_id, text, &channels, delta)
                .await,
            Err(Fault::Unauthorized),
            "{text}"
        );
    }
    assert_eq!(fx.log().await, log, "rejected commands store nothing");
    assert_eq!(parrot.calls.load(Ordering::SeqCst), 0);

    // Sensitive text waits for approval, bound to the room linked now.
    let risky = "/say slack the password is hunter";
    assert!(risk::requires_approval(risky), "test premise");
    assert_eq!(send(&fx.chat, &channels, risky).await, Ok(None));
    let (kind, _, _, _, approval, text) = fx.log().await.pop().expect("event");
    assert_eq!(
        (kind.as_str(), text.as_str()),
        ("approval_requested", risky)
    );
    let room: Option<String> =
        sqlx::query_scalar("SELECT room FROM croffle.approvals WHERE id = $1")
            .bind(approval)
            .fetch_one(&fx.pool)
            .await
            .expect("read room");
    assert_eq!(room.as_deref(), Some("C-FIRST"));
    let rewrite = sqlx::query("UPDATE croffle.approvals SET room = 'C-SECOND' WHERE id = $1")
        .bind(approval)
        .execute(&fx.pool)
        .await;
    assert!(rewrite.is_err(), "the bound room cannot be rewritten");

    // After a restart that relinks Slack to another room, the approval
    // still names the first room and the new link refuses it.
    let restarted = Chat::new(fx.pool.clone(), fx.events.clone(), parrot.clone());
    let second = Linked::new("slack", "C-SECOND");
    let relinked = linked(a, &[&second]);
    let action = restarted
        .decide(b, approval, true)
        .await
        .expect("decide")
        .expect("approved action");
    assert_eq!(action, bound(risky, "C-FIRST"));
    assert_eq!(
        relinked
            .dispatch(&fx.pool, b, &action.text, "C-FIRST")
            .await,
        Err(Fault::Conflict)
    );
    assert_eq!(second.sent(), Vec::<String>::new());
    assert_eq!(first.sent(), Vec::<String>::new());
    fx.finish().await;
}
