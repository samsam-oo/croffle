//! Outbound operations on a managed channel connection ([`super::registry`]).
//!
//! [`deliver`] is the only way to a provider: for the operations an AI turn
//! asks for ([`crate::ai::tools`]), which checks the bot's grant and any
//! approval first, and for the fixed answers and status marks of a
//! conversation. It refuses a malformed operation, a room the connection
//! does not allow, and credential-shaped text, and rechecks that the
//! connection is still enabled with the caller's policy, credentials and
//! active sponsor before its secrets are read. Cosmetic name edits do not
//! invalidate a prepared reply. Nothing is ever resent: an
//! `Unavailable` answer may follow a message the provider did post.
//!
//! `typing`, `stop_typing`, and the drafts serve a running answer only: the
//! agent's commands do not offer them. Neither do they offer
//! [`NewThread`], which opens the Discord thread of an automatic answer once
//! there is one.

use std::sync::Arc;

use crate::db::PgPool;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::OnceCell;

use super::policy::Incoming;
use super::registry::{self, Connection};
use super::{discord, slack, webhook};
use crate::{Fault, guard, json, risk};

/// Longest message ID, thread ID, room ID, or emoji, in bytes.
const MAX_ID_BYTES: usize = 128;

/// One operation; omitted fields are empty. Which ones it takes depends on
/// `op`, see [`Operation::validate`]. It holds message text, so it has no
/// `Debug`.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Operation {
    pub op: String,
    pub connection_id: Option<String>,
    /// The room, always the parent of `thread`.
    pub channel: String,
    pub message: String,
    /// A `reply` whose thread is its own `message` starts that thread.
    pub thread: Option<String>,
    pub text: String,
    pub emoji: String,
    /// The JSON body of an outgoing webhook.
    pub payload: Option<Value>,
    /// `channel` is the direct message being answered. Only the engine sets
    /// this, from the accepted message: a Discord ID does not tell a direct
    /// message from a room, and an agent's operation never reaches one.
    #[serde(skip)]
    pub dm: bool,
    /// The Discord thread of `message` that this `reply` goes to was opened
    /// as [`NewThread`], so it is not started again. Only the engine
    /// sets this.
    #[serde(skip)]
    pub prepared: bool,
    /// The place is that of the message being answered. Only then may files
    /// be read from a private thread. Only the engine sets this.
    #[serde(skip)]
    pub bound: bool,
}

impl Operation {
    /// Whether the operation has exactly the fields `provider` needs for it:
    /// `payload` alone for an outgoing webhook's `send`; else a `channel`
    /// and for `send` a `text`, for `reply` a `message` and `text`, for
    /// `react` and `unreact` a `message` and `emoji`, and for `typing`
    /// nothing more. `thread` is optional in a chat, except that Slack's
    /// `typing` and `stop_typing` need it. Slack's `draft` takes nothing
    /// more; `finish_draft` and `discard_draft` name the draft as `message`,
    /// the first with the final `text`. Only a Discord `reply` in the thread
    /// of its own message can be `prepared`. The providers check their own ID
    /// and emoji formats and text length.
    pub fn validate(&self, provider: &str) -> Result<(), Fault> {
        let (message, text, emoji) = match (provider, self.op.as_str()) {
            ("outgoing", "send") => {
                let bare = self.channel.is_empty()
                    && self.message.is_empty()
                    && self.thread.is_none()
                    && self.text.is_empty()
                    && self.emoji.is_empty();
                return (bare && self.payload.is_some())
                    .then_some(())
                    .ok_or(Fault::Invalid);
            }
            ("discord" | "slack", "send") => (false, true, false),
            ("discord" | "slack", "reply") => (true, true, false),
            ("discord" | "slack", "react" | "unreact") => (true, false, true),
            ("discord", "typing") | ("slack", "draft") => (false, false, false),
            ("slack", "typing" | "stop_typing") if self.thread.is_some() => (false, false, false),
            ("slack", "finish_draft") => (true, true, false),
            ("slack", "discard_draft") => (true, false, false),
            _ => return Err(Fault::Invalid),
        };
        let valid = id(&self.channel)
            && self.thread.as_deref().is_none_or(id)
            && self.message.is_empty() != message
            && (!message || id(&self.message))
            && self.text.trim().is_empty() != text
            && !self.text.contains('\0')
            && self.emoji.is_empty() != emoji
            && self.emoji.len() <= MAX_ID_BYTES
            && !self.emoji.contains(char::is_control)
            && self.payload.is_none()
            && (!self.prepared
                || (provider == "discord"
                    && self.op == "reply"
                    && !self.dm
                    && self.thread.as_ref() == Some(&self.message)));
        valid.then_some(()).ok_or(Fault::Invalid)
    }

