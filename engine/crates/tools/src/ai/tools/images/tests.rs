//! `/images` calls of a bot's turn against a database of their own, through
//! [`tools::execute`] as a CLI's call takes it, with the screen of a mock
//! node, and downloads from a loopback server, which no call itself may reach.

use std::time::Duration;

use axum::Router;
use axum::http::header::{CONTENT_TYPE, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use tokio::net::TcpListener;

use super::*;
use crate::ai::tools::{self, Focus};
use crate::ingress::IngressPolicy;
use crate::nodes::observe::classify;
use crate::nodes::{self, ToolOutput};
use crate::outbound;
use crate::testing::Workspace as AppState;
use crate::testing::{Database, Screen, last_call};

mod generated;

/// A 1x1 and a 2x1 PNG file.
const RED: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";
const BLUE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGNgYPgPRAAFAgH/wSuWnwAAAABJRU5ErkJggg==";
const WAIT: Duration = Duration::from_secs(20);

fn bytes(data: &str) -> Vec<u8> {
    STANDARD.decode(data).expect("test data decodes")
}

fn inline(data: &str) -> String {
    format!("data:image/png;base64,{data}")
}

fn shows(body: &str) -> Result<Gallery, Fault> {
    match Request::parse(body)? {
        Request::Show(gallery) => Ok(gallery),
        Request::Generate(_) => panic!("no picture is to be made: {body}"),
    }
}

pub fn parse(body: &Value) -> Result<Gallery, Fault> {
    shows(&body.to_string())
}

/// Hands `image` to the turn of `focus`, as the call at `cursor` captured it.
fn capture(focus: &Focus, cursor: i64, image: &[u8]) {
    let action = classify(r#"{"type":"screenshot"}"#).expect("action");
    let mut outcome = Ok(ToolOutput {
        text: "{}".to_owned(),
        images: vec![nodes::Image {
            mime: sniff(image),
            data: STANDARD.encode(image),
        }],
        observation: true,
    });
    focus.settle(1, &action, cursor, &mut outcome);
}

struct Engine {
    database: Database,
    state: AppState,
    device: i64,
    session: i64,
    bot: i64,
    turn: i64,
}

impl Engine {
    /// A new bot in a running turn of its own chat.
    async fn start() -> Self {
        Self::with(AppState::new).await
    }

    async fn with(state: impl FnOnce(crate::db::PgPool) -> AppState) -> Self {
        let database = Database::create().await;
        let state = state(database.pool.clone());
        let device = database.pair().await;
        let session = state.chat.create(device, "Bot").await.expect("add a bot");
        let bot = state.chat.session_bot(device, session).await.expect("bot");
        let mut engine = Self {
            database,
            state,
            device,
            session,
            bot,
            turn: 0,
        };
        engine.begin(session).await;
        engine
    }

    /// Starts a turn of the bot in `session`, the one of later calls.
    async fn begin(&mut self, session: i64) {
        let started = v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: self.bot,
            session_id: session,
            ..v1::Event::default()
        };
        let started = self.state.events.append(self.device, started).await;
        self.session = session;
        self.turn = started.expect("event").cursor;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, cancel_requested = false, \
             lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(self.turn)
        .execute(&self.database.pool)
        .await
        .expect("start the turn");
    }

    /// Runs `body` for the turn, whose bot has no approval policy of its
    /// own and which took no screenshot, under `mode`.
    async fn call(&self, mode: ApprovalMode, body: &Value) -> Result<String, Fault> {
        self.show(mode, &Focus::default(), body).await
    }

    /// [`Engine::call`] for the turn of `focus`.
    async fn show(&self, mode: ApprovalMode, focus: &Focus, body: &Value) -> Result<String, Fault> {
        self.run(mode, focus, &format!("/images {body}")).await
    }

    async fn run(&self, mode: ApprovalMode, focus: &Focus, action: &str) -> Result<String, Fault> {
        let context = Context {
            pool: &self.state.pool,
            ai: &self.state.ai,
            events: &self.state.events,
            nodes: &self.state.nodes,
            channels: &self.state.channels,
            device: self.device,
            session: self.session,
            bot: self.bot,
            turn: self.turn,
            approval_mode: mode,
            question_cursor: None,
            reaction_room: None,
            calls: None,
            call: None,
        };
        tools::execute(&context, focus, action)
            .await
            .map(|output| output.text)
    }

    /// Decides the turn's approval once it is asked for, after `before`.
    async fn decide(&self, approve: bool, before: impl FnOnce()) {
        let pending = async {
            loop {
                let pending: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM croffle.approvals WHERE ai_turn = $1 AND state = 'pending'",
                )
                .bind(self.turn)
                .fetch_optional(&self.database.pool)
                .await
                .expect("read approvals");
                if let Some(approval) = pending {
                    return approval;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let approval = tokio::time::timeout(WAIT, pending)
            .await
            .expect("an approval is asked for in time");
        before();
        let decided = self.state.chat.decide(self.device, approval, approve);
        decided.await.expect("decide");
    }

    /// Type and bytes of the pictures stored with the event at `cursor`.
    async fn stored(&self, cursor: i64) -> Vec<(String, Vec<u8>)> {
        let pictures = images::load(&self.database.pool, cursor).await;
        let pictures = pictures.expect("stored pictures").into_iter();
        pictures
            .map(|picture| (picture.mime().to_owned(), picture.bytes().to_vec()))
            .collect()
    }

    /// The events since the turn started.
    async fn log(&self) -> Vec<v1::Event> {
        self.state.events.page(self.turn).await.expect("events")
    }

    /// Kind, text, and image count of the events since the turn started.
    async fn logged(&self) -> Vec<(String, String, u32)> {
        let events = self.log().await.into_iter();
        events
            .map(|event| (event.kind, event.text, event.image_count))
            .collect()
    }
}

fn event(kind: &str, text: &str, images: u32) -> (String, String, u32) {
    (kind.to_owned(), text.to_owned(), images)
}

#[test]
fn a_request_has_one_to_six_public_or_inline_images() {
    let url = "https://pictures.example.com/a.png?width=640";
    let most = vec![url; MAX_IMAGES];
    let gallery = parse(&json!({"images": most, "caption": " Six "})).expect("a gallery");
    assert_eq!(gallery.sources.len(), MAX_IMAGES);
    assert_eq!(gallery.caption, "Six");
    let jpeg = parse(&json!({"images": ["data:image/jpeg;base64,/9j/"]})).expect("a gallery");
    assert!(matches!(
        &jpeg.sources[..],
        [Source::Inline(JPEG, data)] if data == b"\xff\xd8\xff"
    ));

    for bad in [
        json!({}),
        json!({"images": []}),
        json!({"images": url}),
        json!({"images": vec![url; MAX_IMAGES + 1]}),
        json!({"images": [url], "session_id": 1}),
        json!({"images": [url], "caption": 1}),
        json!({"images": [url], "caption": "a\0b"}),
        json!({"images": [url], "caption": "a".repeat(MAX_CAPTION + 1)}),
        json!([[url], "caption"]),
    ] {
        assert_eq!(parse(&bad).err(), Some(Fault::Invalid), "{bad}");
    }
    let twice = format!(r#"{{"images":["{url}"],"images":["{url}"]}}"#);
    assert_eq!(shows(&twice).err(), Some(Fault::Invalid));
}

#[test]
fn an_image_that_is_not_public_or_carries_a_credential_is_refused() {
    for bad in [
        "",
        "a.png",
        "file:///etc/hosts",
        "http://pictures.example.com/a.png",
        "https://user:pass@pictures.example.com/a.png",
        "https://127.0.0.1/a.png",
        "https://[::1]/a.png",
        "https://169.254.169.254/latest",
        "https://db.internal/a.png",
        "https://pictures.example.com/a.png?token=0123456789abcdef",
        "data:image/png,abc",
        "data:image/png;base64,not base64",
        "data:image/svg+xml;base64,PHN2Zy8+",
        "data:text/html;base64,PGI+",
    ] {
        // One bad image refuses the good one beside it too.
        let body = json!({"images": [inline(RED), bad]});
        assert_eq!(parse(&body).err(), Some(Fault::Invalid), "{bad}");
    }
}

#[test]
fn a_screenshot_is_named_by_one_positive_whole_number_alone() {
    let shot = json!({"screenshot": 123});
    let gallery = parse(&json!({"images": [shot, inline(RED)]})).expect("a gallery");
    assert!(matches!(
        &gallery.sources[..],
        [Source::Screenshot(123), Source::Inline(PNG, _)]
    ));

    for bad in [
        json!({}),
        json!({"screenshot": 0}),
        json!({"screenshot": -1}),
        json!({"screenshot": 1.5}),
        json!({"screenshot": 1.0}),
        json!({"screenshot": u64::MAX}),
        json!({"screenshot": "123"}),
        json!({"screenshot": null}),
        json!({"screenshot": [123]}),
        json!({"screenshot": 123, "name": "screen.png"}),
        json!({"image": 123}),
        json!([123]),
        json!(123),
        json!(null),
    ] {
        let body = json!({"images": [inline(RED), bad]});
        assert_eq!(parse(&body).err(), Some(Fault::Invalid), "{body}");
    }
    let twice = r#"{"images":[{"screenshot":1,"screenshot":2}]}"#;
    assert_eq!(shows(twice).err(), Some(Fault::Invalid));
}

#[test]
fn a_node_file_is_named_by_its_path_and_maybe_its_node() {
    let gallery = parse(&json!({"images": [
        {"path": " plots/a b.png "},
        {"path": "/home/me/a.jpg", "node": 3},
    ]}));
    let shown: Vec<_> = gallery
        .as_ref()
        .expect("a gallery")
        .sources
        .iter()
        .map(Source::shown)
        .collect();
    assert_eq!(shown, ["plots/a b.png", "node 3: /home/me/a.jpg"]);

    let key = format!("a/{}.png", "Bearer fake123456789012");
    for bad in [
        json!({"path": ""}),
        json!({"path": " "}),
        json!({"path": 1}),
        json!({"path": "a\nb.png"}),
        json!({"path": "a\u{0}.png"}),
        json!({"path": "a".repeat(MAX_PATH + 1)}),
        json!({"path": key}),
        json!({"path": "a.png", "node": 0}),
        json!({"path": "a.png", "node": null}),
        json!({"path": "a.png", "node": "3"}),
        json!({"path": "a.png", "screenshot": 1}),
        json!({"path": "a.png", "name": "b.png"}),
        json!({"node": 3}),
    ] {
        let body = json!({"images": [bad]});
        assert_eq!(parse(&body).err(), Some(Fault::Invalid), "{body}");
    }
}

#[test]
fn a_file_that_is_no_picture_to_show_is_called_what_it_is() {
    for (data, name) in [
        (b"RIFF\x10\0\0\0WEBPVP8 ".as_slice(), "WebP"),
        (b"GIF89a\x01\0", "GIF"),
        (b"\0\0\0\x18ftypheic\0\0\0\0", "HEIC"),
        (b"\0\0\0\x1cftypavif\0\0\0\0", "AVIF"),
        (b"\0\0\0\x18ftypmp42\0\0\0\0", "video"),
        (b"<?xml version=\"1.0\"?>\n<svg xmlns=\"x\"/>", "SVG"),
        (b"%PDF-1.7\n", "PDF"),
        (b"", "empty"),
        (b"RIFF", "known type"),
        (b"date,amount\n", "known type"),
    ] {
        assert!(kind(data).contains(name), "{name}: {}", kind(data));
    }
}

#[tokio::test]
async fn pictures_that_need_no_download_are_bounded_together() {
    // Nothing listens there: none of these is looked up in the database.
    let pool = crate::db::PgPool::connect_lazy("postgres://croffle@127.0.0.1:1/croffle");
    let state = AppState::new(pool.expect("lazy pool"));
    let context = Context {
        pool: &state.pool,
        ai: &state.ai,
        events: &state.events,
        nodes: &state.nodes,
        channels: &state.channels,
        device: 1,
        session: 1,
        bot: 1,
        turn: 1,
        approval_mode: ApprovalMode::Auto,
        question_cursor: None,
        reaction_room: None,
        calls: None,
        call: None,
    };
    let focus = Focus::default();
    // Not a whole PNG, which only shows once the size is accepted.
    let mut large = PNG_SIGNATURE.to_vec();
    large.resize(MAX_BYTES, 0);
    capture(&focus, 7, &large);
    let load = async |images: Value| {
        let gallery = parse(&json!({ "images": images })).expect("a gallery");
        let loaded = load(&context, &focus, 1, gallery.sources).await;
        loaded.err().map(|failure| failure.fault())
    };
    let shot = json!({"screenshot": 7});
    assert_eq!(load(json!([shot, shot])).await, Some(Fault::Invalid));
    let over = json!([shot, inline(RED), shot]);
    assert_eq!(load(over).await, Some(Fault::Limited));
    // Nobody is contacted for a request that is too large anyway.
    let mixed = json!(["https://pictures.example.com/a.png", shot, shot, shot]);
    assert_eq!(load(mixed).await, Some(Fault::Limited));
}

#[test]
fn the_longest_request_fits_its_approval() {
    let label = "a".repeat(63);
    let host = [label.as_str(); 3].join(".");
    let url = format!("https://{host}.example.com/a.png");
    let caption = format!("a{}a", "\u{1}".repeat(MAX_CAPTION - 2));
    let gallery =
        parse(&json!({"images": vec![url; MAX_IMAGES], "caption": caption})).expect("a gallery");
    let shown = shown(LABEL, &gallery.sources, &gallery.caption).expect("an approval");
    assert!(
        shown.len() <= croffle_proto::MAX_CHAT_TEXT_BYTES,
        "{}",
        shown.len()
    );
}

#[tokio::test]
async fn a_download_is_bounded_and_never_redirected() {
    let app = Router::new()
        .route(
            "/a.png",
            get(|headers: HeaderMap| async move {
                assert!(!headers.contains_key("authorization"));
                ([(CONTENT_TYPE, "application/octet-stream")], bytes(RED))
            }),
        )
        .route(
            "/moved",
            get(|| async { (StatusCode::FOUND, [(LOCATION, "/a.png")]) }),
        )
        .route("/large", get(|| async { vec![0_u8; MAX_BYTES + 1] }));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let policy = IngressPolicy::default();
    let server = tokio::spawn(crate::server::serve(
        listener,
        app,
        policy,
        std::future::pending(),
    ));
    let client = outbound::client().expect("client");
    let fetch = async |path: &str, before: usize| {
        let url = Url::parse(&format!("{base}{path}")).expect("URL");
        download(&client, url, &AtomicUsize::new(before)).await
    };

    let red = bytes(RED);
    let left = MAX_TOTAL - red.len();
    assert_eq!(fetch("/a.png", left).await, Ok(red.clone()));
    assert_eq!(sniff(&red), PNG);
    assert_eq!(fetch("/a.png", left + 1).await, Err(Fault::Limited));
    assert_eq!(fetch("/large", 0).await, Err(Fault::Limited));
    assert_eq!(fetch("/moved", 0).await, Err(Fault::Unavailable));
    assert_eq!(fetch("/missing", 0).await, Err(Fault::Unavailable));
    server.abort();
}

#[tokio::test]
async fn inline_images_are_shown_in_order_without_an_approval() {
    let engine = Engine::start().await;
    let body = json!({"images": [inline(BLUE), inline(RED)], "caption": "Blue, then red"});
    // Nobody is contacted, so nobody is asked.
    let sent = engine.call(ApprovalMode::Manual, &body).await;
    assert_eq!(sent.as_deref(), Ok(r#"{"sent":2}"#));
    let sent = engine
        .call(ApprovalMode::Auto, &json!({"images": [inline(RED)]}))
        .await;
    assert_eq!(sent.as_deref(), Ok(r#"{"sent":1}"#));

    assert_eq!(
        engine.logged().await,
        [
            event("ai_tool", LABEL, 0),
            event("result", "ok", 0),
            event("assistant_images", "Blue, then red", 2),
            event("ai_tool", LABEL, 0),
            event("result", "ok", 0),
            event("assistant_images", "", 1),
        ]
    );
    let events = engine.log().await;
    assert_eq!(events[2].bot_id, engine.bot);
    let png = |data| (PNG.to_owned(), bytes(data));
    assert_eq!(engine.stored(events[2].cursor).await, [png(BLUE), png(RED)]);
    engine.database.drop().await;
}

#[tokio::test]
async fn a_screenshot_the_turn_took_is_shown_byte_for_byte_by_one_call() {
    let engine = Engine::start().await;
    let mut screen = Screen::link(&engine.state).await;
    let focus = Focus::default();
    let look = engine.run(
        ApprovalMode::Auto,
        &focus,
        r#"/computer {"type":"screenshot"}"#,
    );
    let node = async {
        let id = screen.asked().await;
        screen.answer(id, &bytes(RED)).await;
    };
    let (taken, ()) = tokio::join!(look, node);
    let taken = taken.expect("a screenshot");
    let cursor = last_call(&engine.database.pool).await;
    let one = json!({"images": [{"screenshot": cursor}]});
    assert!(taken.contains(&format!("/images {one}")), "{taken}");
    let before = engine.log().await.len();

    // Nobody is contacted, so nobody is asked.
    let sent = engine.show(ApprovalMode::Manual, &focus, &one).await;
    assert_eq!(sent.as_deref(), Ok(r#"{"sent":1}"#));
    let mixed = json!({
        "images": [inline(BLUE), {"screenshot": cursor}, inline(BLUE)],
        "caption": "Between",
    });
    let sent = engine.show(ApprovalMode::Manual, &focus, &mixed).await;
    assert_eq!(sent.as_deref(), Ok(r#"{"sent":3}"#));

    assert_eq!(
        engine.logged().await[before..],
        [
            event("ai_tool", LABEL, 0),
            event("result", "ok", 0),
            event("assistant_images", "", 1),
            event("ai_tool", LABEL, 0),
            event("result", "ok", 0),
            event("assistant_images", "Between", 3),
        ]
    );
    let events = engine.log().await;
    let png = |data| (PNG.to_owned(), bytes(data));
    assert_eq!(engine.stored(events[before + 2].cursor).await, [png(RED)]);
    assert_eq!(
        engine.stored(events[before + 5].cursor).await,
        [png(BLUE), png(RED), png(BLUE)]
    );
    engine.database.drop().await;
}

#[tokio::test]
async fn a_screenshot_the_turn_no_longer_has_shows_nothing() {
    let engine = Engine::start().await;
    let focus = Focus::default();
    capture(&focus, 40, &bytes(RED));
    capture(&focus, 50, &bytes(BLUE));
    let other = Focus::default();
    // Replaced, never taken, and another turn's.
    for (focus, cursor) in [(&focus, 40), (&focus, 51), (&other, 50)] {
        let before = engine.log().await.len();
        let body = json!({"images": [inline(RED), {"screenshot": cursor}]});
        let stale = engine.show(ApprovalMode::Auto, focus, &body).await;
        assert_eq!(stale, Err(Fault::Conflict), "{cursor}");
        assert_eq!(
            engine.logged().await[before..],
            [event("ai_tool", LABEL, 0), event("error", "conflict", 0)],
            "{cursor}"
        );
    }
    engine.database.drop().await;
}

#[tokio::test]
async fn a_screenshot_replaced_during_the_approval_is_not_shown() {
    let engine = Engine::start().await;
    let focus = Focus::default();
    capture(&focus, 40, &bytes(RED));
    // Were the screenshot not looked up first, this host would not resolve
    // and the call would be `Unavailable`.
    let body = json!({"images": ["https://pictures.example.com/a.png", {"screenshot": 40}]});
    let (stale, ()) = tokio::join!(
        engine.show(ApprovalMode::Manual, &focus, &body),
        engine.decide(true, || capture(&focus, 50, &bytes(BLUE))),
    );
    assert_eq!(stale, Err(Fault::Conflict));
    let logged = engine.logged().await;
    let shown = r#"/images send {"images":["pictures.example.com","screenshot"]}"#;
    assert_eq!(logged[0], event("approval_requested", shown, 0));
    assert!(logged.iter().all(|(kind, ..)| kind != "assistant_images"));
    engine.database.drop().await;
}

#[tokio::test]
async fn one_broken_image_shows_none() {
    let engine = Engine::start().await;
    let broken = inline(&STANDARD.encode("not a picture"));
    let body = json!({"images": [inline(RED), broken], "caption": "Two"});
    let fault = engine
        .call(ApprovalMode::Auto, &body)
        .await
        .expect_err("a broken picture");
    assert_eq!(
        engine.logged().await,
        [event("ai_tool", LABEL, 0), event("error", fault.code(), 0),]
    );
    engine.database.drop().await;
}

#[tokio::test]
async fn only_a_running_turn_of_a_visible_chat_shows_images() {
    let mut engine = Engine::start().await;
    let body = json!({"images": [inline(RED)]});
    sqlx::query("UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1")
        .bind(engine.session)
        .execute(&engine.database.pool)
        .await
        .expect("cancel the turn");
    let ended = engine.call(ApprovalMode::Auto, &body).await;
    assert_eq!(ended, Err(Fault::Conflict));
    assert!(engine.logged().await.is_empty());

    // A chat only a channel uses is one from the start, and never the bot's
    // primary chat.
    let channel: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Channel', true) RETURNING id",
    )
    .bind(engine.bot)
    .fetch_one(&engine.database.pool)
    .await
    .expect("add a channel chat");
    engine.begin(channel).await;
    let hidden = engine.call(ApprovalMode::Auto, &body).await;
    assert_eq!(hidden, Err(Fault::Forbidden));
    assert!(engine.logged().await.is_empty());
    engine.database.drop().await;
}

#[tokio::test]
async fn a_manual_approval_names_hosts_but_no_url() {
    let engine = Engine::start().await;
    let body = json!({
        "images": ["https://pictures.example.com/private/a.png?view=mine", inline(RED)],
        "caption": "Two",
    });
    let (denied, ()) = tokio::join!(
        engine.call(ApprovalMode::Manual, &body),
        engine.decide(false, || ()),
    );
    assert_eq!(denied, Err(Fault::Forbidden));
    let logged = engine.logged().await;
    assert_eq!(
        logged[0],
        event(
            "approval_requested",
            r#"/images send {"images":["pictures.example.com","inline"],"caption":"Two"}"#,
            0
        )
    );
    assert!(logged.iter().all(|(kind, ..)| kind != "assistant_images"));
    engine.database.drop().await;
}
