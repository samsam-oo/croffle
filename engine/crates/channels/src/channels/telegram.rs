//! Telegram Bot API adapter for one linked chat: long polling with
//! `getUpdates`, plus `sendMessage` and `setMessageReaction`. No webhook.
//!
//! The bot token is part of every request path, so request URLs and
//! transport errors are never formatted or logged here. Updates from other
//! chats, bots, inline bots, and non-text messages are skipped, but still
//! advance the stored offset.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{Adapter, Command, Incoming, Sink};
use crate::{Fault, outbound};

const API: &str = "https://api.telegram.org";
const TOKEN_VAR: &str = "CROFFLE_TELEGRAM_TOKEN";
const ROOM_VAR: &str = "CROFFLE_TELEGRAM_ROOM";
/// Seconds Telegram holds an empty `getUpdates` request open.
const POLL_SECONDS: u64 = 30;
/// Deadline for one long poll, including a stalled peer.
const POLL_TIMEOUT: Duration = Duration::from_secs(POLL_SECONDS + 10);
const SEND_TIMEOUT: Duration = Duration::from_secs(15);
/// Updates per poll, reduced when the response exceeds the polling cap.
const BATCH: u64 = 20;
/// Room for one update's text, entities, replied-to message and quote.
const POLL_BODY_BYTES: usize = 4 * 1024 * 1024;
/// Telegram's message length limit, in UTF-16 code units.
const MAX_TEXT: usize = 4096;
const MAX_TOKEN: usize = 128;
const MAX_EMOJI_BYTES: usize = 32;

/// The configured bot and its one linked chat.
pub struct Telegram {
    client: reqwest::Client,
    base: String,
    token: Zeroizing<String>,
    chat: i64,
    room: String,
}

/// Reads `CROFFLE_TELEGRAM_TOKEN` and `CROFFLE_TELEGRAM_ROOM` through
/// `lookup`. An unset or empty room falls back to `stored`, the saved room.
/// An unset or empty token disables Telegram whatever room is saved; a room
/// variable without a token, a token without any room, or an invalid value
/// is [`Fault::Invalid`].
pub fn configured(
    client: reqwest::Client,
    lookup: impl Fn(&str) -> Option<OsString>,
    stored: Option<&str>,
) -> Result<Option<Arc<dyn Adapter>>, Fault> {
    let adapter = settings(lookup, stored)?
        .map(|(token, chat)| Arc::new(Telegram::new(client, API, token, chat)) as Arc<dyn Adapter>);
    Ok(adapter)
}

fn settings(
    lookup: impl Fn(&str) -> Option<OsString>,
    stored: Option<&str>,
) -> Result<Option<(Zeroizing<String>, i64)>, Fault> {
    let read = |name| {
        lookup(name)
            .filter(|value| !value.is_empty())
            .map(|value| {
                value
                    .into_string()
                    .map(Zeroizing::new)
                    .map_err(|_| Fault::Invalid)
            })
            .transpose()
    };
    let room = read(ROOM_VAR)?;
    let Some(token) = read(TOKEN_VAR)? else {
        return if room.is_none() {
            Ok(None)
        } else {
            Err(Fault::Invalid)
        };
    };
    let room = room.as_deref().map(String::as_str).or(stored);
    match room {
        Some(room) if valid_token(&token) => Ok(Some((token, chat_id(room)?))),
        _ => Err(Fault::Invalid),
    }
}

/// `<bot id>:<secret>`, restricted to the characters BotFather issues so the
/// token cannot alter the request path.
fn valid_token(token: &str) -> bool {
    token.len() <= MAX_TOKEN
        && token.split_once(':').is_some_and(|(bot, secret)| {
            !bot.is_empty()
                && bot.bytes().all(|byte| byte.is_ascii_digit())
                && !secret.is_empty()
                && secret
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        })
}

/// A non-zero chat id in canonical decimal form (groups are negative).
fn chat_id(room: &str) -> Result<i64, Fault> {
    room.parse::<i64>()
        .ok()
        .filter(|chat| *chat != 0 && chat.to_string() == room)
        .ok_or(Fault::Invalid)
}