    /// Whether the operation needs approval before it runs: any payload, and
    /// text or an argument that may carry a secret.
    pub fn requires_approval(&self) -> bool {
        self.payload.is_some()
            || [&self.text, &self.message, &self.emoji]
                .into_iter()
                .chain(&self.thread)
                .any(|field| risk::text_sensitive(field))
    }
}

/// A provider ID that cannot leave its place in a URL or a JSON field.
fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_BYTES
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// Whether `c` reaches `op`'s room: one it allows or, with direct messages
/// on, the direct message an answer goes to. The providers check that the
/// room really is what `op` calls it.
fn reaches(c: &Connection, op: &Operation) -> bool {
    if op.dm {
        return op.op != "send" && c.config.rules.dm;
    }
    c.config.provider == "outgoing" || c.config.allows_room(&op.channel)
}

/// Runs `op` on `c`, as it was when the caller chose it, and answers the
/// provider's message ID for `send`, `reply`, `draft`, and `finish_draft`,
/// else a fixed text.
/// `Invalid` for a malformed operation or credential-shaped text,
/// `Forbidden` for a room `c` does not reach, and whatever
/// [`registry::current`] and the provider answer.
pub async fn deliver(pool: &PgPool, c: &Connection, op: &Operation) -> Result<String, Fault> {
    let provider = c.config.provider.as_str();
    op.validate(provider)?;
    if !reaches(c, op) {
        return Err(Fault::Forbidden);
    }
    guard::check(&op.text)?;
    op.payload.as_ref().map_or(Ok(()), json::guarded)?;
    registry::current(pool, c).await?;
    let secrets = registry::secrets(pool, c)?;
    match provider {
        "discord" => discord::execute(c, &secrets, op).await,
        "slack" => slack::execute(c, &secrets, op).await,
        "outgoing" => webhook::execute(c, &secrets, op).await,
        _ => Err(Fault::Invalid),
    }
}

/// The Discord thread of its own that an answer goes to. It is opened only once
/// something is posted there, so that an answer that never comes leaves none.
pub struct NewThread {
    room: String,
    message: String,
    /// What the message says, which names the thread.
    text: String,
    open: OnceCell<()>,
}

impl NewThread {
    /// The one that the answer to `m` in `thread` opens. `None` on other
    /// platforms, in direct messages, in existing threads, and in the room.
    pub fn of(c: &Connection, m: &Incoming, thread: Option<&str>) -> Option<Arc<Self>> {
        let new = c.config.provider == "discord"
            && !m.dm
            && m.thread.is_none()
            && thread == Some(m.id.as_str());
        new.then(|| {
            Arc::new(Self {
                room: m.room.clone(),
                message: m.id.clone(),
                text: m.text.clone(),
                open: OnceCell::new(),
            })
        })
    }

