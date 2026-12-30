//! Live screenshots selected by typed opening at `/rpc/media`: only an active
//! device opens the socket of a chat it may see, and it gets the images of
//! that chat's own calls, taken while it is connected and still allowed.

use croffle_engine::viewer::{PROTOCOL, READY};
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::rpc_media_open::Stream as MediaStream;
use croffle_proto::{decode_envelope, encode_media};
use prost::Message as _;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;

use super::*;

const SCREENSHOT: &str = r#"/computer {"type":"screenshot"}"#;
const POLICY: u16 = 1008;
const INVALID: u16 = 1007;
/// Long enough for an image that must not come.
const QUIET: Duration = Duration::from_millis(300);

/// Upgrades `path`, offering the subprotocol if `offer`; a refusal answers
/// its HTTP status.
async fn upgrade(setup: &Setup, path: &str, offer: bool) -> Result<Ws, u16> {
    let mut request = format!("ws://{}{path}", setup.harness.addr())
        .into_client_request()
        .expect("valid client request");
    if offer {
        request
            .headers_mut()
            .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
    }
    match connect_async(request).await {
        Ok((ws, _)) => Ok(ws),
        Err(WsError::Http(response)) => Err(response.status().as_u16()),
        Err(other) => panic!("handshake failed without a response: {other}"),
    }
}

/// A page showing one chat.
pub(super) struct Shots(Ws);

impl Shots {
    /// Connects to `session` with the device key `key`, up to `ready`: every
    /// later image of the chat arrives.
    pub(super) async fn open(setup: &Setup, session: i64, key: &str) -> Self {
        let mut shots = Self::authenticate(setup, session, key).await;
        assert_eq!(shots.bytes().await, READY);
        shots
    }

    /// The next image: the cursor of its call's event, `0` for a computer
    /// or `1` for a browser, and the image itself.
    pub(super) async fn next(&mut self) -> (i64, u8, Vec<u8>) {
        let message = self.bytes().await;
        let (cursor, rest) = message.split_first_chunk().expect("a cursor");
        let (source, image) = rest.split_first().expect("a source");
        (i64::from_be_bytes(*cursor), *source, image.to_vec())
    }

    async fn authenticate(setup: &Setup, session: i64, key: &str) -> Self {
        let mut ws = upgrade(setup, "/rpc/media", true)
            .await
            .expect("upgrade accepted");
        let open = v1::RpcMediaOpen {
            key: key.to_owned(),
            stream: Some(MediaStream::Screenshots(session)),
        };
        let bytes = encode_media(&open).expect("valid media opening");
        ws.send(Message::Binary(bytes.into()))
            .await
            .expect("send authentication");
        Self(ws)
    }

    async fn message(&mut self) -> Message {
        loop {
            match self.0.next().await.expect("open").expect("message") {
                Message::Ping(_) | Message::Pong(_) => {}
                message => return message,
            }
        }
    }

    async fn bytes(&mut self) -> Vec<u8> {
        let message = tokio::time::timeout(WAIT, self.message())
            .await
            .expect("message arrives in time");
        match message {
            Message::Binary(bytes) => bytes.into(),
            other => panic!("expected bytes, got {other:?}"),
        }
    }

    /// Expects an `Error` envelope with `code`, then a close frame.
    async fn refused(mut self, code: &str, close: u16) {
        let envelope = decode_envelope(&self.bytes().await).expect("valid envelope");
        assert_eq!(
            envelope.payload,
            Some(Payload::Error(v1::Error {
                code: code.to_owned()
            }))
        );
        self.closed(close).await;
    }

    /// Expects a close frame and nothing before it.
    async fn closed(mut self, code: u16) {
        let message = tokio::time::timeout(WAIT, self.message())
            .await
            .expect("close arrives in time");
        match message {
            Message::Close(Some(frame)) => assert_eq!(u16::from(frame.code), code),
            other => panic!("expected a close, got {other:?}"),
        }
    }
}

/// An image that differs for every `width`.
fn picture(width: u8) -> Vec<u8> {
    let mut png = png();
    // The last byte of the width in `IHDR`.
    png[19] = width;
    png
}

/// Has the AI take `image` in the turn `(bot, session, turn)`; answers the
/// cursor of its call.
async fn shoot(setup: &mut Setup, chat: (i64, i64, i64), image: Vec<u8>) -> i64 {
    let (bot, session, turn) = chat;
    let task = setup.spawn_in(bot, session, turn, SCREENSHOT);
    let (id, ..) = setup.link.task().await;
    setup.link.answer_with(id, "{}", false, image).await;
    let answer = finished(task).await.expect("screenshot");
    let called = sqlx::query_scalar(
        "SELECT max(cursor) FROM croffle.events WHERE session_id = $1 AND kind = 'ai_tool'",
    )
    .bind(session)
    .fetch_one(setup.pool())
    .await
    .expect("read the call");
    offers(&answer, "{}", called);
    called
}