/// A positive message id in canonical decimal form.
fn message_id(message: &str) -> Result<i64, Fault> {
    message
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0 && id.to_string() == message)
        .ok_or(Fault::Invalid)
}

fn text_fits(text: &str) -> bool {
    !text.trim().is_empty() && text.encode_utf16().count() <= MAX_TEXT
}

/// One emoji (Telegram accepts only its fixed reaction set and rejects the
/// rest); ASCII, whitespace, and control characters are refused locally.
fn valid_emoji(emoji: &str) -> bool {
    !emoji.is_empty()
        && emoji.len() <= MAX_EMOJI_BYTES
        && emoji
            .chars()
            .all(|c| !c.is_ascii() && !c.is_whitespace() && !c.is_control())
}

impl Telegram {
    fn new(client: reqwest::Client, base: &str, token: Zeroizing<String>, chat: i64) -> Self {
        Self {
            client,
            base: base.to_owned(),
            token,
            chat,
            room: chat.to_string(),
        }
    }

    /// Calls a Bot API method with a JSON body and returns its `result`.
    /// Anything but `{"ok": true, "result": ...}` is a failure.
    async fn call(
        &self,
        method: &str,
        body: &Value,
        timeout: Duration,
        max: usize,
    ) -> Result<Value, outbound::JsonError> {
        let url = Zeroizing::new(format!("{}/bot{}/{method}", self.base, self.token.as_str()));
        let request = self.client.post(url.as_str()).json(body).timeout(timeout);
        let mut reply = outbound::json_bounded(request, max).await?;
        if reply.get("ok") != Some(&Value::Bool(true)) {
            return Err(Fault::Unavailable.into());
        }
        reply
            .get_mut("result")
            .map(Value::take)
            .ok_or_else(|| Fault::Unavailable.into())
    }

    /// The message an update carries for the sink, or `None` when it is
    /// skipped: other chat, no human sender, sent via a bot, not text, or
    /// out of bounds.
    fn incoming(update: &Value, chat: i64) -> Option<Incoming> {
        let message = update.get("message")?;
        if message.pointer("/chat/id")?.as_i64()? != chat
            || message.pointer("/from/is_bot")?.as_bool()?
            || message.get("via_bot").is_some()
        {
            return None;
        }
        let id = message.get("message_id")?.as_i64().filter(|id| *id > 0)?;
        let text = message
            .get("text")?
            .as_str()
            .filter(|text| text_fits(text))?;
        Some(Incoming {
            id: id.to_string(),
            text: text.to_owned(),
        })
    }
}

