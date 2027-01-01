//! The live link between servers. Two or three production routers, databases
//! and federation workers; between them a relay that breaks connections or
//! swallows answers, and in front of a router a gate that can hide the path of
//! links, as an older version does.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use aws_lc_rs::hmac;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use croffle_engine::federation;
use croffle_engine::http;
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::people::live::{Origin, Signal};
use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use super::*;
use crate::support::TestServer;
use crate::support::domain;

mod asks;
mod edits;
mod files;
mod long;
mod rejoin;

const LINK: &str = "/api/federation/link";
const EXCHANGE: &str = "/api/federation/exchange";
const PATIENCE: Duration = Duration::from_secs(30);

/// Waits until `check` holds, which it must in the end.
async fn until<F: AsyncFnMut() -> bool>(what: &str, mut check: F) {
    let started = Instant::now();
    while !check().await {
        assert!(started.elapsed() < PATIENCE, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// How the listener of one engine answers peers.
#[derive(Default)]
struct Gate {
    /// Without the path, as every version before links.
    old: AtomicBool,
    /// The exchange works, but its answer is lost.
    forgetful: AtomicBool,
    /// Deliveries that arrived over the exchange.
    delivered: std::sync::Mutex<Vec<Value>>,
}

impl Gate {
    async fn pass(self: Arc<Self>, request: Request, next: Next) -> Response {
        if request.uri().path() == LINK && self.old.load(Ordering::SeqCst) {
            return StatusCode::NOT_FOUND.into_response();
        }
        if request.uri().path() != EXCHANGE {
            return next.run(request).await;
        }
        let (parts, body) = request.into_parts();
        let bytes = to_bytes(body, 2 * 1024 * 1024).await.expect("body");
        let value: Value = serde_json::from_slice(&bytes).expect("exchange");
        let deliver = value.get("deliver").cloned();
        let response = next
            .run(Request::from_parts(parts, Body::from(bytes)))
            .await;
        if let Some(delivery) = deliver {
            self.delivered.lock().expect("record").push(delivery);
            if self.forgetful.load(Ordering::SeqCst) {
                return StatusCode::BAD_GATEWAY.into_response();
            }
        }
        response
    }
}

/// Carries every connection to the engine behind it.
struct Relay {
    domain: String,
    cut: watch::Sender<u64>,
    down: Arc<AtomicBool>,
    /// Requests arrive, and nothing comes back.
    mute: Arc<AtomicBool>,
    /// At most about 800 KiB a second either way.
    slow: Arc<AtomicBool>,
    /// Bytes that went back.
    back: Arc<AtomicU64>,
    task: JoinHandle<()>,
}

async fn copy_until_muted(
    mut from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
    mute: Option<Arc<AtomicBool>>,
    slow: Arc<AtomicBool>,
    count: Option<Arc<AtomicU64>>,
) {
    let mut buffer = vec![0; 16 * 1024];
    while let Ok(read @ 1..) = from.read(&mut buffer).await {
        if slow.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if mute
            .as_ref()
            .is_some_and(|mute| mute.load(Ordering::SeqCst))
        {
            continue;
        }
        if to.write_all(&buffer[..read]).await.is_err() {
            break;
        }
        if let Some(count) = &count {
            count.fetch_add(read as u64, Ordering::SeqCst);
        }
    }
    let _ = to.shutdown().await;
}

impl Relay {
    async fn start(target: std::net::SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("relay");
        let domain = listener.local_addr().expect("address").to_string();
        let (cut, watch) = watch::channel(0);
        let down = Arc::new(AtomicBool::new(false));
        let mute = Arc::new(AtomicBool::new(false));
        let slow = Arc::new(AtomicBool::new(false));
        let (offline, silent) = (Arc::clone(&down), Arc::clone(&mute));
        let slowed = Arc::clone(&slow);
        let back = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&back);
        let task = tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    return;
                };
                if offline.load(Ordering::SeqCst) {
                    continue;
                }
                let mut watch = watch.clone();
                watch.mark_unchanged();
                let silent = Arc::clone(&silent);
                let slow = Arc::clone(&slowed);
                let back = Arc::clone(&counted);
                tokio::spawn(async move {
                    let Ok(server) = TcpStream::connect(target).await else {
                        return;
                    };
                    client.set_nodelay(true).expect("relay socket");
                    server.set_nodelay(true).expect("relay socket");
                    let (client_in, client_out) = client.into_split();
                    let (server_in, server_out) = server.into_split();
                    tokio::select! {
                        ((), ()) = async { tokio::join!(
                            copy_until_muted(client_in, server_out, None, Arc::clone(&slow), None),
                            copy_until_muted(server_in, client_out, Some(silent), slow, Some(back)),
                        ) } => {}
                        _ = watch.changed() => {}
                    }
                });
            }
        });
        Self {
            domain,
            cut,
            down,
            mute,
            slow,
            back,
            task,
        }
    }

    fn cut(&self) {
        self.cut.send_modify(|count| *count += 1);
    }

    fn online(&self, online: bool) {
        self.down.store(!online, Ordering::SeqCst);
        if !online {
            self.cut();
        }
    }

    fn mute(&self, mute: bool) {
        self.mute.store(mute, Ordering::SeqCst);
    }

    fn slow(&self, slow: bool) {
        self.slow.store(slow, Ordering::SeqCst);
    }
}