#[tokio::test]
async fn only_an_active_device_opens_a_chat_it_may_see() {
    let setup = Setup::start_in(ApprovalMode::Auto).await;
    let (session, key) = (setup.session, setup.device.key.as_str());
    let hidden: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only) \
         VALUES ($1, false, true) RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("add a channel's chat");

    assert_eq!(upgrade(&setup, "/rpc/media", false).await.err(), Some(400));
    for session in [0, -1] {
        let mut ws = upgrade(&setup, "/rpc/media", true)
            .await
            .expect("upgrade accepted");
        let open = v1::RpcMediaOpen {
            key: key.to_owned(),
            stream: Some(MediaStream::Screenshots(session)),
        };
        ws.send(Message::Binary(open.encode_to_vec().into()))
            .await
            .expect("send invalid target");
        Shots(ws).refused("invalid", INVALID).await;
    }

    let unknown = "0".repeat(64);
    for (session, key, code, close) in [
        (session, unknown.as_str(), "unauthorized", POLICY),
        (session, setup.node.key.as_str(), "forbidden", POLICY),
        (hidden + 1000, key, "invalid", INVALID),
        (hidden, key, "invalid", INVALID),
    ] {
        Shots::authenticate(&setup, session, key)
            .await
            .refused(code, close)
            .await;
    }

    // Nothing is taken from the page once it is connected.
    let mut shots = Shots::open(&setup, session, key).await;
    shots
        .0
        .send(Message::Binary(READY.into()))
        .await
        .expect("send");
    shots.closed(INVALID).await;
    setup.harness.finish().await;
}

/// An image a page must not get would come before the one it expects.
#[tokio::test]
async fn an_image_reaches_the_pages_of_its_own_chat_from_then_on() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    let first = (setup.bot, setup.session, setup.turn);
    let second = setup.chat_of("second").await;
    let mut page = Shots::open(&setup, first.1, &setup.device.key).await;
    let mut other = Shots::open(&setup, first.1, &setup.other.key).await;
    let mut elsewhere = Shots::open(&setup, second.1, &setup.device.key).await;

    let early = shoot(&mut setup, first, picture(2)).await;
    assert_eq!(page.next().await, (early, 0, picture(2)));
    assert_eq!(other.next().await, (early, 0, picture(2)));

    let theirs = shoot(&mut setup, second, picture(3)).await;
    assert_eq!(elsewhere.next().await, (theirs, 0, picture(3)));

    // A page that comes later gets no earlier image.
    let mut late = Shots::open(&setup, first.1, &setup.device.key).await;
    let latest = shoot(&mut setup, first, picture(4)).await;
    for shots in [&mut page, &mut other, &mut late] {
        assert_eq!(shots.next().await, (latest, 0, picture(4)));
    }
    setup.harness.finish().await;
}

#[tokio::test]
async fn access_is_checked_again_for_every_image() {
    let mut setup = Setup::start_in(ApprovalMode::Auto).await;
    // Only a chat that is not a bot's first can be a channel's.
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id",
    )
    .bind(setup.bot)
    .fetch_one(setup.pool())
    .await
    .expect("add chat");
    let started = v1::Event {
        kind: "ai_started".to_owned(),
        bot_id: setup.bot,
        session_id: session,
        ..v1::Event::default()
    };
    let turn = setup
        .events
        .append(setup.device.id, started)
        .await
        .expect("start turn")
        .cursor;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, \
         lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(session)
    .bind(turn)
    .execute(setup.pool())
    .await
    .expect("lease session");
    let chat = (setup.bot, session, turn);
    let mut page = Shots::open(&setup, chat.1, &setup.device.key).await;
    let revoked = Shots::open(&setup, chat.1, &setup.other.key).await;

    Auth::new(setup.pool().clone())
        .revoke(setup.other.id)
        .await
        .expect("revoke");
    let cursor = shoot(&mut setup, chat, picture(2)).await;
    assert_eq!(page.next().await, (cursor, 0, picture(2)));
    revoked.closed(POLICY).await;

    sqlx::query("UPDATE croffle.sessions SET channel_only = true WHERE id = $1")
        .bind(chat.1)
        .execute(setup.pool())
        .await
        .expect("hide the chat");
    shoot(&mut setup, chat, picture(3)).await;
    let leaked = tokio::time::timeout(QUIET, page.message()).await;
    assert!(leaked.is_err(), "a hidden chat's image: {leaked:?}");
    setup.harness.finish().await;
}