#[async_trait::async_trait]
impl Adapter for Telegram {
    fn platform(&self) -> &'static str {
        "telegram"
    }

    fn room(&self) -> &str {
        &self.room
    }

    fn relink(&self, room: &str) -> Result<Arc<dyn Adapter>, Fault> {
        let chat = chat_id(room)?;
        Ok(Arc::new(Self::new(
            self.client.clone(),
            &self.base,
            self.token.clone(),
            chat,
        )))
    }
    /// Long polls from the sink's stored offset until a request, response,
    /// or the sink fails. Every update, skipped or not, is passed to the
    /// sink with the offset after it; only then does polling move past it.
    async fn receive(&self, sink: &dyn Sink) -> Result<(), Fault> {
        let mut offset = match sink.cursor().await? {
            Some(cursor) => Some(
                cursor
                    .parse::<i64>()
                    .ok()
                    .filter(|offset| *offset >= 0)
                    .ok_or(Fault::Invalid)?,
            ),
            None => None,
        };
        let mut limit = BATCH;
        loop {
            let mut body = json!({
                "timeout": POLL_SECONDS,
                "limit": limit,
                "allowed_updates": ["message"],
            });
            if let Some(offset) = offset {
                body["offset"] = offset.into();
            }
            let updates = match self
                .call("getUpdates", &body, POLL_TIMEOUT, POLL_BODY_BYTES)
                .await
            {
                Ok(updates) => {
                    limit = BATCH;
                    updates
                }
                Err(outbound::JsonError::TooLarge) if limit > 1 => {
                    limit = (limit / 2).max(1);
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            for update in updates.as_array().ok_or(Fault::Unavailable)? {
                let id = update
                    .get("update_id")
                    .and_then(Value::as_i64)
                    .filter(|id| *id >= 0)
                    .ok_or(Fault::Unavailable)?;
                if offset.is_some_and(|offset| id < offset) {
                    continue;
                }
                let next = id.checked_add(1).ok_or(Fault::Unavailable)?;
                let room = sink.room(&self.room).await?;
                let message = match room.as_deref() {
                    Some(room) => Self::incoming(update, chat_id(room)?),
                    None => None,
                };
                sink.accept_in(room.as_deref(), message, Some(&next.to_string()))
                    .await?;
                offset = Some(next);
            }
        }
    }

    /// Sends plain text without link previews, or sets one emoji reaction,
    /// in the linked chat only.
    async fn send(&self, command: Command<'_>) -> Result<(), Fault> {
        let (method, body) = match command {
            Command::Say(text) => {
                if !text_fits(text) {
                    return Err(Fault::Invalid);
                }
                let body = json!({
                    "chat_id": self.chat,
                    "text": text,
                    "link_preview_options": {"is_disabled": true},
                });
                ("sendMessage", body)
            }
            Command::React { message, emoji } => {
                let message = message_id(message)?;
                if !valid_emoji(emoji) {
                    return Err(Fault::Invalid);
                }
                let body = json!({
                    "chat_id": self.chat,
                    "message_id": message,
                    "reaction": [{"type": "emoji", "emoji": emoji}],
                });
                ("setMessageReaction", body)
            }
        };
        self.call(method, &body, SEND_TIMEOUT, outbound::MAX_BODY_BYTES)
            .await
            .map(drop)
            .map_err(Fault::from)
    }
}

#[cfg(test)]
mod tests {
    mod reload;

    use std::collections::VecDeque;
    use std::sync::Mutex;

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{StatusCode, Uri, header};
    use tokio::net::TcpListener;

    use super::*;
    use crate::ingress::IngressPolicy;

    const TOKEN: &str = "12345:test-token";
    const CHAT: i64 = -100_123;

    type Reply = (StatusCode, Value);

    #[derive(Default)]
    struct Mock {
        replies: Mutex<VecDeque<Reply>>,
        requests: Mutex<Vec<(String, Value)>>,
    }

    impl Mock {
        fn queue(&self, replies: impl IntoIterator<Item = Reply>) {
            self.replies.lock().expect("replies").extend(replies);
        }

        fn requests(&self) -> Vec<(String, Value)> {
            self.requests.lock().expect("requests").clone()
        }
    }

    async fn record(
        State(mock): State<Arc<Mock>>,
        uri: Uri,
        body: Bytes,
    ) -> (StatusCode, [(header::HeaderName, &'static str); 1], String) {
        let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
        mock.requests
            .lock()
            .expect("requests")
            .push((uri.path().to_owned(), body));
        let (status, reply) = mock
            .replies
            .lock()
            .expect("replies")
            .pop_front()
            .unwrap_or((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"ok": false, "error_code": 500}),
            ));
        (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            reply.to_string(),
        )
    }

    /// A loopback Bot API double that answers queued replies in order and
    /// fails once they run out.
    async fn bot() -> (Telegram, Arc<Mock>) {
        let mock = Arc::new(Mock::default());
        let app = Router::new().fallback(record).with_state(Arc::clone(&mock));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let base = format!("http://{}", listener.local_addr().expect("local address"));
        tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let client = outbound::client().expect("outbound client");
        let telegram = Telegram::new(client, &base, Zeroizing::new(TOKEN.to_owned()), CHAT);
        (telegram, mock)
    }

    type Accepted = (Option<(String, String)>, Option<String>);

    #[derive(Default)]
    struct Recorder {
        cursor: Mutex<Option<String>>,
        accepted: Mutex<Vec<Accepted>>,
        fail: bool,
    }

    impl Recorder {
        fn at(cursor: &str) -> Self {
            Self {
                cursor: Mutex::new(Some(cursor.to_owned())),
                ..Self::default()
            }
        }

        fn accepted(&self) -> Vec<Accepted> {
            self.accepted.lock().expect("accepted").clone()
        }

        fn stored(&self) -> Option<String> {
            self.cursor.lock().expect("cursor").clone()
        }
    }

    #[async_trait::async_trait]
    impl Sink for Recorder {
        async fn cursor(&self) -> Result<Option<String>, Fault> {
            Ok(self.stored())
        }

        async fn accept(&self, message: Option<Incoming>, next: Option<&str>) -> Result<(), Fault> {
            if self.fail {
                return Err(Fault::Unavailable);
            }
            self.accepted
                .lock()
                .expect("accepted")
                .push((message.map(|m| (m.id, m.text)), next.map(str::to_owned)));
            if let Some(next) = next {
                *self.cursor.lock().expect("cursor") = Some(next.to_owned());
            }
            Ok(())
        }
    }

    async fn receive(telegram: &Telegram, sink: &Recorder) -> Result<(), Fault> {
        tokio::time::timeout(Duration::from_secs(10), telegram.receive(sink))
            .await
            .expect("receive ends when the mock runs out of replies")
    }

    fn ok(result: Value) -> Reply {
        (StatusCode::OK, json!({"ok": true, "result": result}))
    }

    fn message(update: i64, chat: i64, id: i64, text: &str) -> Value {
        json!({"update_id": update, "message": {
            "message_id": id,
            "chat": {"id": chat, "type": "supergroup"},
            "from": {"id": 7, "is_bot": false, "first_name": "Member"},
            "text": text,
        }})
    }

    fn path(method: &str) -> String {
        format!("/bot{TOKEN}/{method}")
    }

    fn skipped(next: &str) -> Accepted {
        (None, Some(next.to_owned()))
    }

    #[tokio::test]
    async fn long_poll_resumes_from_the_cursor_and_passes_only_room_text() {
        let (telegram, mock) = bot().await;
        let mut from_bot = message(43, CHAT, 12, "bot echo");
        from_bot["message"]["from"]["is_bot"] = true.into();
        let mut via_bot = message(45, CHAT, 14, "inline result");
        via_bot["message"]["via_bot"] = json!({"id": 9, "is_bot": true});
        let mut photo = message(44, CHAT, 13, "");
        photo["message"]
            .as_object_mut()
            .expect("message")
            .remove("text");
        let long = "x".repeat(MAX_TEXT + 1);
        mock.queue([
            ok(json!([
                message(40, CHAT, 9, "already stored"),
                message(41, CHAT, 10, "hello"),
                message(42, 555, 11, "other chat"),
                from_bot,
                photo,
                via_bot,
                {"update_id": 46, "edited_message": {"message_id": 10}},
                message(47, CHAT, 15, &long),
            ])),
            ok(json!([message(48, CHAT, 16, "second")])),
            (
                StatusCode::UNAUTHORIZED,
                json!({"ok": false, "error_code": 401}),
            ),
        ]);
        let sink = Recorder::at("41");

        assert!(receive(&telegram, &sink).await.is_err());

        assert_eq!(
            sink.accepted(),
            [
                (Some(("10".into(), "hello".into())), Some("42".into())),
                skipped("43"),
                skipped("44"),
                skipped("45"),
                skipped("46"),
                skipped("47"),
                skipped("48"),
                (Some(("16".into(), "second".into())), Some("49".into())),
            ]
        );
        let offsets: Vec<_> = mock
            .requests()
            .into_iter()
            .map(|(path_seen, body)| {
                assert_eq!(path_seen, path("getUpdates"));
                assert_eq!(body["timeout"], POLL_SECONDS);
                assert_eq!(body["limit"], BATCH);
                assert_eq!(body["allowed_updates"], json!(["message"]));
                body["offset"].clone()
            })
            .collect();
        assert_eq!(offsets, [json!(41), json!(48), json!(49)]);
    }

    #[tokio::test]
    async fn oversized_batches_do_not_prevent_cursor_progress() {
        let (telegram, mock) = bot().await;
        let text = "x".repeat(MAX_TEXT);
        let entities: Vec<_> = (0..100)
            .map(|offset| {
                json!({
                    "type": "text_link", "offset": offset, "length": 1,
                    "url": format!("https://example.com/{}", "x".repeat(1024)),
                })
            })
            .collect();
        let updates: Vec<_> = (41..41 + BATCH as i64)
            .map(|id| {
                let mut update = message(id, CHAT, id, &text);
                update["message"]["entities"] = json!(entities);
                update["message"]["reply_to_message"] = json!({
                    "message_id": 1, "chat": {"id": CHAT, "type": "supergroup"},
                    "from": {"id": 7, "is_bot": false, "first_name": "Member"},
                    "date": 1, "text": text, "entities": entities,
                });
                update["message"]["date"] = json!(2);
                update
            })
            .collect();
        let oversized = ok(json!(updates));
        assert!(oversized.1.to_string().len() > POLL_BODY_BYTES);
        mock.queue([oversized, ok(json!([message(41, CHAT, 41, "first")]))]);
        let sink = Recorder::at("41");

        assert!(receive(&telegram, &sink).await.is_err());

        assert_eq!(sink.stored().as_deref(), Some("42"));
        assert_eq!(
            sink.accepted(),
            [(Some(("41".into(), "first".into())), Some("42".into()))]
        );
        let requests = mock.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].1["limit"], BATCH);
        assert_eq!(requests[1].1["limit"], BATCH / 2);
        assert_eq!(requests[1].1["offset"], 41);
        assert_eq!(requests[2].1["limit"], BATCH);
        assert_eq!(requests[2].1["offset"], 42);
    }

    #[tokio::test]
    async fn first_poll_without_cursor_sends_no_offset() {
        let (telegram, mock) = bot().await;
        mock.queue([ok(json!([message(5, CHAT, 1, "first")]))]);
        let sink = Recorder::default();

        assert!(receive(&telegram, &sink).await.is_err());

        assert_eq!(
            sink.accepted(),
            [(Some(("1".into(), "first".into())), Some("6".into()))]
        );
        let requests = mock.requests();
        assert!(requests[0].1.get("offset").is_none());
        assert_eq!(requests[1].1["offset"], 6);
    }

    #[tokio::test]
    async fn provider_rejections_and_malformed_updates_stop_without_advancing() {
        let (telegram, mock) = bot().await;
        let sink = Recorder::at("7");
        for reply in [
            (StatusCode::OK, json!({"ok": false, "error_code": 409})),
            (
                StatusCode::CONFLICT,
                json!({"ok": false, "error_code": 409}),
            ),
            ok(json!({"not": "a list"})),
            ok(json!([{"message": {"message_id": 1}}])),
            ok(json!([{"update_id": -1}])),
        ] {
            mock.queue([reply]);
            assert!(receive(&telegram, &sink).await.is_err());
        }
        assert!(sink.accepted().is_empty());
        assert_eq!(sink.stored().as_deref(), Some("7"));

        let corrupt = Recorder::at("not-a-number");
        assert_eq!(receive(&telegram, &corrupt).await, Err(Fault::Invalid));
        assert_eq!(mock.requests().len(), 5);
    }

    #[tokio::test]
    async fn sink_failure_replays_the_update_on_the_next_session() {
        let (telegram, mock) = bot().await;
        let failing = Recorder {
            fail: true,
            ..Recorder::at("3")
        };
        mock.queue([ok(json!([message(3, CHAT, 30, "kept")]))]);
        assert_eq!(receive(&telegram, &failing).await, Err(Fault::Unavailable));
        assert_eq!(mock.requests().len(), 1);

        let sink = Recorder::at("3");
        mock.queue([ok(json!([message(3, CHAT, 30, "kept")]))]);
        assert!(receive(&telegram, &sink).await.is_err());
        assert_eq!(
            sink.accepted(),
            [(Some(("30".into(), "kept".into())), Some("4".into()))]
        );
        let offsets: Vec<_> = mock
            .requests()
            .iter()
            .map(|r| r.1["offset"].clone())
            .collect();
        assert_eq!(offsets, [json!(3), json!(3), json!(4)]);
    }

    #[tokio::test]
    async fn commands_reach_only_the_linked_chat_as_plain_text() {
        let (telegram, mock) = bot().await;
        mock.queue([ok(json!({"message_id": 99})), ok(json!(true))]);

        telegram
            .send(Command::Say("hi <b>there</b>"))
            .await
            .expect("say");
        telegram
            .send(Command::React {
                message: "15",
                emoji: "👍",
            })
            .await
            .expect("react");

        assert_eq!(
            mock.requests(),
            [
                (
                    path("sendMessage"),
                    json!({
                        "chat_id": CHAT,
                        "text": "hi <b>there</b>",
                        "link_preview_options": {"is_disabled": true},
                    })
                ),
                (
                    path("setMessageReaction"),
                    json!({
                        "chat_id": CHAT,
                        "message_id": 15,
                        "reaction": [{"type": "emoji", "emoji": "👍"}],
                    })
                ),
            ]
        );
    }

    #[tokio::test]
    async fn invalid_or_rejected_commands_fail() {
        let (telegram, mock) = bot().await;
        let long = "x".repeat(MAX_TEXT + 1);
        let many = "👍".repeat(9);
        for text in ["", " \n", long.as_str()] {
            assert_eq!(telegram.send(Command::Say(text)).await, Err(Fault::Invalid));
        }
        for (message, emoji) in [
            ("0", "👍"),
            ("-4", "👍"),
            ("+4", "👍"),
            ("04", "👍"),
            ("4x", "👍"),
            ("4", ""),
            ("4", ":+1:"),
            ("4", "👍 👍"),
            ("4", many.as_str()),
        ] {
            let command = Command::React { message, emoji };
            assert_eq!(
                telegram.send(command).await,
                Err(Fault::Invalid),
                "{message} {emoji}"
            );
        }
        assert!(mock.requests().is_empty());

        mock.queue([
            (
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error_code": 400}),
            ),
            (StatusCode::OK, json!({"ok": false})),
        ]);
        assert!(telegram.send(Command::Say("hello")).await.is_err());
        let react = Command::React {
            message: "4",
            emoji: "👍",
        };
        assert!(telegram.send(react).await.is_err());
    }

    #[test]
    fn settings_require_both_valid_values_or_neither() {
        let read_stored = |token: Option<&str>, room: Option<&str>, stored: Option<&str>| {
            settings(
                |name| match name {
                    TOKEN_VAR => token.map(OsString::from),
                    ROOM_VAR => room.map(OsString::from),
                    _ => None,
                },
                stored,
            )
            .map(|found| found.map(|(token, chat)| (token.as_str().to_owned(), chat)))
        };
        let read = |token: Option<&str>, room: Option<&str>| read_stored(token, room, None);
        assert_eq!(read(None, None), Ok(None));
        assert_eq!(read(Some(""), Some("")), Ok(None));
        assert_eq!(read_stored(None, None, Some("42")), Ok(None));
        assert_eq!(
            read_stored(Some(TOKEN), None, Some("42")),
            Ok(Some((TOKEN.to_owned(), 42)))
        );
        assert_eq!(
            read_stored(Some(TOKEN), Some("7"), Some("42")),
            Ok(Some((TOKEN.to_owned(), 7)))
        );
        assert_eq!(
            read_stored(Some(TOKEN), None, Some("042")),
            Err(Fault::Invalid)
        );
        assert_eq!(
            read_stored(None, Some("7"), Some("42")),
            Err(Fault::Invalid)
        );
        assert_eq!(
            read(Some(TOKEN), Some("-100123")),
            Ok(Some((TOKEN.to_owned(), CHAT)))
        );
        assert_eq!(
            read(Some(TOKEN), Some("42")),
            Ok(Some((TOKEN.to_owned(), 42)))
        );
        for (token, room) in [
            (Some(TOKEN), None),
            (None, Some("42")),
            (Some(TOKEN), Some("")),
            (Some("12345"), Some("42")),
            (Some(":secret"), Some("42")),
            (Some("12a:secret"), Some("42")),
            (Some("12345:"), Some("42")),
            (Some("12345:a/../b"), Some("42")),
            (Some("12345:a?b"), Some("42")),
            (Some(TOKEN), Some("0")),
            (Some(TOKEN), Some("+42")),
            (Some(TOKEN), Some("042")),
            (Some(TOKEN), Some("@channel")),
        ] {
            assert_eq!(read(token, room), Err(Fault::Invalid), "{token:?} {room:?}");
        }
        let long = format!("1:{}", "a".repeat(MAX_TOKEN));
        assert_eq!(read(Some(&long), Some("42")), Err(Fault::Invalid));
    }
}
