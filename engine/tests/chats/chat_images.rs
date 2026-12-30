//! Pictures in the app's chats, both ways, over a real server and database
//! with the fake CLIs of [`crate::fakes`]: a device uploads JPEG and PNG
//! files, sends them with or without a caption, and each CLI gets exactly
//! those bytes in that order, also when it answers after another account
//! failed, is steered, or belongs to a called group member. What a CLI
//! generates or shows with `/images` comes back as `assistant_images`.
//! Every active device reads the stored pictures, live and replayed;
//! nobody else does. A refused message stores nothing and spends no
//! upload. Modules `files` and `replies` cover what else a message may come
//! with, and `generated` the steps of a picture that is being made.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::chat::Chat;
use croffle_engine::config::ApprovalMode;
use croffle_engine::db::PgPool;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_engine::socket::PROTOCOL;
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, Envelope};
use croffle_proto::{decode_envelope, encode_envelope};
use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use reqwest::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::fakes::{Fakes, TOKEN_A, TOKEN_B, tag};
use crate::support::{self, TestDb, TestServer};

mod branches;
mod files;
mod generated;
mod replies;

/// Longest wait for a frame, a turn, or a fake to react.
const WAIT: Duration = Duration::from_secs(30);
const UPLOAD: &str = "/api/chat/images";
const PNG: &str = "image/png";
const JPEG: &str = "image/jpeg";
/// The largest picture, in bytes.
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// Whole pictures, all different: a PNG of 1x1, a JPEG of 3x2, a PNG of
/// 2x1, and a JPEG of 2x3.
const RED: Picture = Picture(
    PNG,
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP4z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC",
);
const WIDE: Picture = Picture(
    JPEG,
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////2wBDAaq0tPDS8P//////////////////////////////////////////////////////////////////////////////wAARCAACAAMDAREAAhEBAxEB/8QAFAABAAAAAAAAAAAAAAAAAAAAAv/EABQQAQAAAAAAAAAAAAAAAAAAAAD/xAAVAQEBAAAAAAAAAAAAAAAAAAABA//EABQRAQAAAAAAAAAAAAAAAAAAAAD/2gAMAwEAAhEDEQA/ACFH/9k=",
);
const GREEN: Picture = Picture(
    PNG,
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR42mNg+M8ARAAHAAH/v/VSwQAAAABJRU5ErkJggg==",
);
const TALL: Picture = Picture(
    JPEG,
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAKBueIx4ZKCMgoy0qqC+8P//8Nzc8P//////////////////////////////////////////////////////////2wBDAaq0tPDS8P//////////////////////////////////////////////////////////////////////////////wAARCAADAAIDAREAAhEBAxEB/8QAFAABAAAAAAAAAAAAAAAAAAAAA//EABQQAQAAAAAAAAAAAAAAAAAAAAD/xAAVAQEBAAAAAAAAAAAAAAAAAAABA//EABQRAQAAAAAAAAAAAAAAAAAAAAD/2gAMAwEAAhEDEQA/ADUD/9k=",
);

/// A media type and the base64 of a file of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Picture(&'static str, &'static str);

impl Picture {
    fn bytes(self) -> Vec<u8> {
        STANDARD.decode(self.1).expect("base64 fixture")
    }

    fn url(self) -> String {
        format!("data:{};base64,{}", self.0, self.1)
    }
}

/// [`WIDE`] grown to exactly `size` bytes with JPEG comments.
fn padded(size: usize) -> Vec<u8> {
    let small = WIDE.bytes();
    let mut left = size - small.len();
    let mut file = Vec::with_capacity(size);
    file.extend_from_slice(&small[..2]);
    while left > 0 {
        // A comment takes 4 to 65537 bytes; never leave less than 4.
        let part = match left {
            0..=65_537 => left,
            65_538..=65_540 => 65_000,
            _ => 65_537,
        };
        file.extend_from_slice(&[0xff, 0xfe]);
        let length = u16::try_from(part - 2).expect("comment length");
        file.extend_from_slice(&length.to_be_bytes());
        file.resize(file.len() + part - 4, b' ');
        left -= part;
    }
    file.extend_from_slice(&small[2..]);
    assert_eq!(file.len(), size);
    file
}

/// A migrated database, the fake CLIs, the API served in-process, and one
/// paired device with the first bot.
struct Env {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    auth: Auth,
    server: TestServer,
    http: reqwest::Client,
    key: String,
    bot: i64,
    session: i64,
}