/// An engine that peers reach only through its relay and gate.
struct Node {
    engine: Engine,
    server: TestServer,
    gate: Arc<Gate>,
    relay: Relay,
    worker: Option<JoinHandle<()>>,
}

impl Node {
    async fn new(username: &str) -> Self {
        let engine = Engine::new(username).await;
        let gate = Arc::new(Gate::default());
        let guard = Arc::clone(&gate);
        let router: Router =
            http::router(engine.state.clone()).layer(middleware::from_fn(move |request, next| {
                Arc::clone(&guard).pass(request, next)
            }));
        let server = TestServer::serve(router, IngressPolicy::default()).await;
        let relay = Relay::start(server.addr()).await;
        engine.owner.post(SETTINGS, &enabled(&relay.domain)).await;
        Self {
            engine,
            server,
            gate,
            relay,
            worker: None,
        }
    }

    fn owner(&self) -> &Device {
        &self.engine.owner
    }

    fn domain(&self) -> &str {
        &self.relay.domain
    }

    /// The federation worker of the listener, as in production.
    fn run(&mut self) {
        let state = self.engine.state.clone();
        self.worker = Some(tokio::spawn(async move {
            match federation::worker(&state).await {}
        }));
    }

    /// Ends the worker wherever it is, like a process that is killed.
    async fn crash(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.abort();
            let _ = worker.await;
        }
    }

    async fn finish(mut self) {
        self.crash().await;
        self.relay.cut();
        self.relay.task.abort();
        self.server.stop().await;
        self.engine.finish().await;
    }

    async fn features(&self, peer: &Node) -> Option<Vec<String>> {
        sqlx::query_scalar("SELECT features FROM croffle.federation_sent WHERE domain = $1")
            .bind(peer.domain())
            .fetch_optional(&self.engine.harness.pool)
            .await
            .expect("features")
            .flatten()
    }

    /// Texts of the ordered log on this server.
    async fn texts(&self, room: &Value) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT m.msg->>'text' FROM croffle.local_rooms r \
             CROSS JOIN LATERAL jsonb_array_elements( \
                 croffle.room_document(r.timeline, r.past)->'messages') WITH ORDINALITY m(msg, place) \
             WHERE r.id = $1 ORDER BY m.place",
        )
        .bind(room.as_str().expect("room"))
        .fetch_all(&self.engine.harness.pool)
        .await
        .expect("log")
    }

    async fn queued(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.federation_outbox")
            .fetch_one(&self.engine.harness.pool)
            .await
            .expect("queue")
    }

    async fn sql(&self, sql: &'static str) -> u64 {
        sqlx::query(sql)
            .execute(&self.engine.harness.pool)
            .await
            .expect("fixture")
            .rows_affected()
    }

    async fn say(&self, room: &Value, text: &str) {
        self.owner()
            .post(PEOPLE, &send(room, None, text, false))
            .await;
    }

    async fn rename(&self, room: &Value, title: &str) {
        self.owner().get(PEOPLE).await;
        let ready = people::log::settle(&self.engine.state).await;
        assert_eq!(ready, Ok(true));
        let rename = json!({"op":"rename", "room":room, "title":title});
        self.owner().post(PEOPLE, &rename).await;
    }

    async fn unsent(&self, room: &Value) -> Value {
        self.owner()
            .post(PEOPLE, &json!({"op":"unsent", "room":room}))
            .await["posts"]
            .clone()
    }

    fn hear(&self) -> broadcast::Receiver<(Origin, Signal)> {
        self.engine.state.live.subscribe()
    }
}

async fn rounds(nodes: &[&Node]) {
    for _ in 0..4 {
        for node in nodes {
            node.engine.tick().await;
        }
    }
}

async fn befriend(from: &Node, to: &Node, username: &str) {
    let address = format!("{username}@{}", to.domain());
    from.owner().post(SOCIAL, &request(&address)).await;
    rounds(&[from, to]).await;
    to.owner()
        .post(SOCIAL, &action("accept", from.owner()))
        .await;
    rounds(&[to, from]).await;
}

async fn pair() -> (Node, Node) {
    let a = Node::new("alice").await;
    let b = Node::new("bob").await;
    befriend(&a, &b, "bob").await;
    (a, b)
}

async fn shared(a: &Node, b: &Node) -> Value {
    let room = a.owner().post(SOCIAL, &fresh(b.owner())).await["room"].clone();
    rounds(&[a, b]).await;
    room
}

async fn linked(a: &Node, b: &Node) {
    until("both servers said what they support", async || {
        a.features(b).await.is_some() && b.features(a).await.is_some()
    })
    .await;
}

/// What the other server passes to its pages next.
async fn heard(pages: &mut broadcast::Receiver<(Origin, Signal)>) -> Signal {
    loop {
        let next = tokio::time::timeout(PATIENCE, pages.recv())
            .await
            .expect("a signal in time")
            .expect("signals");
        if next.0 == Origin::Peer {
            return next.1;
        }
    }
}

fn typing(room: &Value, author: &str) -> Signal {
    Signal::Typing {
        room: room.as_str().expect("room").into(),
        author: author.into(),
    }
}