    /// Opens the thread, unless it did, or finds it if another answer already
    /// did. After an error nothing may be posted; fails as [`deliver`] does.
    pub async fn open(&self, pool: &PgPool, c: &Connection) -> Result<(), Fault> {
        self.open
            .get_or_try_init(async || {
                if !c.config.allows_room(&self.room) {
                    return Err(Fault::Forbidden);
                }
                registry::current(pool, c).await?;
                let secrets = registry::secrets(pool, c)?;
                discord::prepare(c, &secrets, &self.room, &self.message, &self.text).await
            })
            .await
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{Method, StatusCode, Uri};
    use serde_json::json;
    use tokio::net::TcpListener;
    use url::Url;

    use super::*;
    use crate::channels::registry::Secrets;
    use crate::ingress::IngressPolicy;
    use croffle_engine_core::testing::Database;

    /// Whether the answer to `m` in `thread` opened a thread of its own.
    async fn prepare_thread(
        pool: &PgPool,
        c: &Connection,
        m: &Incoming,
        thread: Option<&str>,
    ) -> Result<bool, Fault> {
        match NewThread::of(c, m, thread) {
            Some(thread) => thread.open(pool, c).await.map(|()| true),
            None => Ok(false),
        }
    }

    /// A Discord with the room 100, which knows the threads started there.
    #[derive(Default)]
    struct Guild {
        threads: Mutex<BTreeSet<String>>,
        /// Every request but lookups.
        writes: Mutex<Vec<(String, Value)>>,
    }

    impl Guild {
        fn take(&self) -> Vec<(String, Value)> {
            std::mem::take(&mut *self.writes.lock().expect("writes"))
        }
    }

    async fn guild(
        State(guild): State<Arc<Guild>>,
        method: Method,
        uri: Uri,
        body: Bytes,
    ) -> (StatusCode, String) {
        let path: Vec<_> = uri.path().trim_start_matches('/').split('/').collect();
        let mut threads = guild.threads.lock().expect("threads");
        let thread = |id: &str| json!({ "id": id, "type": 11, "parent_id": "100" });
        if method != Method::GET {
            let body = serde_json::from_slice(&body).unwrap_or_default();
            let call = (uri.path().to_owned(), body);
            guild.writes.lock().expect("writes").push(call);
        }
        let (status, answer) = match path[..] {
            ["channels", "100"] => (StatusCode::OK, json!({ "id": "100", "type": 0 })),
            ["channels", id] if threads.contains(id) => (StatusCode::OK, thread(id)),
            ["channels", "100", "messages", id, "threads"] => {
                if threads.insert(id.to_owned()) {
                    (StatusCode::CREATED, thread(id))
                } else {
                    (StatusCode::BAD_REQUEST, json!({ "code": 160_004 }))
                }
            }
            ["channels", _, "messages"] => (StatusCode::OK, json!({ "id": "400" })),
            _ => (StatusCode::NOT_FOUND, Value::Null),
        };
        (status, answer.to_string())
    }

    fn asked() -> Incoming {
        Incoming {
            id: "201".to_owned(),
            room: "100".to_owned(),
            sender: "7".to_owned(),
            text: "<@900> Is the site down?".to_owned(),
            ..Incoming::default()
        }
    }

    #[tokio::test]
    async fn only_an_answer_that_opens_a_discord_thread_prepares_one() {
        // Neither this database nor any platform can be reached.
        let pool = PgPool::connect_lazy("postgres://croffle@127.0.0.1:1/croffle").expect("lazy");
        let connection = |provider: &str| Connection {
            id: "0".repeat(32),
            revision: 1,
            sponsor: 1,
            identity: "900".to_owned(),
            generation: String::new(),
            config: serde_json::from_value(json!({ "provider": provider, "rooms": ["100"] }))
                .expect("a configuration"),
        };
        let discord = connection("discord");
        let m = asked();
        let within = Incoming {
            thread: Some("300".to_owned()),
            ..m.clone()
        };
        let post = Incoming {
            thread: Some(m.id.clone()),
            ..m.clone()
        };
        let direct = Incoming {
            dm: true,
            ..m.clone()
        };
        for (c, m, thread) in [
            (&discord, &m, None),
            (&discord, &m, Some("300")),
            (&discord, &within, Some("300")),
            (&discord, &post, Some("201")),
            (&discord, &direct, Some("201")),
            (&connection("slack"), &m, Some("201")),
        ] {
            assert_eq!(prepare_thread(&pool, c, m, thread).await, Ok(false));
        }
        let elsewhere = Incoming {
            room: "101".to_owned(),
            ..m
        };
        assert_eq!(
            prepare_thread(&pool, &discord, &elsewhere, Some("201")).await,
            Err(Fault::Forbidden)
        );
    }

    #[tokio::test]
    async fn answers_at_the_same_time_share_one_prepared_thread() {
        let db = Database::create().await;
        let sponsor = db.pair().await;
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('owner', $1) RETURNING id",
        )
        .bind(sponsor)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot");
        let connect = async |name: &str, identity: &str| {
            let config = serde_json::from_value(json!({
                "name": name, "provider": "discord", "owner": owner, "enabled": true,
                "rooms": ["100"], "users": ["7"],
            }))
            .expect("a configuration");
            let secrets = Secrets {
                token: "not-a-real-token".to_owned(),
                app_token: String::new(),
            };
            registry::insert(&db.pool, sponsor, config, secrets, identity)
                .await
                .expect("add a connection")
        };
        let first = connect("First", "900").await;
        let second = connect("Second", "901").await;

        let discord = Arc::new(Guild::default());
        let app = Router::new()
            .fallback(guild)
            .with_state(Arc::clone(&discord));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        let api = Url::parse(&format!("http://{address}")).expect("URL");

        let m = asked();
        let prepare = |c| {
            let prepared = prepare_thread(&db.pool, c, &m, Some("201"));
            discord::TEST_API.scope(api.clone(), prepared)
        };
        let both = tokio::join!(prepare(&first), prepare(&second));
        assert_eq!(both, (Ok(true), Ok(true)));
        let start = (
            "/channels/100/messages/201/threads".to_owned(),
            json!({ "name": "Is the site down?" }),
        );
        assert_eq!(discord.take(), [start.clone(), start]);

        let reply = Operation {
            op: "reply".to_owned(),
            channel: "100".to_owned(),
            message: "201".to_owned(),
            thread: Some("201".to_owned()),
            text: "No".to_owned(),
            prepared: true,
            ..Operation::default()
        };
        for c in [&first, &second] {
            let sent = discord::TEST_API.scope(api.clone(), deliver(&db.pool, c, &reply));
            assert_eq!(sent.await, Ok("400".to_owned()));
        }
        let calls = discord.take();
        assert_eq!(calls.len(), 2);
        for (path, body) in calls {
            assert_eq!(path, "/channels/201/messages");
            assert!(body["message_reference"].is_null());
        }

        // Changed since the message was accepted.
        sqlx::query(
            "UPDATE croffle.channel_connections SET revision = revision + 1, \
             config = jsonb_set(config, '{enabled}', 'false')",
        )
        .execute(&db.pool)
        .await
        .expect("change the connections");
        assert_eq!(prepare(&first).await, Err(Fault::Conflict));
        assert!(discord.take().is_empty());
        db.drop().await;
    }