impl Env {
    async fn start() -> Self {
        Self::with(ApprovalMode::default()).await
    }

    async fn with(mode: ApprovalMode) -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(Duration::from_secs(20), Duration::from_secs(60));
        let state = AppState::with_ai(pool.clone(), ai.clone()).with_approval_mode(mode);
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = Auth::new(pool.clone());
        let device = redeem(&auth, Kind::Device).await;
        let chat = Chat::new(pool.clone(), Events::new(pool.clone()), ai, Hub::default());
        let session = chat.create(device.id, "croffle").await.expect("add bot");
        let bot = chat
            .session_bot(device.id, session)
            .await
            .expect("bot of the new session");
        Self {
            db,
            pool,
            fakes,
            auth,
            server,
            http: reqwest::Client::new(),
            key: device.key,
            bot,
            session,
        }
    }

    /// An env whose first bot answers with `provider`'s account `alpha`.
    async fn on(provider: &str) -> Self {
        let env = Self::start().await;
        let alpha = env.account(provider, TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha)]).await;
        env
    }

    /// A second bot, Bea, on `claude`'s account `bravo`, and a group of it
    /// and the first bot, which leads: Bea's ID and the group's session.
    async fn room(&self) -> (i64, i64) {
        let bravo = self.account("claude", TOKEN_B).await;
        let direct = self.post("/api/bots", &json!({"name": "Bea"})).await["session_id"]
            .as_i64()
            .expect("session ID");
        let bea: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id = $1")
            .bind(direct)
            .fetch_one(&self.pool)
            .await
            .expect("read the bot");
        self.choose(bea, &[("claude", bravo)]).await;
        let room = self
            .post(
                "/api/chat/tree",
                &json!({"op": "chat", "bot_id": self.bot, "members": [self.bot, bea],
                    "title": "Team", "folder_id": null}),
            )
            .await["id"]
            .as_i64()
            .expect("room ID");
        (bea, room)
    }

    /// `POST`s JSON that must be taken; answers the JSON of the response.
    async fn post(&self, path: &str, body: &Value) -> Value {
        let response = support::request_with_body(
            self.server.addr(),
            "POST",
            path,
            &[
                "Content-Type: application/json",
                &format!("Authorization: Bearer {}", self.key),
            ],
            &body.to_string(),
        )
        .await;
        assert!([200, 201].contains(&response.status), "{response:?}");
        serde_json::from_str(&response.body).expect("JSON answer")
    }

    /// A new account of `provider`, signed in with `token`.
    async fn account(&self, provider: &str, token: &str) -> i64 {
        let added = self
            .post(
                "/api/ai/accounts",
                &json!({"provider": provider, "label": tag(token)}),
            )
            .await;
        let id = added["id"].as_i64().expect("account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .expect("read account directory");
        self.fakes.sign_in(provider, &dir, token);
        id
    }

    /// Saves the (provider, account) steps of `bot`.
    async fn choose(&self, bot: i64, steps: &[(&str, i64)]) {
        let steps: Vec<Value> = steps
            .iter()
            .map(|(provider, account)| {
                json!({"provider": provider, "account_id": account, "model": ""})
            })
            .collect();
        self.post("/api/ai/settings", &json!({"bot_id": bot, "steps": steps}))
            .await;
    }

    async fn upload(&self, key: &str, mime: &str, body: Vec<u8>) -> Answer {
        let request = self
            .http
            .post(self.url(UPLOAD))
            .bearer_auth(key)
            .header(CONTENT_TYPE, mime)
            .body(body);
        Answer::of(request).await
    }

    /// Uploads `body` as the device; answers its ID.
    async fn stage_bytes(&self, mime: &str, body: Vec<u8>) -> String {
        let answer = self.upload(&self.key, mime, body).await;
        assert!([200, 201].contains(&answer.status), "{answer:?}");
        let answer: Value = serde_json::from_slice(&answer.body).expect("JSON answer");
        let id = answer["id"].as_str().expect("upload ID").to_owned();
        assert_eq!(answer, json!({ "id": id }));
        assert!(
            id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "{id}"
        );
        id
    }

    async fn stage(&self, pictures: &[Picture]) -> Vec<String> {
        let mut ids = Vec::with_capacity(pictures.len());
        for picture in pictures {
            ids.push(self.stage_bytes(picture.0, picture.bytes()).await);
        }
        ids
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.server.addr())
    }

    /// `GET`s picture `index` of the event at `cursor`.
    async fn read(&self, key: &str, cursor: i64, index: usize) -> Answer {
        let url = self.url(&format!("{UPLOAD}/{cursor}/{index}"));
        Answer::of(self.http.get(url).bearer_auth(key)).await
    }

    /// Checks that `event` holds exactly `pictures`, in order.
    async fn assert_pictures(&self, key: &str, event: &v1::Event, pictures: &[Picture]) {
        assert_eq!(
            usize::try_from(event.image_count).expect("count"),
            pictures.len(),
            "{event:?}"
        );
        for (index, picture) in pictures.iter().enumerate() {
            let answer = self.read(key, event.cursor, index).await;
            assert_eq!(answer.status, 200, "{index}: {answer:?}");
            assert_eq!(answer.header(CONTENT_TYPE), picture.0, "{index}");
            assert_eq!(answer.header(CACHE_CONTROL), "no-store");
            assert_eq!(answer.header(X_CONTENT_TYPE_OPTIONS), "nosniff");
            assert_eq!(answer.body, picture.bytes(), "{index}");
        }
        let past = self.read(key, event.cursor, pictures.len()).await;
        assert_eq!(past.status, 400, "{past:?}");
    }

    /// The pictures and the text of the last turn `provider` ran as `tag`.
    fn asked(&self, provider: &str, tag: &str) -> (Vec<String>, String) {
        seen(
            provider,
            &self.fakes.record(&format!("turn-{provider}-{tag}")),
        )
    }

    async fn page(&self, key: &str) -> Page {
        let latest = sqlx::query_scalar("SELECT max(cursor) FROM croffle.events")
            .fetch_one(&self.pool)
            .await
            .expect("latest cursor");
        Page::open(self, key, latest).await.0
    }

    /// How many events the first bot's chat has.
    async fn stored(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE session_id = $1")
            .bind(self.session)
            .fetch_one(&self.pool)
            .await
            .expect("count events")
    }

    /// Checks that no event row holds one of `needles`, then drops
    /// everything.
    async fn finish(self, needles: &[String]) {
        let rows: Vec<String> = sqlx::query_scalar("SELECT e::text FROM croffle.events e")
            .fetch_all(&self.pool)
            .await
            .expect("read events");
        for row in &rows {
            assert!(!row.contains("base64"), "{row}");
            for needle in needles {
                assert!(!row.contains(needle), "{needle} in {row}");
            }
        }
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

async fn redeem(auth: &Auth, kind: Kind) -> Credentials {
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)))
        .await
        .expect("redeem pairing token")
}