fn read(room: &Value, author: &str, seq: i64) -> Signal {
    Signal::Read {
        room: room.as_str().expect("room").into(),
        author: author.into(),
        seq,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn posts_arrive_once_and_in_one_order_however_the_link_breaks() {
    let (mut a, mut b) = pair().await;
    let room = shared(&a, &b).await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let mut said = HashSet::new();
    for round in 0..8 {
        match round {
            // The answers get lost: the link delivers, and then the exchange
            // or the next link sends the same numbers again.
            1 | 5 => b.relay.mute(true),
            2 => a.relay.mute(true),
            3 => a.relay.online(false),
            4 => a.crash().await,
            6 => b.crash().await,
            _ => {}
        }
        for part in 0..3 {
            let (first, second) = (format!("a{round}.{part}"), format!("b{round}.{part}"));
            tokio::join!(a.say(&room, &first), b.say(&room, &second));
            said.extend([first, second]);
            if part == 1 {
                a.relay.cut();
                b.relay.cut();
            }
        }
        if matches!(round, 4 | 6) {
            a.relay.cut();
            b.relay.cut();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        for node in [&mut a, &mut b] {
            node.relay.mute(false);
            node.relay.online(true);
            node.relay.cut();
            if node.worker.is_none() {
                node.run();
            }
        }
    }
    until("every post has its number everywhere", async || {
        let (here, there) = (a.texts(&room).await, b.texts(&room).await);
        here.len() >= said.len() && here == there
    })
    .await;
    let order = a.texts(&room).await;
    assert_eq!(order.len(), said.len(), "{order:?}");
    assert_eq!(order.iter().cloned().collect::<HashSet<_>>(), said);
    for (node, name) in [(&a, 'a'), (&b, 'b')] {
        let own: Vec<_> = order.iter().filter(|t| t.starts_with(name)).collect();
        assert!(own.is_sorted(), "{name}'s posts keep their order: {own:?}");
        until("nothing waits", async || node.queued().await == 0).await;
        assert_eq!(node.unsent(&room).await, json!([]));
        let view = node.owner().get(PEOPLE).await;
        assert_eq!(super::room(&view, &room)["status"], "active");
    }
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_open_link_delivers_what_was_queued_while_no_wake_up_could_arrive() {
    let (mut a, b) = pair().await;
    let room = shared(&a, &b).await;
    a.run();
    until("open link", async || a.features(&b).await.is_some()).await;
    a.say(&room, "Hello").await;
    until("delivered", async || b.texts(&room).await.len() == 1).await;
    until("receipt", async || a.queued().await == 0).await;

    // The database ends the connection for wake-ups and takes no new one.
    let admin = a.engine.harness.db.pool().await;
    let limit = async |most: i32| {
        let name: String = sqlx::query_scalar("SELECT format('%I', current_database())")
            .fetch_one(admin.raw())
            .await
            .expect("name");
        let alter = format!("ALTER DATABASE {name} CONNECTION LIMIT {most}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(alter))
            .execute(admin.raw())
            .await
            .expect("limit");
    };
    limit(0).await;
    let ended: i64 = sqlx::query_scalar(
        "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity \
         WHERE datname = current_database() AND query LIKE 'LISTEN \"croffle_federation\"%'",
    )
    .fetch_one(admin.raw())
    .await
    .expect("the listener");
    assert_eq!(ended, 1);
    a.say(&room, "Unheard").await;
    limit(-1).await;
    until("delivered without another wake-up", async || {
        b.texts(&room).await.len() == 2
    })
    .await;
    assert!(
        b.gate.delivered.lock().expect("record").iter().all(|d| {
            let body = d["body"].to_string();
            !body.contains("Hello") && !body.contains("Unheard")
        }),
        "the open link carries both"
    );
    admin.close().await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_exchange_repeats_a_number_the_link_already_delivered() {
    let (mut a, b) = pair().await;
    let room = shared(&a, &b).await;
    a.run();
    until("open link", async || a.features(&b).await.is_some()).await;
    a.say(&room, "Over the link").await;
    until("delivered", async || b.texts(&room).await.len() == 1).await;
    assert!(
        !b.gate
            .delivered
            .lock()
            .expect("record")
            .iter()
            .any(|d| d["body"].to_string().contains("Over the link")),
        "the open link carries it"
    );
    until("receipt", async || a.queued().await == 0).await;

    b.relay.mute(true);
    a.say(&room, "Twice").await;
    until("delivered", async || b.texts(&room).await.len() == 2).await;
    assert_eq!(a.queued().await, 1, "no receipt came back");
    // From here on only the exchange gets through.
    b.gate.old.store(true, Ordering::SeqCst);
    b.relay.mute(false);
    b.relay.cut();
    until("settled", async || a.queued().await == 0).await;
    let again = b.gate.delivered.lock().expect("record").clone();
    let repeated = again.last().expect("sent again");
    assert!(repeated["body"].to_string().contains("Twice"));
    assert_eq!(b.texts(&room).await, ["Over the link", "Twice"]);
    a.finish().await;
    b.finish().await;
}

/// The format of the last release, which refuses any other field.
fn old_format(delivery: &Value) -> bool {
    let empty = Vec::new();
    delivery["body"]["action"]["messages"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .all(|message| {
            message.as_object().expect("message").keys().all(|key| {
                [
                    "id",
                    "author",
                    "kind",
                    "target",
                    "reply_to",
                    "text",
                    "via_bot",
                    "target_bot",
                    "author_bot",
                    "batch",
                ]
                .contains(&key.as_str())
            }) && message["kind"] != "note"
        })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_server_gets_only_what_it_knows_and_is_not_blocked() {
    let (mut a, mut b) = pair().await;
    b.gate.old.store(true, Ordering::SeqCst);
    let (first, second) = (shared(&a, &b).await, shared(&a, &b).await);
    a.run();
    b.run();
    until("a links the other way", async || {
        b.features(&a).await.is_some()
    })
    .await;
    a.say(&first, "Hello").await;
    b.say(&first, "Hi").await;
    until("the exchange works on its own", async || {
        b.texts(&first).await == ["Hello", "Hi"] && a.texts(&first).await == ["Hello", "Hi"]
    })
    .await;
    assert_eq!(a.features(&b).await, None);

    // The other server is updated, and goes back later.
    b.gate.old.store(false, Ordering::SeqCst);
    until("the new version is noticed", async || {
        a.features(&b)
            .await
            .is_some_and(|f| f.contains(&"room_log".into()))
    })
    .await;
    a.crash().await;
    a.rename(&first, "Only for the new version").await;
    b.gate.old.store(true, Ordering::SeqCst);
    b.relay.cut();
    a.say(&first, "After it").await;
    a.say(&second, "Another chat").await;
    a.run();
    until("another chat goes on", async || {
        b.texts(&second).await == ["Another chat"]
    })
    .await;
    until("the older version is noticed", async || {
        a.features(&b).await.is_none()
    })
    .await;
    a.say(&second, "And on").await;
    until("the queue is not blocked", async || {
        b.texts(&second).await.len() == 2
    })
    .await;
    // The receipt comes after the post.
    until("only the first chat waits", async || a.queued().await == 2).await;
    assert_eq!(b.texts(&first).await.len(), 2, "its order would break");
    for node in [&a, &b] {
        let view = node.owner().get(PEOPLE).await;
        assert_eq!(super::room(&view, &first)["status"], "active");
    }
    assert!(
        b.gate
            .delivered
            .lock()
            .expect("record")
            .iter()
            .all(old_format)
    );

    b.gate.old.store(false, Ordering::SeqCst);
    until("what waited arrives in order", async || {
        let texts = b.texts(&first).await;
        matches!(texts.as_slice(), [hello, hi, name, after]
            if hello == "Hello" && hi == "Hi" && after == "After it"
                && name.contains("Only for the new version"))
    })
    .await;
    until("nothing waits", async || a.queued().await == 0).await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn a_held_delivery_that_may_have_arrived_is_settled_before_others_pass() {
    let (a, b) = pair().await;
    let (first, second) = (shared(&a, &b).await, shared(&a, &b).await);
    // One arrives without a receipt, the other never does. Then both need
    // more than the exchange can promise.
    for (text, arrives) in [("Arrived", true), ("Lost", false)] {
        a.say(&first, text).await;
        if arrives {
            b.gate.forgetful.store(true, Ordering::SeqCst);
        } else {
            b.relay.online(false);
        }
        a.engine.tick().await;
        b.gate.forgetful.store(false, Ordering::SeqCst);
        b.relay.online(true);
        let tried = a
            .sql(
                "UPDATE croffle.federation_outbox SET needs = '{room_log}', due = now(), \
                     body = jsonb_set(body, '{action,messages,0,kind}', '\"note\"') \
                 WHERE attempts > 0",
            )
            .await;
        assert_eq!(tried, 1);
        a.say(&second, text).await;
        rounds(&[&a, &b]).await;
        assert_eq!(b.texts(&first).await, ["Arrived"], "{text}");
        assert_eq!(a.queued().await, i64::from(!arrives), "{text}");
    }
    assert_eq!(b.texts(&second).await, ["Arrived", "Lost"]);
    let view = a.owner().get(PEOPLE).await;
    assert_eq!(super::room(&view, &first)["status"], "active");
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signals_cross_only_for_people_of_the_sending_server() {
    let (mut a, mut b) = pair().await;
    let (alice, bob) = (a.owner().user.clone(), b.owner().user.clone());
    let [guide] = bots(b.owner(), ["Guide"]).await;
    b.owner().post(SOCIAL, &grant(a.owner(), &[&guide])).await;
    rounds(&[&b, &a]).await;
    let mut chat = fresh(b.owner());
    chat["members"][0]["bot_id"] = guide.clone();
    let room = a.owner().post(SOCIAL, &chat).await["room"].clone();
    rounds(&[&a, &b]).await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let (mut at_a, mut at_b) = (a.hear(), b.hear());
    let (from_a, from_b) = (a.engine.state.live.clone(), b.engine.state.live.clone());

    // The links may still be opening, and what is said meanwhile is lost.
    until("typing arrives", async || {
        from_a.publish(typing(&room, &alice));
        tokio::time::timeout(Duration::from_millis(100), heard(&mut at_b))
            .await
            .is_ok_and(|signal| signal == typing(&room, &alice))
    })
    .await;
    // Neither someone else's nor another room's goes out.
    from_a.publish(typing(&room, &bob));
    from_a.publish(typing(&json!("ab".repeat(16)), &alice));
    from_a.publish(read(&room, &alice, 3));
    loop {
        let signal = heard(&mut at_b).await;
        if signal == read(&room, &alice, 3) {
            break;
        }
        assert_eq!(signal, typing(&room, &alice));
    }

    // The latest mark comes again after a break, typing does not.
    b.relay.online(false);
    from_a.publish(read(&room, &alice, 5));
    from_a.publish(typing(&room, &alice));
    tokio::time::sleep(Duration::from_millis(300)).await;
    b.relay.online(true);
    assert_eq!(heard(&mut at_b).await, read(&room, &alice, 5));

    // Only the bot's own server shows its answer, and only while it is asked.
    let part = |question: &Value, at: i64, text: &str| Signal::Part {
        room: room.as_str().expect("room").into(),
        question: question.as_str().expect("question").into(),
        author: bob.clone(),
        bot: guide.as_i64().expect("bot"),
        at,
        text: text.into(),
    };
    a.owner()
        .post(PEOPLE, &send(&room, Some(b.owner()), "When?", false))
        .await;
    until("asked", async || b.texts(&room).await == ["When?"]).await;
    let view = b.owner().get(PEOPLE).await;
    let question = super::room(&view, &room)["messages"][0]["id"].clone();
    until("return link open", async || {
        from_b.publish(typing(&room, &bob));
        tokio::time::timeout(Duration::from_millis(100), heard(&mut at_a))
            .await
            .is_ok_and(|signal| signal == typing(&room, &bob))
    })
    .await;
    let mut sent = from_b.subscribe();
    for signal in [
        part(&question, 0, ""),
        Signal::Work {
            room: room.as_str().expect("room").into(),
            question: question.as_str().expect("question").into(),
            author: bob.clone(),
            bot: guide.as_i64().expect("bot"),
            call: 1,
            tool: "/doc".into(),
            status: croffle_engine::people::live::WorkStatus::Running,
        },
        part(&question, 0, "Unfinished"),
        Signal::Gone {
            room: room.as_str().expect("room").into(),
            question: question.as_str().expect("question").into(),
            author: bob.clone(),
            bot: guide.as_i64().expect("bot"),
        },
    ] {
        from_b.publish(signal.clone());
        // Even before the receive filter, none enters the forwarding path.
        assert_eq!(
            sent.recv().await.expect("local signal"),
            (Origin::Owner, signal)
        );
    }
    from_b.publish(read(&room, &bob, 1));
    loop {
        let next = heard(&mut at_a).await;
        if next == read(&room, &bob, 1) {
            break;
        }
        assert_eq!(next, typing(&room, &bob));
    }
    a.finish().await;
    b.finish().await;
}

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// A stranger's server: it can prove its own domain and nothing else.
struct Stranger {
    domain: String,
    keys: Arc<std::sync::Mutex<Vec<[u8; 32]>>>,
    server: TestServer,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

impl Stranger {
    async fn start() -> Self {
        let keys: Arc<std::sync::Mutex<Vec<[u8; 32]>>> = Arc::default();
        let known = Arc::clone(&keys);
        let answer = move |request: Request| {
            let known = Arc::clone(&known);
            async move {
                let bytes = to_bytes(request.into_body(), 4096).await.expect("query");
                let query: Value = serde_json::from_slice(&bytes).expect("challenge");
                let known = known.lock().expect("keys");
                let commitment = query["verify"]["commitment"].as_str().expect("commitment");
                let Some(key) = known.iter().find(|k| hex::encode(digest(*k)) == commitment) else {
                    return StatusCode::UNAUTHORIZED.into_response();
                };
                let text = query["verify"]["challenge"].as_str().expect("challenge");
                let challenge = digest(&hex::decode(text).expect("hex"));
                let key = hmac::Key::new(hmac::HMAC_SHA256, key);
                let proof = hex::encode(hmac::sign(&key, &challenge));
                json!({"proof":proof}).to_string().into_response()
            }
        };
        let router = Router::new().route(EXCHANGE, axum::routing::post(answer));
        let server = TestServer::serve(router, IngressPolicy::default()).await;
        Self {
            domain: server.addr().to_string(),
            keys,
            server,
        }
    }

    /// Says hello to `peer` as `from`, and returns the link if it is taken.
    async fn call(&self, peer: &str, from: &str, to: &str) -> Option<Client> {
        let (mut socket, _) = connect_async(format!("ws://{peer}{LINK}"))
            .await
            .expect("upgrade");
        let hello = json!({"from":from, "to":to, "nonce":"ab".repeat(32)}).to_string();
        self.keys
            .lock()
            .expect("keys")
            .push(digest(hello.as_bytes()));
        let hello = Frame::Binary(hello.into_bytes().into());
        socket.send(hello).await.expect("hello");
        match socket.next().await {
            Some(Ok(Frame::Binary(welcome))) => {
                let welcome: Value = serde_json::from_slice(&welcome).expect("welcome");
                assert!(welcome["welcome"]["features"].is_array());
                Some(socket)
            }
            _ => None,
        }
    }
}

async fn refused(mut socket: Client, frame: Value) {
    let bytes = frame.to_string().into_bytes();
    socket
        .send(Frame::Binary(bytes.into()))
        .await
        .expect("frame");
    let answer = tokio::time::timeout(PATIENCE, socket.next())
        .await
        .expect("closed");
    assert!(!matches!(answer, Some(Ok(Frame::Binary(_)))), "{answer:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_link_speaks_only_for_a_proven_and_still_allowed_domain() {
    let (a, b) = pair().await;
    let room = shared(&a, &b).await;
    let stranger = Stranger::start().await;
    let own = stranger.domain.as_str();
    // Alice's server did not call, whoever claims it, and Bob's server is
    // reached under its own name only.
    assert!(
        stranger
            .call(b.domain(), a.domain(), b.domain())
            .await
            .is_none()
    );
    assert!(stranger.call(b.domain(), own, a.domain()).await.is_none());
    assert!(stranger.call(b.domain(), own, own).await.is_none());

    let mut pages = b.hear();
    let link = async || {
        stranger
            .call(b.domain(), own, b.domain())
            .await
            .expect("proven")
    };
    let mut socket = link().await;
    let forged = |signal: Signal| json!({"signal":signal}).to_string();
    for author in [&a.owner().user, &b.owner().user] {
        for text in [
            forged(typing(&room, author)),
            forged(read(&room, author, 1)),
        ] {
            socket
                .send(Frame::Binary(text.into_bytes().into()))
                .await
                .expect("signal");
        }
    }
    let delivery = |from: &str, seq: i64| {
        json!({"deliver":{"from":from, "to":b.domain(), "seq":seq, "nonce":"ab".repeat(32),
            "kind":"room", "body":{"room":room, "epoch":"ab".repeat(16), "action":{"op":"end"}}}})
    };
    refused(socket, delivery(a.domain(), 1000)).await;
    assert!(pages.try_recv().is_err(), "no forged signal reaches a page");
    assert_eq!(
        super::room(&b.owner().get(PEOPLE).await, &room)["status"],
        "active"
    );
    for invalid in [json!("text"), json!({"verify":{}}), delivery(own, 0)] {
        refused(link().await, invalid).await;
    }

    // A later link of the same server replaces the earlier one.
    let mut earlier = link().await;
    let later = link().await;
    let closed = tokio::time::timeout(PATIENCE, earlier.next())
        .await
        .expect("replaced");
    assert!(!matches!(closed, Some(Ok(Frame::Binary(_)))));

    // Blocked while the link is open: the very next frame ends it.
    let mut policy = enabled(b.domain());
    policy["blocked"] = json!([own]);
    b.owner().post(SETTINGS, &policy).await;
    refused(later, delivery(own, 1)).await;
    let received: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.federation_received WHERE domain = $1")
            .bind(own)
            .fetch_one(&b.engine.harness.pool)
            .await
            .expect("cursors");
    assert_eq!(received, 0);
    assert!(stranger.call(b.domain(), own, b.domain()).await.is_none());
    stranger.server.stop().await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test]
async fn the_public_path_takes_no_browser_no_credential_and_few_strangers() {
    let b = Node::new("bob").await;
    let url = format!("ws://{}{LINK}", b.domain());
    let status = async |header: Option<(&'static str, &'static str)>, url: &str| {
        let mut request = url.into_client_request().expect("request");
        if let Some((name, value)) = header {
            request
                .headers_mut()
                .insert(name, value.parse().expect("value"));
        }
        match connect_async(request).await {
            Err(Error::Http(response)) => response.status().as_u16(),
            Ok(_) => 101,
            Err(error) => panic!("{error}"),
        }
    };
    assert_eq!(
        status(Some(("origin", "https://evil.example.com")), &url).await,
        403
    );
    assert_eq!(status(Some(("authorization", "Bearer x")), &url).await, 403);
    assert_eq!(status(None, &format!("{url}?a=b")).await, 400);
    let plain = reqwest::get(format!("http://{}{LINK}", b.domain()))
        .await
        .expect("answer");
    assert_eq!(plain.status(), 400);

    // Callers that say nothing are few, and soon gone.
    let mut silent = Vec::new();
    for _ in 0..4 {
        silent.push(connect_async(&url).await.expect("a stranger").0);
    }
    assert_eq!(status(None, &url).await, 429);
    let mut first = silent.remove(0);
    let closed = tokio::time::timeout(Duration::from_secs(8), first.next())
        .await
        .expect("no hello in time");
    assert!(matches!(closed, Some(Ok(Frame::Close(_)))), "{closed:?}");

    b.owner()
        .post(
            SETTINGS,
            &json!({"enabled":false, "domain":b.domain(), "allowed":[], "blocked":[]}),
        )
        .await;
    drop(silent);
    until("a server without federation has no links", async || {
        status(None, &url).await == 403
    })
    .await;
    b.finish().await;
}

#[tokio::test]
async fn a_post_overtaken_by_a_new_audience_stays_with_its_author() {
    let (a, b) = pair().await;
    let (alice, bob) = (a.owner(), b.owner());
    let carol = alice.invite("carol").await;
    friends(alice, &carol, "carol").await;
    carol
        .post(SOCIAL, &request(&format!("bob@{}", b.domain())))
        .await;
    rounds(&[&a, &b]).await;
    bob.post(SOCIAL, &action("accept", &carol)).await;
    rounds(&[&b, &a]).await;
    let room = shared(&a, &b).await;
    b.say(&room, "Just for Alice").await;
    b.say(&room, "Never mind").await;
    let waiting = b.unsent(&room).await;
    assert_eq!(waiting[0]["text"], "Just for Alice");
    assert_eq!(waiting[0]["state"], "sending");

    let seat = |person: &Device| json!({"user":person.user, "bot_ids":[]});
    alice
        .post(
            SOCIAL,
            &json!({"op":"expand", "room":room, "history":true,
                "known":[seat(alice),seat(bob)], "members":[seat(alice),seat(bob),seat(&carol)]}),
        )
        .await;
    rounds(&[&b, &a]).await;
    assert_eq!(a.texts(&room).await, Vec::<String>::new());
    let stranded = b.unsent(&room).await;
    let [first, second] = stranded.as_array().expect("posts").as_slice() else {
        panic!("both posts are kept: {stranded}")
    };
    assert_eq!(first["text"], "Just for Alice");
    assert_eq!(first["state"], "not_sent");
    // Only their author sees or decides about them.
    for viewer in [alice, &carol] {
        let theirs = viewer
            .post(PEOPLE, &json!({"op":"unsent", "room":room}))
            .await;
        assert_eq!(theirs, json!({"posts":[]}));
    }
    let resend = json!({"op":"resend", "room":room, "id":first["id"]});
    alice.deny(PEOPLE, &resend).await;
    bob.post(PEOPLE, &resend).await;
    bob.deny(PEOPLE, &resend).await;
    let discard = json!({"op":"discard", "room":room, "id":second["id"]});
    bob.post(PEOPLE, &discard).await;
    assert_eq!(b.unsent(&room).await[0]["state"], "sending");
    rounds(&[&b, &a]).await;
    assert_eq!(b.unsent(&room).await, json!([]));
    for node in [&a, &b] {
        assert_eq!(node.texts(&room).await, ["Just for Alice"]);
    }

    // When the room ends first, the words are still there.
    b.say(&room, "One last thing").await;
    bob.post(SOCIAL, &action("remove", alice)).await;
    rounds(&[&b, &a]).await;
    let kept = b.unsent(&room).await;
    assert_eq!(kept[0]["text"], "One last thing");
    assert_eq!(kept[0]["state"], "not_sent");
    a.finish().await;
    b.finish().await;
}

/// A post as the digest of its author's proof covers it.
fn proof(message: &Value, text: &str) -> String {
    let field = |name: &str| message[name].to_string();
    let bytes = format!(
        r#"[{{"id":{},"author":{},"kind":{},"target":null,"reply_to":null,"text":{},"via_bot":false}}]"#,
        field("id"),
        field("author"),
        field("kind"),
        json!(text)
    );
    hex::encode(digest(bytes.as_bytes()))
}

#[tokio::test]
async fn a_text_only_the_receiver_takes_for_a_credential_keeps_the_room_open() {
    let (a, b) = pair().await;
    let c = Node::new("carol").await;
    befriend(&a, &c, "carol").await;
    befriend(&b, &c, "carol").await;
    let mut group = fresh(b.owner());
    group["members"] = json!([{"user":b.owner().user, "bot_id":null},
                              {"user":c.owner().user, "bot_id":null}]);
    let everyone = [&a, &b, &c];
    let secret = format!("sk-proj-{}", "a1B2c3D4".repeat(8));
    for vouched in [true, false] {
        let room = a.owner().post(SOCIAL, &group).await["room"].clone();
        rounds(&everyone).await;
        // Carol's server accepted this text. Rules differ between versions;
        // here only Bob's server sees it as it is.
        c.say(&room, "The door code").await;
        c.engine.tick().await;
        let message: Value = sqlx::query_scalar(
            "UPDATE croffle.federation_outbox SET body = \
                 jsonb_set(body, '{action,messages,0,text}', to_jsonb($2::text)) \
             WHERE domain = $1 AND body->'action'->>'op' = 'append' RETURNING body->'action'->'messages'->0",
        )
        .bind(b.domain())
        .bind(&secret)
        .fetch_one(&a.engine.harness.pool)
        .await
        .expect("the host's delivery");
        if vouched {
            sqlx::query("UPDATE croffle.room_approvals SET digest = $2 WHERE item = $1")
                .bind(message["id"].as_str())
                .bind(proof(&message, &secret))
                .execute(&b.engine.harness.pool)
                .await
                .expect("the author's proof");
        }
        rounds(&everyone).await;
        let view = b.owner().get(PEOPLE).await;
        let copy = super::room(&view, &room);
        if vouched {
            assert_eq!(copy["status"], "active");
            assert_eq!(b.texts(&room).await, ["[withheld: credential-shaped text]"]);
            a.say(&room, "Thanks").await;
            rounds(&everyone).await;
            assert_eq!(b.texts(&room).await.len(), 2);
        } else {
            assert_eq!(copy["status"], "closed", "nobody vouched for this text");
        }
        assert!(!view.to_string().contains(&secret));
    }
    for node in [a, b, c] {
        node.finish().await;
    }
}

#[tokio::test]
async fn an_older_server_joins_a_room_without_times_and_quotes_but_never_without_entries() {
    let (a, b) = pair().await;
    let (alice, bob) = (a.owner(), b.owner());
    let carol = alice.invite("carol").await;
    friends(alice, &carol, "carol").await;
    carol
        .post(SOCIAL, &request(&format!("bob@{}", b.domain())))
        .await;
    rounds(&[&a, &b]).await;
    bob.post(SOCIAL, &action("accept", &carol)).await;
    rounds(&[&b, &a]).await;
    b.gate.old.store(true, Ordering::SeqCst);
    let seat = |person: &Device| json!({"user":person.user, "bot_ids":[]});
    let expand = |room: &Value| {
        json!({"op":"expand", "room":room, "history":true,
        "known":[seat(alice),seat(&carol)], "members":[seat(alice),seat(&carol),seat(bob)]})
    };
    let room = alice.post(SOCIAL, &fresh(&carol)).await["room"].clone();
    a.say(&room, "Hello").await;
    let view = alice.get(PEOPLE).await;
    let hello = super::room(&view, &room)["messages"][0]["id"].clone();
    carol.post(PEOPLE, &quoting(&room, "Hi", &hello)).await;
    let view = alice.get(PEOPLE).await;
    let reply = &super::room(&view, &room)["messages"][1];
    assert_eq!(reply["quote"], hello);
    assert!(reply["sent_at"].is_i64());
    alice.post(SOCIAL, &expand(&room)).await;
    rounds(&[&a, &b]).await;
    b.say(&room, "Hello both").await;
    rounds(&[&b, &a]).await;
    for node in [&a, &b] {
        assert_eq!(node.texts(&room).await, ["Hello", "Hi", "Hello both"]);
    }
    let view = bob.get(PEOPLE).await;
    assert_eq!(times(&view, &room)[..2], [0, 0]);
    assert!(super::room(&view, &room)["messages"][1]["quote"].is_null());
    assert!(
        b.gate
            .delivered
            .lock()
            .expect("record")
            .iter()
            .all(old_format)
    );

    // A name is an entry with a number, so it cannot be left out.
    let named = alice.post(SOCIAL, &fresh(&carol)).await["room"].clone();
    a.rename(&named, "Lunch club").await;
    let answer = alice.write(SOCIAL, &expand(&named)).await;
    assert_eq!(answer.status, 409);
    let refusal: Value = serde_json::from_str(&answer.body).expect("reason");
    assert_eq!(refusal, json!({"error":"old_server", "people":["bob"]}));

    let again = expand(&named);
    b.gate.old.store(false, Ordering::SeqCst);
    let mut a = a;
    a.run();
    until("the new version is noticed", async || {
        a.features(&b)
            .await
            .is_some_and(|f| f.contains(&"room_log".into()))
    })
    .await;
    a.owner().post(SOCIAL, &again).await;
    until("history arrives over the link", async || {
        b.engine.tick().await;
        b.texts(&named).await.len() == 1
    })
    .await;
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn names_and_read_numbers_cross_servers_that_know_them() {
    let (mut a, mut b) = pair().await;
    let room = shared(&a, &b).await;
    a.run();
    b.run();
    linked(&a, &b).await;
    a.say(&room, "Hello").await;
    until("the post", async || b.texts(&room).await.len() == 1).await;
    for node in [&a, &b] {
        node.owner().get(PEOPLE).await;
        let ready = people::log::settle(&node.engine.state).await;
        assert_eq!(ready, Ok(true));
    }
    let rename = |title: &str| json!({"op":"rename", "room":room, "title":title});
    // By the one who does not order the room.
    b.owner().post(PEOPLE, &rename("Lunch club")).await;
    for node in [&a, &b] {
        until("the name", async || {
            let view = node.owner().get(PEOPLE).await;
            super::room(&view, &room)["title"] == "Lunch club"
        })
        .await;
    }
    let mut hers = a.hear();
    let pool = &b.engine.harness.pool;
    let (chat, cursor): (i64, i64) = sqlx::query_as(
        "SELECT s.id, e.cursor FROM croffle.chat_sessions s \
         JOIN croffle.chat_events e ON e.session_id = s.id AND e.room_seq = 1 WHERE s.room = $1",
    )
    .bind(room.as_str())
    .fetch_one(pool)
    .await
    .expect("Bob's chat");
    let page = domain::Client::open(b.owner().addr, &b.owner().key, &[]).await;
    let mut page = page.expect("page").with_rooms().await;
    page.read(chat, cursor).await.expect("read");
    let bob = b.owner().user.clone();
    let seen = heard(&mut hers).await;
    assert_eq!(seen, read(&room, &bob, 1));
    let page = domain::Client::open(a.owner().addr, &a.owner().key, &[]).await;
    let mut page = page.expect("page").with_rooms().await;
    let head = async |page: &mut domain::Client| {
        let answer = page.request("GET", PEOPLE, &json!({"log":true})).await;
        parsed(answer, 200)["rooms"][0].clone()
    };
    let known = head(&mut page).await;
    assert_eq!(known["reads"], json!({bob.clone():1}));
    assert_eq!(known["behind"], json!([]));

    // An older server would close the room over a name, so nobody gives one.
    a.crash().await;
    b.crash().await;
    a.sql("UPDATE croffle.federation_sent SET features = '{live}'")
        .await;
    let refused = a.owner().write(PEOPLE, &rename("Dinner")).await;
    assert_eq!(refused.status, 409);
    let refusal: Value = serde_json::from_str(&refused.body).expect("reason");
    assert_eq!(refusal, json!({"error":"old_server", "people":["bob"]}));
    let known = head(&mut page).await;
    assert_eq!(known["behind"], json!([bob]));
    assert_eq!(known["can"], json!(["live"]));
    a.finish().await;
    b.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_post_is_on_the_other_server_within_a_second() {
    let (mut a, mut b) = pair().await;
    let room = shared(&a, &b).await;
    a.run();
    b.run();
    linked(&a, &b).await;
    let mut times = Vec::new();
    for number in 0..60 {
        // Both directions: ordered here, and sent to be ordered there.
        let (from, to) = if number % 2 == 0 { (&a, &b) } else { (&b, &a) };
        let started = Instant::now();
        from.say(&room, &format!("Post {number}")).await;
        while to.texts(&room).await.len() <= number {
            assert!(started.elapsed() < PATIENCE);
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        times.push(started.elapsed());
    }
    times.sort_unstable();
    let (median, slow) = (times[times.len() / 2], times[times.len() * 95 / 100]);
    println!(
        "over the link: median {median:?}, 95% within {slow:?}, slowest {:?}",
        times[59]
    );
    assert!(slow < Duration::from_secs(1), "{times:?}");
    a.finish().await;
    b.finish().await;
}