    #[test]
    fn only_the_engine_marks_a_reply_in_its_own_thread_as_prepared() {
        let own = Operation {
            op: "reply".to_owned(),
            channel: "100".to_owned(),
            message: "201".to_owned(),
            thread: Some("201".to_owned()),
            text: "hi".to_owned(),
            prepared: true,
            ..Operation::default()
        };
        assert!(own.validate("discord").is_ok());
        assert!(own.validate("slack").is_err());
        for thread in [None, Some("300".to_owned())] {
            let other = Operation {
                thread,
                ..own.clone()
            };
            assert!(other.validate("discord").is_err());
        }
        let direct = Operation {
            dm: true,
            ..own.clone()
        };
        assert!(direct.validate("discord").is_err());

        let mut claimed = serde_json::to_value(&own).expect("JSON");
        assert!(claimed.get("prepared").is_none());
        claimed["prepared"] = json!(true);
        assert!(serde_json::from_value::<Operation>(claimed).is_err());
    }

    fn valid(provider: &str, op: Value) -> bool {
        serde_json::from_value::<Operation>(op).is_ok_and(|op| op.validate(provider).is_ok())
    }

    #[test]
    fn an_operation_takes_only_its_own_fields() {
        for op in [
            json!({"op": "send", "channel": "C1", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "thread": "17.01", "text": "hi"}),
            json!({"op": "reply", "channel": "C1", "message": "17.01", "text": "hi"}),
            json!({"op": "react", "channel": "C1", "message": "17.01", "emoji": "eyes"}),
            json!({"op": "unreact", "channel": "C1", "message": "17.01", "emoji": "eyes"}),
        ] {
            assert!(valid("slack", op.clone()), "{op}");
            assert!(valid("discord", op.clone()), "{op}");
            assert!(!valid("outgoing", op.clone()), "{op}");
            assert!(!valid("incoming", op.clone()), "{op}");
        }
        for op in [
            json!({"op": "send", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "text": "  "}),
            json!({"op": "send", "channel": "C1", "message": "17.01", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "text": "hi", "payload": {}}),
            json!({"op": "send", "channel": "C1/../C2", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "thread": "", "text": "hi"}),
            json!({"op": "reply", "channel": "C1", "text": "hi"}),
            json!({"op": "reply", "channel": "C1", "message": "a/b", "text": "hi"}),
            json!({"op": "react", "channel": "C1", "message": "17.01"}),
            json!({"op": "react", "channel": "C1", "message": "1", "emoji": "a", "text": "b"}),
            json!({"op": "delete", "channel": "C1", "message": "17.01"}),
            json!({"op": "send", "channel": "C1", "text": "hi", "bot": 1}),
        ] {
            assert!(!valid("slack", op.clone()), "{op}");
        }
        assert!(valid("discord", json!({"op": "typing", "channel": "1"})));
        assert!(valid(
            "outgoing",
            json!({"op": "send", "payload": {"a": 1}})
        ));
        assert!(!valid("outgoing", json!({"op": "send"})));
        assert!(!valid(
            "outgoing",
            json!({"op": "send", "channel": "https", "payload": {"a": 1}})
        ));
    }