/// A response whose body may be a picture.
#[derive(Debug)]
struct Answer {
    status: u16,
    headers: reqwest::header::HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    async fn of(request: reqwest::RequestBuilder) -> Self {
        let response = request.timeout(WAIT).send().await.expect("response");
        Self {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            body: response.bytes().await.expect("response body").into(),
        }
    }

    fn header(&self, name: reqwest::header::HeaderName) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }
}

/// The pictures, as `data:` URLs in order, and the text of the user input
/// in the protocol line `line` of `provider`.
fn seen(provider: &str, line: &str) -> (Vec<String>, String) {
    let line: Value = serde_json::from_str(line.trim_end()).expect("JSON line");
    let parts = if provider == "codex" {
        &line["params"]["input"]
    } else {
        &line["message"]["content"]
    };
    // Claude Code gets a message without pictures as the text itself.
    if let Some(text) = parts.as_str() {
        return (Vec::new(), text.to_owned());
    }
    let (mut pictures, mut text) = (Vec::new(), String::new());
    for part in parts.as_array().expect("structured input") {
        match part["type"].as_str() {
            Some("text") => text.push_str(part["text"].as_str().expect("text")),
            Some("image") if provider == "codex" => {
                pictures.push(part["url"].as_str().expect("image URL").to_owned());
            }
            Some("image") => {
                let source = &part["source"];
                assert_eq!(source["type"], "base64", "{source}");
                pictures.push(format!(
                    "data:{};base64,{}",
                    source["media_type"].as_str().expect("media type"),
                    source["data"].as_str().expect("image data")
                ));
            }
            _ => panic!("unexpected input part: {part}"),
        }
    }
    (pictures, text)
}

fn urls(pictures: &[Picture]) -> Vec<String> {
    pictures.iter().map(|picture| picture.url()).collect()
}

fn ends(event: &v1::Event) -> bool {
    ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str())
}

fn kinds(events: &[v1::Event]) -> Vec<&str> {
    events.iter().map(|event| event.kind.as_str()).collect()
}

fn of_kind<'a>(events: &'a [v1::Event], kind: &str) -> Vec<&'a v1::Event> {
    events.iter().filter(|event| event.kind == kind).collect()
}

/// The words of a turn's whole reply.
fn reply(events: &[v1::Event]) -> String {
    events
        .iter()
        .filter(|event| event.kind == "assistant_part" || event.kind == "assistant")
        .map(|event| event.text.as_str())
        .collect()
}

fn message(session: i64, text: &str, ids: &[String]) -> Payload {
    Payload::SendChat(v1::SendChat {
        session_id: session,
        text: text.to_owned(),
        model_override: None,
        image_ids: ids.to_vec(),
        file_ids: Vec::new(),
        reply_to: 0,
    })
}

/// A device's open socket.
struct Page(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Page {
    /// Connects with `key` after `cursor`; answers also what was replayed.
    async fn open(env: &Env, key: &str, cursor: i64) -> (Self, Vec<v1::Event>) {
        let mut request = format!("ws://{}/ws", env.server.addr())
            .into_client_request()
            .expect("valid client request");
        request
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
        let (ws, _) = connect_async(request).await.expect("upgrade accepted");
        let mut page = Self(ws);
        page.put(Payload::Authenticate(v1::Authenticate {
            key: key.to_owned(),
            cursor,
        }))
        .await;
        let mut replayed = Vec::new();
        loop {
            match page.next().await {
                Payload::Event(event) => replayed.push(event),
                Payload::Ready(ready) => {
                    assert!(ready.chat_images && ready.chat_files, "{ready:?}");
                    return (page, replayed);
                }
                other => panic!("unexpected frame: {other:?}"),
            }
        }
    }

    async fn put(&mut self, payload: Payload) {
        let bytes = encode_envelope(&Envelope {
            payload: Some(payload),
        })
        .expect("valid envelope");
        self.put_raw(bytes).await;
    }

    async fn put_raw(&mut self, bytes: Vec<u8>) {
        self.0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send frame");
    }

    async fn next(&mut self) -> Payload {
        loop {
            let frame = tokio::time::timeout(WAIT, self.0.next())
                .await
                .expect("frame in time")
                .expect("socket open")
                .expect("valid frame");
            if let Message::Binary(bytes) = frame {
                return decode_envelope(&bytes)
                    .expect("valid envelope")
                    .payload
                    .expect("payload set");
            }
        }
    }

    async fn send(&mut self, session: i64, text: &str, ids: &[String]) {
        self.put(message(session, text, ids)).await;
    }

    /// The events of `session` up to and including the first that `stop`
    /// accepts; an `Error` frame fails the test.
    async fn until(&mut self, session: i64, stop: impl Fn(&v1::Event) -> bool) -> Vec<v1::Event> {
        let mut events = Vec::new();
        loop {
            match self.next().await {
                Payload::Event(event) if event.session_id == session => {
                    let done = stop(&event);
                    events.push(event);
                    if done {
                        return events;
                    }
                }
                Payload::Error(error) => panic!("refused with {}", error.code),
                _ => {}
            }
        }
    }

    /// Sends a message and reads its whole turn.
    async fn turn(&mut self, session: i64, text: &str, ids: &[String]) -> Vec<v1::Event> {
        self.send(session, text, ids).await;
        self.until(session, ends).await
    }

    /// Sends a message that must be refused; answers the code.
    async fn refused(&mut self, session: i64, text: &str, ids: &[String]) -> String {
        self.send(session, text, ids).await;
        self.error(session).await
    }

    /// The code of the next `Error` frame, before any event of `session`.
    async fn error(&mut self, session: i64) -> String {
        loop {
            match self.next().await {
                Payload::Error(error) => return error.code,
                Payload::Event(event) => assert_ne!(event.session_id, session, "{event:?}"),
                _ => {}
            }
        }
    }
}

/// Pictures sent with a caption reach the CLI as they are and in order, and
/// the `user` event names only how many there are: live, replayed, and in
/// the history, for every active device and nobody else. The next message
/// may be pictures alone, which resumes the same session.
async fn sends(provider: &str) {
    let env = Env::on(provider).await;
    let other = redeem(&env.auth, Kind::Device).await;
    let mut page = env.page(&env.key).await;
    let sent = [RED, WIDE, GREEN];
    let ids = env.stage(&sent).await;
    let log = page.turn(env.session, "compare these", &ids).await;
    let user = &log[0];
    assert_eq!(
        (user.kind.as_str(), user.text.as_str()),
        ("user", "compare these")
    );
    assert!(log[1..].iter().all(|event| event.image_count == 0));
    assert_eq!(log.last().expect("end").kind, "assistant", "{log:?}");
    let (pictures, text) = env.asked(provider, "alpha");
    assert_eq!(pictures, urls(&sent));
    assert!(text.contains("compare these"), "{text}");

    // Another device replays the message and reads the same pictures.
    let (_, replayed) = Page::open(&env, &other.key, user.cursor - 1).await;
    assert_eq!(replayed.first(), Some(user));
    env.assert_pictures(&other.key, user, &sent).await;
    let history = env
        .post(
            "/api/chat/history",
            &json!({"session_id": env.session, "after": user.cursor - 1}),
        )
        .await;
    assert_eq!(history["events"][0]["cursor"], json!(user.cursor));
    assert_eq!(history["events"][0]["image_count"], json!(3));
    assert_eq!(history["events"][1]["image_count"], json!(0));

    // Pictures alone: no words are put in the user's mouth.
    let alone = [TALL, RED];
    let more = env.stage(&alone).await;
    let log = page.turn(env.session, "", &more).await;
    assert_eq!((log[0].kind.as_str(), log[0].text.as_str()), ("user", ""));
    assert_eq!(log.last().expect("end").kind, "assistant", "{log:?}");
    env.assert_pictures(&env.key, &log[0], &alone).await;
    let (pictures, text) = env.asked(provider, "alpha");
    assert_eq!(pictures, urls(&alone));
    assert!(!text.trim().is_empty(), "the CLI is told what to do");
    let threads = env.fakes.lines(&format!("threads-{provider}"));
    assert!(threads[1].starts_with("alpha resume "), "{threads:?}");

    // An event without pictures has none, and a key opens them only while
    // its device is active.
    let end = log.last().expect("end").cursor;
    assert_eq!(env.read(&env.key, end, 0).await.status, 400);
    let query = env.url(&format!("{UPLOAD}/{}/0?key=1", user.cursor));
    let query = env.http.get(query).bearer_auth(&env.key);
    assert_eq!(Answer::of(query).await.status, 400);
    let node = redeem(&env.auth, Kind::Node).await;
    assert_eq!(env.read(&node.key, user.cursor, 0).await.status, 403);
    env.auth.revoke(other.id).await.expect("revoke");
    assert_eq!(env.read(&other.key, user.cursor, 0).await.status, 401);
    let bare = env
        .http
        .get(env.url(&format!("{UPLOAD}/{}/0", user.cursor)));
    assert_eq!(Answer::of(bare).await.status, 401);

    env.finish(&[ids, more].concat()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_gets_the_sent_pictures_in_order() {
    sends("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_gets_the_sent_pictures_in_order() {
    sends("claude").await;
}

/// The next step, of the other provider, gets the same pictures and files
/// when the first account is at its limit.
#[tokio::test(flavor = "multi_thread")]
async fn a_fallback_account_gets_the_same_pictures() {
    let env = Env::start().await;
    let first = env.account("codex", TOKEN_A).await;
    let second = env.account("claude", TOKEN_B).await;
    env.choose(env.bot, &[("codex", first), ("claude", second)])
        .await;
    env.fakes.plan("codex", TOKEN_A, "limit");
    let sent = [WIDE, RED];
    let ids = env.stage(&sent).await;
    let note = env.stage_note().await;
    let log = env
        .page(&env.key)
        .await
        .turn_with(env.session, "which one?", &ids, &[note])
        .await;
    assert_eq!(of_kind(&log, "ai_fallback").len(), 1, "{:?}", kinds(&log));
    assert_eq!(reply(&log), "Hello from bravo");
    for (provider, tag) in [("codex", "alpha"), ("claude", "bravo")] {
        let (pictures, text) = env.asked(provider, tag);
        assert_eq!(pictures, urls(&sent), "{provider}");
        assert!(text.contains("which one?"), "{provider}: {text}");
        assert!(text.contains(files::NOTE), "{provider}: {text}");
    }
    env.finish(&ids).await;
}

/// Pictures sent during a reply steer it; when the CLI refuses the
/// steering, they are asked again in the message's own turn.
async fn steers(provider: &str, accepted: bool) {
    let env = Env::on(provider).await;
    env.fakes.plan(provider, TOKEN_A, "steer");
    if !accepted {
        env.fakes.steering(provider, TOKEN_A, "reject");
    }
    let mut page = env.page(&env.key).await;
    page.send(env.session, "first", &[]).await;
    page.until(env.session, |event| event.kind == "ai_delta")
        .await;
    env.fakes.plan(provider, TOKEN_A, "reply");

    let sent = [GREEN, TALL];
    let ids = env.stage(&sent).await;
    page.send(env.session, "and these?", &ids).await;
    let mut log = page.until(env.session, ends).await;
    let steered = env.fakes.lines(&format!("steer-{provider}-alpha"));
    assert_eq!(steered.len(), 1, "{steered:?}");
    let (pictures, text) = seen(provider, &steered[0]);
    assert_eq!(pictures, urls(&sent));
    assert!(text.contains("and these?"), "{text}");
    assert_eq!(
        of_kind(&log, "ai_steered").len(),
        usize::from(accepted),
        "{:?}",
        kinds(&log)
    );
    if !accepted {
        log.extend(page.until(env.session, ends).await);
        let (pictures, text) = env.asked(provider, "alpha");
        assert_eq!(pictures, urls(&sent));
        assert!(text.contains("and these?"), "{text}");
    }
    assert_eq!(log.last().expect("end").kind, "assistant", "{log:?}");
    let users = of_kind(&log, "user");
    assert_eq!(users.len(), 1, "{:?}", kinds(&log));
    assert_eq!(users[0].text, "and these?");
    env.assert_pictures(&env.key, users[0], &sent).await;
    env.finish(&ids).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_takes_pictures_into_the_running_turn() {
    steers("codex", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_takes_pictures_into_the_running_turn() {
    steers("claude", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_of_a_refused_steering_wait_for_their_own_turn() {
    steers("codex", false).await;
}

/// In a new group chat the lead and the member it calls both see the
/// pictures and the file of the one message, whose uploads are spent once.
#[tokio::test(flavor = "multi_thread")]
async fn a_called_group_member_sees_the_pictures_too() {
    let env = Env::on("claude").await;
    let (bea, room) = env.room().await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes
        .deltas_for(TOKEN_A, &["/room call all", "Bea knows more."]);

    let sent = [TALL, GREEN];
    let ids = env.stage(&sent).await;
    let mut page = env.page(&env.key).await;
    let note = env.stage_note().await;
    let mut log = page.turn_with(room, "what are these?", &ids, &[note]).await;
    log.extend(page.until(room, ends).await);
    let answers: Vec<(i64, &str)> = of_kind(&log, "assistant")
        .iter()
        .map(|event| (event.bot_id, event.text.as_str()))
        .collect();
    assert_eq!(
        answers,
        [(env.bot, "Bea knows more."), (bea, "Hello from bravo")]
    );
    for tag in ["alpha", "bravo"] {
        let (pictures, text) = env.asked("claude", tag);
        assert_eq!(pictures, urls(&sent), "{tag}");
        assert!(text.contains("what are these?"), "{tag}: {text}");
        assert!(text.contains(files::NOTE), "{tag}: {text}");
    }
    let users = of_kind(&log, "user");
    assert_eq!(users.len(), 1, "{:?}", kinds(&log));
    env.assert_pictures(&env.key, users[0], &sent).await;
    env.finish(&ids).await;
}

/// A message outside the limits, or naming an upload that is not this
/// device's own, unused, and fresh, is refused whole: no event, no run,
/// and its good uploads can still be sent.
#[tokio::test(flavor = "multi_thread")]
async fn refused_messages_store_nothing_and_spend_nothing() {
    let env = Env::on("codex").await;
    let mut page = env.page(&env.key).await;
    let session = env.session;
    let [good, used, expired]: [String; 3] = env
        .stage(&[RED, WIDE, GREEN])
        .await
        .try_into()
        .expect("three uploads");
    page.turn(session, "spend one", std::slice::from_ref(&used))
        .await;
    let other = redeem(&env.auth, Kind::Device).await;
    let foreign = env.upload(&other.key, PNG, RED.bytes()).await;
    let foreign = serde_json::from_slice::<Value>(&foreign.body).expect("JSON")["id"]
        .as_str()
        .expect("upload ID")
        .to_owned();
    let aged = sqlx::query(
        "UPDATE croffle.chat_images SET expires_at = now() - interval '1 second' \
         WHERE upload_id = $1",
    )
    .bind(&expired)
    .execute(&env.pool)
    .await
    .expect("age the upload");
    assert_eq!(aged.rows_affected(), 1);

    let before = env.stored().await;
    let unknown = "0".repeat(32);
    for (text, ids) in [
        ("unknown", vec![good.clone(), unknown]),
        ("used", vec![good.clone(), used]),
        ("foreign", vec![good.clone(), foreign]),
        ("expired", vec![good.clone(), expired]),
        ("/run ls", vec![good.clone()]),
    ] {
        assert_eq!(page.refused(session, text, &ids).await, "invalid", "{text}");
        assert_eq!(env.stored().await, before, "{text}");
    }

    // Messages no client may even encode, one picture too many included,
    // also end the connection.
    let mut seven = env.stage(&[RED; 6]).await;
    seven.push(good.clone());
    for (text, ids) in [
        ("", vec![]),
        ("twice", vec![good.clone(), good.clone()]),
        (
            "malformed",
            vec![good.clone(), "../../etc/passwd".to_owned()],
        ),
        ("seven", seven.clone()),
    ] {
        let envelope = Envelope {
            payload: Some(message(session, text, &ids)),
        };
        let mut page = env.page(&env.key).await;
        page.put_raw(envelope.encode_to_vec()).await;
        assert_eq!(page.error(session).await, "invalid", "{text}");
        assert_eq!(env.stored().await, before, "{text}");
    }
    let log = page.turn(session, "six", &seven[..6]).await;
    env.assert_pictures(&env.key, &log[0], &[RED; 6]).await;

    // Each fits, but not together.
    let before = env.stored().await;
    let mut heavy = Vec::new();
    for _ in 0..2 {
        heavy.push(env.stage_bytes(JPEG, padded(MAX_BYTES)).await);
    }
    heavy.push(good.clone());
    assert_eq!(page.refused(session, "heavy", &heavy).await, "invalid");
    assert_eq!(env.stored().await, before);

    // The one upload named by every refused message was never spent.
    let log = page.turn(session, "", std::slice::from_ref(&good)).await;
    env.assert_pictures(&env.key, &log[0], &[RED]).await;
    assert_eq!(env.asked("codex", "alpha").0, urls(&[RED]));
    env.finish(&[good]).await;
}

/// Only an active device uploads, and only a whole JPEG or PNG of at most
/// 4 MiB under its own media type.
#[tokio::test(flavor = "multi_thread")]
async fn uploads_take_only_whole_pictures_from_devices() {
    let env = Env::start().await;
    let node = redeem(&env.auth, Kind::Node).await;
    let bare = env
        .http
        .post(env.url(UPLOAD))
        .header(CONTENT_TYPE, PNG)
        .body(RED.bytes());
    assert_eq!(Answer::of(bare).await.status, 401);
    let refused = env.upload(&node.key, PNG, RED.bytes()).await;
    assert_eq!(refused.status, 403, "{refused:?}");

    for mime in ["image/gif", "image/svg+xml", "application/octet-stream"] {
        let refused = env.upload(&env.key, mime, RED.bytes()).await;
        assert_eq!(refused.status, 415, "{mime}: {refused:?}");
    }
    let (png, jpeg) = (RED.bytes(), WIDE.bytes());
    for (what, mime, body) in [
        ("empty", PNG, Vec::new()),
        ("not a picture", PNG, b"<svg onload=alert(1)>".to_vec()),
        ("JPEG as PNG", PNG, jpeg.clone()),
        ("PNG as JPEG", JPEG, png.clone()),
        ("cut PNG", PNG, png[..png.len() / 2].to_vec()),
        ("signature alone", PNG, png[..8].to_vec()),
        ("cut JPEG", JPEG, jpeg[..jpeg.len() / 2].to_vec()),
    ] {
        let refused = env.upload(&env.key, mime, body).await;
        assert_eq!(refused.status, 400, "{what}: {refused:?}");
    }

    // The largest picture passes; one byte more is refused by its declared
    // length, before any of it is read.
    env.stage_bytes(JPEG, padded(MAX_BYTES)).await;
    let refused = support::request(
        env.server.addr(),
        "POST",
        UPLOAD,
        &[
            &format!("Authorization: Bearer {}", env.key),
            "Content-Type: image/jpeg",
            &format!("Content-Length: {}", MAX_BYTES + 1),
        ],
    )
    .await;
    assert_eq!(refused.status, 413, "{refused:?}");
    env.finish(&[]).await;
}

/// What a CLI generates natively is stored once per picture and in order,
/// after the words before it, or with no words at all. The user's own
/// pictures never come back as an answer.
async fn generates(provider: &str) {
    let env = Env::on(provider).await;
    env.fakes.plan(provider, TOKEN_A, "pictures");
    let mut page = env.page(&env.key).await;
    let drawn = [WIDE, GREEN, RED];
    let mut ids = Vec::new();
    for words in ["Here they are.", ""] {
        env.fakes.pictures(words, &drawn.map(|picture| picture.1));
        let sent = env.stage(&[TALL]).await;
        let log = page.turn(env.session, "draw three like this", &sent).await;
        ids.extend(sent);
        assert_eq!(
            log.last().expect("end").kind,
            "assistant",
            "{:?}",
            kinds(&log)
        );
        assert_eq!(reply(&log), words);
        // The pictures stand after the words streamed before them.
        let marks: Vec<&str> = of_kind(&log, "ai_boundary")
            .iter()
            .map(|event| event.text.as_str())
            .collect();
        let expected: &[&str] = if words.is_empty() { &[] } else { &["14"] };
        assert_eq!(marks, expected);
        let mut left = &drawn[..];
        for gallery in of_kind(&log, "assistant_images") {
            assert_eq!((gallery.bot_id, gallery.text.as_str()), (env.bot, ""));
            let count = usize::try_from(gallery.image_count).expect("count");
            assert!((1..=left.len()).contains(&count), "{gallery:?}");
            let (these, rest) = left.split_at(count);
            env.assert_pictures(&env.key, gallery, these).await;
            left = rest;
        }
        assert!(left.is_empty(), "never shown: {left:?}");
    }
    env.finish(&ids).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_answers_with_generated_pictures() {
    generates("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_answers_with_generated_pictures() {
    generates("claude").await;
}

/// The `/images` action of `images` with a caption.
fn show(images: &[String]) -> String {
    format!(
        "/images {}",
        json!({"images": images, "caption": "Two views"})
    )
}

/// `/images` shows inlined pictures of both CLIs as one captioned gallery,
/// without an approval even where actions need one, and answers how many it
/// sent. A call outside its rules is refused without a trace.
#[tokio::test(flavor = "multi_thread")]
async fn the_images_tool_shows_a_gallery() {
    let env = Env::with(ApprovalMode::Manual).await;
    let mut page = env.page(&env.key).await;
    let shown = [TALL, RED];
    for provider in ["codex", "claude"] {
        let alpha = env.account(provider, TOKEN_A).await;
        env.choose(env.bot, &[(provider, alpha)]).await;
        env.fakes.plan(provider, TOKEN_A, "tools");
        env.fakes.actions(&[
            show(&[]),
            show(&urls(&[RED; 7])),
            show(&["http://example.com/a.png".to_owned()]),
            show(&urls(&shown)),
            show(&["https://127.0.0.1/a.png".to_owned()]),
            show(&["data:image/svg+xml;base64,PHN2Zy8+".to_owned()]),
        ]);
        let log = page.turn(env.session, "show me", &[]).await;
        let answers = env.fakes.lines(&format!("tool-{provider}-alpha"));
        assert_eq!(answers.len(), 6, "{provider}: {answers:?}");
        for refused in answers[..3].iter().chain(&answers[4..]) {
            assert!(refused.contains("invalid"), "{provider}: {refused}");
        }
        assert!(answers[3].contains(r#"{\"sent\":2}"#), "{}", answers[3]);

        let steps: Vec<(&str, &str)> = log
            .iter()
            .filter(|event| {
                !["ai_delta", "ai_boundary", "assistant_part"].contains(&event.kind.as_str())
            })
            .map(|event| (event.kind.as_str(), event.text.as_str()))
            .collect();
        assert_eq!(
            steps,
            [
                ("user", "show me"),
                ("ai_started", ""),
                ("ai_tool", "/images send"),
                ("result", "ok"),
                ("assistant_images", "Two views"),
                ("assistant", "tools done"),
            ],
            "{provider}"
        );
        let gallery = of_kind(&log, "assistant_images")[0];
        assert_eq!(gallery.bot_id, env.bot);
        env.assert_pictures(&env.key, gallery, &shown).await;
    }
    env.finish(&[]).await;
}