    #[test]
    fn only_an_answer_reaches_a_direct_message() {
        let mut c = Connection {
            id: "0".repeat(32),
            revision: 1,
            sponsor: 1,
            identity: "90".to_owned(),
            generation: String::new(),
            config: serde_json::from_value(json!({
                "provider": "discord", "all_rooms": true, "blocked_rooms": ["10"],
                "rules": {"dm": true},
            }))
            .expect("a configuration"),
        };
        let op = |op: &str, channel: &str, dm: bool| Operation {
            op: op.to_owned(),
            channel: channel.to_owned(),
            dm,
            ..Operation::default()
        };
        for name in ["send", "reply", "react", "typing"] {
            assert!(reaches(&c, &op(name, "20", false)), "{name}");
            // Direct messages being on opens no blocked room.
            assert!(!reaches(&c, &op(name, "10", false)), "{name}");
            assert_eq!(reaches(&c, &op(name, "30", true)), name != "send", "{name}");
        }
        c.config.rules.dm = false;
        assert!(!reaches(&c, &op("reply", "30", true)));

        // An agent cannot claim that it answers one.
        let claimed =
            json!({"op": "reply", "channel": "30", "message": "1", "text": "hi", "dm": true});
        assert!(serde_json::from_value::<Operation>(claimed).is_err());
    }

    #[test]
    fn slack_status_and_drafts_take_only_their_own_fields() {
        for op in [
            json!({"op": "typing", "channel": "C1", "thread": "17.01"}),
            json!({"op": "stop_typing", "channel": "C1", "thread": "17.01"}),
            json!({"op": "draft", "channel": "C1"}),
            json!({"op": "draft", "channel": "C1", "thread": "17.01"}),
            json!({"op": "finish_draft", "channel": "C1", "message": "17.02", "text": "hi"}),
            json!({"op": "discard_draft", "channel": "C1", "message": "17.02"}),
        ] {
            assert!(valid("slack", op.clone()), "{op}");
            assert!(!valid("outgoing", op.clone()), "{op}");
            assert_eq!(valid("discord", op.clone()), op["op"] == "typing", "{op}");
        }
        for op in [
            json!({"op": "typing", "channel": "C1"}),
            json!({"op": "stop_typing", "channel": "C1"}),
            json!({"op": "typing", "channel": "C1", "thread": "17.01", "text": "hi"}),
            json!({"op": "stop_typing", "channel": "C1", "thread": "17.01", "message": "17.02"}),
            json!({"op": "draft", "channel": "C1", "text": "hi"}),
            json!({"op": "draft", "channel": "C1", "message": "17.02"}),
            json!({"op": "finish_draft", "channel": "C1", "message": "17.02"}),
            json!({"op": "finish_draft", "channel": "C1", "text": "hi"}),
            json!({"op": "discard_draft", "channel": "C1"}),
            json!({"op": "discard_draft", "channel": "C1", "message": "17.02", "text": "hi"}),
        ] {
            assert!(!valid("slack", op.clone()), "{op}");
        }
    }
}
