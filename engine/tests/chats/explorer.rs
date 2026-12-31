//! The chat list end to end: `GET`/`POST /api/chat/tree` list and change
//! every chat and folder for any active device, each bot keeps exactly one
//! primary chat, chats with the same members are independent, nested
//! folders hold any chats, and shared rooms join their persisted order,
//! the upgrade flattens the folders bots and groups once had, and untitled
//! chats read their first message as title (automatic titles are tested in
//! `titles`). A group message is
//! answered by every participant its `@` mentions anywhere in prose
//! name (`@all` for everyone), or without one by the lead, all at the same
//! time, with every event attributed to the answering bot; a successful
//! reply to a message that its bot alone answers brings in the other
//! participants it starts by asking, or that its turn called
//! ([`room_call`]): one answer from each before the next message, with no
//! new user message. A group turn sees the room's own
//! transcript with its speakers and its bot's SOUL but no direct chat,
//! MEMORY, USER profile, or provider session; it has every tool, typed
//! action, saved model, and approval policy of the bot that answers it,
//! as that bot, with `/history` reading the room, and direct `/history`
//! stays within its own chat. The fakes are in [`crate::fakes`]; no test
//! runs a real CLI or uses a real credential.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use croffle_engine::ai::tools;
use croffle_engine::ai::{Ai, ModelOverride};
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::{Action, Chat};
use croffle_engine::db::PgPool;
use croffle_engine::documents::idle;
use croffle_engine::events::Events;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use croffle_engine::{Fault, db};
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::fakes::{self, CLAUDE_ALPHA, CLAUDE_BRAVO, Fakes, TOKEN_A, TOKEN_B};
use crate::support::{self, RawResponse, TestDb, TestServer};

mod bot_delete;
mod last_message;
mod room_call;

/// Longest wait for a turn or a fake to react.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);
const JSON: &str = "Content-Type: application/json";
const TREE: &str = "/api/chat/tree";
const INVALID: &str = r#"{"error":"invalid"}"#;
/// The memory skill every direct chat turn gets, as built in.
const MEMORY_SKILL: &str = include_str!("../../src/ai/memory.md");
/// Shaped like a GitHub token: the guard refuses it as a title.
const SHAPED: &str = "ghp_0123456789abcdefghijABCDEFGHIJ012345";
/// The user asks the lead, `croffle`, to ask the participant `테스트`.
const ASK_TESTE: &str = "테스트는 뭐하는지 물어봐바";
/// The lead's reply that asks `테스트` itself.
const QUESTION: &str = "@테스트 뭐 하고 있어?";
/// The engine's USER profile in the group tests: direct chats only.
const PROFILE: &str = "The user goes by Minji (profile-marker-9d4b).";
/// What only [`PROFILE`] says.
const PROFILE_MARKER: &str = "profile-marker-9d4b";
/// A node action that the `commands` category of a policy decides.
const RISKY: &str = "/run rm -rf /srv/data";
/// The last migration before every group chat became a root of its own.
const BEFORE_CHAT_ROOTS: i64 = 31;
/// The last migration before chats and folders formed one flat list.
const BEFORE_FLAT_CHATS: i64 = 38;

/// A migrated database, fake CLIs, the AI runtime over them, a chat, the
/// API served in-process, one paired device, and a bot whose AI
/// is the fake Claude signed in as `alpha`.
pub(crate) struct Env {
    db: TestDb,
    pub(crate) pool: PgPool,
    pub(crate) fakes: Fakes,
    pub(crate) ai: Ai,
    pub(crate) events: Events,
    pub(crate) chat: Chat,
    auth: Auth,
    server: TestServer,
    pub(crate) device: i64,
    key: String,
    /// The first bot and its primary chat.
    pub(crate) bot: i64,
    pub(crate) session: i64,
}

impl Env {
    pub(crate) async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        Self::on(db, pool, Some("croffle")).await
    }

    /// Serves the migrated `db` through `pool`. Upgrade tests use the first
    /// existing bot instead of adding one.
    async fn on(db: TestDb, pool: PgPool, new_bot: Option<&str>) -> Self {
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(Duration::from_secs(20), Duration::from_secs(60));
        let state = AppState::with_ai(pool.clone(), ai.clone());
        let events = state.events().clone();
        let chat = Chat::new(pool.clone(), events.clone(), ai.clone(), Hub::default());
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = Auth::new(pool.clone());
        let token = auth.issue(Kind::Device).await.expect("issue pairing token");
        let device = auth
            .redeem(
                &token,
                Kind::Device,
                IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
            )
            .await
            .expect("redeem pairing token");
        if let Some(name) = new_bot {
            chat.create(device.id, name).await.expect("add bot");
        }
        let bot = chat
            .list(device.id)
            .await
            .expect("list bots")
            .into_iter()
            .next()
            .expect("first bot");
        let env = Self {
            db,
            pool,
            fakes,
            ai,
            events,
            chat,
            auth,
            server,
            device: device.id,
            key: device.key,
            bot: bot.id,
            session: bot.session_id,
        };
        let account = env.account("Main", TOKEN_A).await;
        env.choose(env.bot, account).await;
        env
    }

    fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    fn bearer(&self) -> String {
        format!("Authorization: Bearer {}", self.key)
    }

    pub(crate) async fn post(&self, path: &str, body: &Value) -> RawResponse {
        support::request_with_body(
            self.addr(),
            "POST",
            path,
            &[JSON, &self.bearer()],
            &body.to_string(),
        )
        .await
    }

    /// `GET /api/chat/tree` by the device, expected to succeed.
    async fn tree(&self) -> Value {
        let response = support::request(self.addr(), "GET", TREE, &[&self.bearer()]).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON tree")
    }

    /// The tree's chats by ID.
    async fn chats(&self) -> BTreeMap<i64, Value> {
        by_id(&self.tree().await["chats"])
    }

    /// The tree's folders by ID.
    async fn folders(&self) -> BTreeMap<i64, Value> {
        by_id(&self.tree().await["folders"])
    }

    /// `POST /api/chat/tree` expected to succeed; answers the ID.
    async fn change(&self, body: Value) -> i64 {
        let response = self.post(TREE, &body).await;
        assert_eq!(response.status, 200, "{body}: {response:?}");
        let answer: Value = serde_json::from_str(&response.body).expect("JSON answer");
        assert_eq!(
            answer.as_object().map(serde_json::Map::len),
            Some(1),
            "{answer}"
        );
        answer["id"].as_i64().expect("numeric ID")
    }

    /// `POST /api/chat/tree` expected to be refused as `invalid`.
    async fn refused(&self, body: Value) {
        self.post(TREE, &body).await.assert_json(400, INVALID);
    }

    /// A new direct chat of `bot` in no folder.
    pub(crate) async fn direct(&self, bot: i64, title: &str) -> i64 {
        self.change(
            json!({"op": "chat", "bot_id": bot, "members": [], "title": title, "folder_id": null}),
        )
        .await
    }

    /// A new group chat of `members` led by `lead` in no folder.
    pub(crate) async fn group(&self, lead: i64, members: &[i64], title: &str) -> i64 {
        self.change(json!({"op": "chat", "bot_id": lead, "members": members, "title": title, "folder_id": null}))
            .await
    }

    /// An open shared room, identified by its public timeline ID.
    async fn room(&self, title: &str) -> Value {
        let body = json!({"op":"create", "title":title, "bot_id":null, "allow_bots":false});
        let response = self.post("/api/people", &body).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str::<Value>(&response.body).expect("room")["room"].take()
    }

    /// Read the persisted tree as a second device on a fresh API instance.
    async fn reopened_tree(&self) -> Value {
        let token = self
            .auth
            .issue(Kind::Device)
            .await
            .expect("issue pairing token");
        let second = self
            .auth
            .redeem(
                &token,
                Kind::Device,
                IpAddr::V4(Ipv4Addr::new(192, 0, 2, 3)),
            )
            .await
            .expect("redeem pairing token");
        let restarted = TestServer::serve(
            http::router(AppState::with_ai(self.pool.clone(), self.ai.clone())),
            IngressPolicy::default(),
        )
        .await;
        let response = support::request(
            restarted.addr(),
            "GET",
            TREE,
            &[&format!("Authorization: Bearer {}", second.key)],
        )
        .await;
        restarted.stop().await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON tree")
    }

    /// A new folder.
    async fn folder(&self, title: &str) -> i64 {
        self.change(json!({"op": "folder", "title": title})).await
    }

    /// Puts chat `id` into `folder`, or out of any.
    async fn file(&self, id: i64, folder: Option<i64>) {
        let body = json!({"op": "move", "kind": "chat", "id": id, "folder_id": folder});
        assert_eq!(self.change(body).await, id);
    }

    /// Moves item `kind` `id` next to item `target_kind` `target`.
    async fn reorder(
        &self,
        (kind, id): (&str, i64),
        (target_kind, target): (&str, i64),
        after: bool,
    ) {
        let body = json!({"op": "reorder", "kind": kind, "id": id,
            "target_kind": target_kind, "target_id": target, "after": after});
        assert_eq!(self.change(body).await, id);
    }

    /// The tree's order as `(kind, id)`.
    async fn order(&self) -> Vec<(String, i64)> {
        order_of(&self.tree().await)
    }

    /// How many `chat_tree` events are stored.
    async fn tree_events(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = 'chat_tree'")
            .fetch_one(&self.pool)
            .await
            .expect("count chat_tree events")
    }

    /// The latest cursor of any event of `session` but its creation, or 0.
    async fn activity(&self, session: i64) -> i64 {
        sqlx::query_scalar(
            "SELECT coalesce(max(cursor), 0) FROM croffle.events \
             WHERE session_id = $1 AND kind <> 'session'",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await
        .expect("read activity")
    }

    /// Adds a Claude account signed in with `token` (`alpha` for
    /// [`TOKEN_A`], `bravo` for [`TOKEN_B`]).
    async fn account(&self, label: &str, token: &str) -> i64 {
        let response = self
            .post(
                "/api/ai/accounts",
                &json!({"provider": "claude", "label": label}),
            )
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let id = serde_json::from_str::<Value>(&response.body).expect("JSON")["id"]
            .as_i64()
            .expect("numeric account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .expect("read account directory");
        self.fakes.sign_in("claude", &dir, token);
        id
    }

    async fn choose(&self, bot: i64, account: i64) {
        self.post(
            "/api/ai/settings",
            &json!({"bot_id": bot, "steps": [
                {"provider": "claude", "account_id": account, "model": ""}
            ]}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
    }

    /// Adds a bot answering through a new account signed in with `token`,
    /// labelled by the fake's tag since labels are plain ASCII; returns the
    /// bot and its primary chat.
    pub(crate) async fn bot_with(&self, name: &str, token: &str) -> (i64, i64) {
        let session = self.chat.create(self.device, name).await.expect("add bot");
        let bot = self
            .chat
            .list(self.device)
            .await
            .expect("list bots")
            .into_iter()
            .find(|bot| bot.session_id == session)
            .expect("new bot listed");
        let account = self.account(fakes::tag(token), token).await;
        self.choose(bot.id, account).await;
        (bot.id, session)
    }

    /// [`Env::bot_with`] on the shared `alpha` account.
    pub(crate) async fn bot(&self, name: &str) -> (i64, i64) {
        self.bot_with(name, TOKEN_A).await
    }

    /// Replaces the MEMORY of `bot`.
    pub(crate) async fn remember(&self, bot: i64, content: &str) {
        sqlx::query(
            "UPDATE croffle.documents SET content = $2 WHERE id = \
             (SELECT memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1)",
        )
        .bind(bot)
        .bind(content)
        .execute(&self.pool)
        .await
        .expect("write MEMORY");
    }

    /// The SOUL and MEMORY document IDs of `bot`.
    async fn context_of(&self, bot: i64) -> (i64, i64) {
        sqlx::query_as(
            "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts \
             WHERE bot_id = $1",
        )
        .bind(bot)
        .fetch_one(&self.pool)
        .await
        .expect("read SOUL and MEMORY IDs")
    }

    /// Replaces the SOUL of `bot`.
    async fn identify(&self, bot: i64, content: &str) {
        sqlx::query(
            "UPDATE croffle.documents SET content = $2 WHERE id = \
             (SELECT soul_document_id FROM croffle.bot_contexts WHERE bot_id = $1)",
        )
        .bind(bot)
        .bind(content)
        .execute(&self.pool)
        .await
        .expect("write SOUL");
    }

    /// `POST /api/documents` for `bot` by the device, expected to succeed.
    async fn documents(&self, bot: i64, request: Value) -> Value {
        let mut body = request;
        body["bot_id"] = json!(bot);
        let response = self.post("/api/documents", &body).await;
        assert_eq!(response.status, 200, "{response:?}");
        serde_json::from_str(&response.body).expect("JSON document answer")
    }

    /// Writes the engine's one USER profile through the device's API, as
    /// read in the context of `bot`.
    async fn profile(&self, bot: i64, content: &str) {
        let context = self.documents(bot, json!({"op": "context"})).await;
        let user = &context["user"];
        assert_eq!(user["bot_id"], Value::Null, "{context}");
        let edited = self
            .documents(
                bot,
                json!({"op": "edit", "id": user["id"], "version": user["version"], "content": content}),
            )
            .await;
        assert_eq!(edited["content"], json!(content), "{edited}");
    }

    /// Every provider session row, as text.
    pub(crate) async fn provider_sessions(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT t::text FROM croffle.ai_sessions t ORDER BY session_id, account_id",
        )
        .fetch_all(&self.pool)
        .await
        .expect("read provider sessions")
    }

    pub(crate) async fn latest(&self) -> i64 {
        self.events.latest().await.expect("latest cursor")
    }

    /// Every event after `after`, of any session.
    pub(crate) async fn after(&self, after: i64) -> Vec<v1::Event> {
        let mut all = Vec::new();
        let mut cursor = after;
        loop {
            let page = self.events.page(cursor).await.expect("read events");
            let Some(last) = page.last() else {
                return all;
            };
            cursor = last.cursor;
            all.extend(page);
        }
    }

    pub(crate) async fn send(&self, session: i64, text: &str) -> Result<(), Fault> {
        let sent = self
            .chat
            .send(self.device, session, text, None, &Channels::default())
            .await?;
        assert_eq!(sent, None, "no action for {text:?}");
        Ok(())
    }

    /// Sends `text` to `session`; the turn is finished on return. Answers
    /// the session's events of the turn.
    pub(crate) async fn say(&self, session: i64, text: &str) -> Vec<v1::Event> {
        let before = self.latest().await;
        self.send(session, text).await.expect("chat answered");
        in_session(self.after(before).await, session)
    }

    /// Queues `text` in `session` and answers it in the background.
    pub(crate) fn queue(&self, session: i64, text: &str) -> JoinHandle<Result<(), Fault>> {
        let ticket = self.chat.queue(session).expect("a place in line");
        let (chat, device, text) = (self.chat.clone(), self.device, text.to_owned());
        tokio::spawn(async move {
            chat.send_queued(ticket, device, &text, None, &Channels::default())
                .await
                .map(|action| assert_eq!(action, None))
        })
    }

    /// The events of `session` after `after` once `done` holds for them.
    pub(crate) async fn wait_until(
        &self,
        after: i64,
        session: i64,
        done: impl Fn(&[v1::Event]) -> bool,
    ) -> Vec<v1::Event> {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let events = in_session(self.after(after).await, session);
            if done(&events) {
                return events;
            }
            assert!(tokio::time::Instant::now() < deadline, "{events:?}");
            tokio::time::sleep(POLL).await;
        }
    }

    /// The message text of the last chat turn the account `tag` ran.
    pub(crate) fn prompt(&self, tag: &str) -> String {
        let line = self.fakes.record(&format!("turn-claude-{tag}"));
        let message: Value = serde_json::from_str(line.trim_end()).expect("JSON turn record");
        message["message"]["content"]
            .as_str()
            .expect("prompt text")
            .to_owned()
    }

    /// Waits until the fakes wrote record `name`.
    async fn recorded(&self, name: &str) {
        let deadline = tokio::time::Instant::now() + WAIT;
        while self.fakes.record(name).is_empty() {
            assert!(tokio::time::Instant::now() < deadline, "{name} recorded");
            tokio::time::sleep(POLL).await;
        }
    }

    /// The answers the account `tag` received for its tool calls since the
    /// last look: success and text, in order.
    pub(crate) fn answers(&self, tag: &str) -> Vec<(bool, String)> {
        let name = format!("tool-claude-{tag}");
        let lines = self.fakes.lines(&name);
        let _ = std::fs::remove_file(self.fakes.rec().join(name));
        lines
            .iter()
            .map(|line| {
                let reply: Value = serde_json::from_str(line).expect("JSON tool reply");
                let result = &reply["response"]["response"]["mcp_response"]["result"];
                let text = result["content"][0]["text"]
                    .as_str()
                    .expect("tool answer text");
                (result["isError"] != json!(true), text.to_owned())
            })
            .collect()
    }

    /// Checks that no table holds a fake token, then drops everything.
    pub(crate) async fn finish(self) {
        fakes::assert_no_secret(&self.pool, &[], &[TOKEN_A, TOKEN_B]).await;
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

fn by_id(list: &Value) -> BTreeMap<i64, Value> {
    list.as_array()
        .expect("a list")
        .iter()
        .map(|item| (item["id"].as_i64().expect("numeric ID"), item.clone()))
        .collect()
}

fn in_session(events: Vec<v1::Event>, session: i64) -> Vec<v1::Event> {
    events
        .into_iter()
        .filter(|event| event.session_id == session)
        .collect()
}

pub(crate) fn of_kind<'e>(events: &'e [v1::Event], kind: &str) -> Vec<&'e v1::Event> {
    events.iter().filter(|event| event.kind == kind).collect()
}

/// The kind of the event that ended a turn.
pub(crate) fn ending(events: &[v1::Event]) -> &str {
    events
        .iter()
        .rev()
        .find(|event| ["assistant", "ai_failed", "ai_cancelled"].contains(&event.kind.as_str()))
        .map_or("", |event| event.kind.as_str())
}

/// A chat as the tree lists it.
fn chat_row(id: i64, bot: i64, members: &[i64], title: &str, activity: i64) -> Value {
    json!({
        "id": id,
        "bot_id": bot,
        "members": members,
        "title": title,
        "folder_id": null,
        "pinned": false,
        "archived": false,
        "hidden": false,
        "activity": activity,
    })
}

/// The `last_message` of a chat whose latest message ends with `event` and
/// reads `text`.
fn message_row(event: &v1::Event, text: &str) -> Value {
    json!({
        "cursor": event.cursor,
        "kind": event.kind,
        "bot_id": event.bot_id,
        "actor_id": event.actor_id,
        "created_at_ms": event.created_at_ms,
        "text": text,
    })
}

/// A folder as the tree lists it.
fn folder_row(id: i64, title: &str, archived: bool) -> Value {
    json!({"id": id, "title": title, "archived": archived, "closed": false})
}

/// The order of `tree` as `(kind, id)`.
fn order_of(tree: &Value) -> Vec<(String, i64)> {
    tree["order"]
        .as_array()
        .unwrap_or_else(|| panic!("an order: {tree}"))
        .iter()
        .map(|item| {
            assert_eq!(
                item.as_object().map(serde_json::Map::len),
                Some(2),
                "{item}"
            );
            (
                item["kind"].as_str().expect("item kind").to_owned(),
                item["id"].as_i64().expect("item ID"),
            )
        })
        .collect()
}

fn chat_item(id: i64) -> (String, i64) {
    ("chat".to_owned(), id)
}

fn folder_item(id: i64) -> (String, i64) {
    ("folder".to_owned(), id)
}

/// The JSON lines of the `<croffle-group>` block that leads `prompt`, and
/// the message text after it.
pub(crate) fn group_block(prompt: &str) -> (Vec<Value>, &str) {
    let rest = prompt
        .strip_prefix("<croffle-group>\n")
        .unwrap_or_else(|| panic!("no group block: {prompt}"));
    let (block, text) = rest
        .split_once("\n</croffle-group>\n\n")
        .expect("a closed group block");
    let lines = block
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).expect("JSON line"))
        .collect();
    (lines, text)
}

/// `(speaker, text)` of each room message a group block quotes.
pub(crate) fn transcript(lines: &[Value]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter(|line| line.get("speaker").is_some())
        .map(|line| {
            (
                line["speaker"].as_str().expect("speaker").to_owned(),
                line["text"].as_str().expect("text").to_owned(),
            )
        })
        .collect()
}

pub(crate) fn said(speaker: &str, text: &str) -> (String, String) {
    (speaker.to_owned(), text.to_owned())
}

/// The `/history` search of `q`.
pub(crate) fn search(q: &str) -> String {
    format!("/history {}", json!({"op": "search", "q": q}))
}

/// A tool answer that is the fault `code`.
pub(crate) fn fault(code: &str) -> (bool, String) {
    (false, code.to_owned())
}

/// `(kind, text)` of the tool calls and outcomes of `events`, in order.
pub(crate) fn tool_log(events: &[v1::Event]) -> Vec<(&str, &str)> {
    events
        .iter()
        .filter(|event| ["ai_tool", "result", "error"].contains(&event.kind.as_str()))
        .map(|event| (event.kind.as_str(), event.text.as_str()))
        .collect()
}

/// `(id, speaker)` of each result of a successful `/history` search.
fn found(reply: &(bool, String)) -> Vec<(i64, Value)> {
    assert!(reply.0, "search failed: {}", reply.1);
    let answer: Value = serde_json::from_str(&reply.1).expect("JSON search answer");
    answer["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|hit| (hit["id"].as_i64().expect("id"), hit["speaker"].clone()))
        .collect()
}

/// The cursor of the `user` event of `events`.
fn user_cursor(events: &[v1::Event]) -> i64 {
    of_kind(events, "user")
        .first()
        .expect("a user event")
        .cursor
}

/// `(kind, bot, text)` of the user messages, turn starts, and endings of
/// `events`, in order.
pub(crate) fn log(events: &[v1::Event]) -> Vec<(String, i64, String)> {
    events
        .iter()
        .filter(|event| {
            [
                "user",
                "ai_started",
                "assistant",
                "ai_cancelled",
                "ai_failed",
            ]
            .contains(&event.kind.as_str())
        })
        .map(|event| (event.kind.clone(), event.bot_id, event.text.clone()))
        .collect()
}

pub(crate) fn entry(kind: &str, bot: i64, text: &str) -> (String, i64, String) {
    (kind.to_owned(), bot, text.to_owned())
}

/// What the room context of a turn that `asker` brought in says about the
/// user's message, which `asker` answered.
fn asked_by(asker: i64) -> String {
    format!("bot_id {asker}, not to you")
}

/// Every device sees every chat and folder; each bot keeps its one primary
/// chat (the session of `GET /api/bots`) however many chats it gets, and
/// primary chats can be renamed, moved, pinned, and archived like any
/// other, an unused one showing no activity. Archiving never cascades;
/// every change is one `chat_tree` event.
#[tokio::test(flavor = "multi_thread")]
async fn the_tree_lists_every_chat_and_keeps_one_primary_chat_per_bot() {
    let env = Env::start().await;
    let (other, other_session) = env.bot("Research").await;

    let tree = env.tree().await;
    let mut fields: Vec<&str> = tree
        .as_object()
        .expect("a tree object")
        .keys()
        .map(String::as_str)
        .collect();
    fields.sort_unstable();
    assert_eq!(fields, ["chats", "folders", "order"], "{tree}");
    assert_eq!(tree["folders"], json!([]));
    // Until reordered, the newest leads.
    assert_eq!(
        order_of(&tree),
        [chat_item(other_session), chat_item(env.session)]
    );
    let chats = by_id(&tree["chats"]);
    assert_eq!(
        chats,
        BTreeMap::from([
            (
                env.session,
                chat_row(env.session, env.bot, &[], "General", 0)
            ),
            (
                other_session,
                chat_row(other_session, other, &[], "General", 0)
            ),
        ])
    );
    assert_eq!(env.tree_events().await, 0);

    let listed = env.chat.list(env.device).await.expect("list bots");
    let plans = env.direct(env.bot, "  Launch plans  ").await;
    let notes = env.direct(env.bot, "Notes").await;
    let work = env.folder("Work").await;
    let inner = env.folder("Inner").await;
    let group = env.group(env.bot, &[env.bot, other], "Pair").await;
    let teams = env.folder("Teams").await;
    assert_eq!(env.tree_events().await, 6);

    // A folder holds chats of any bot or group.
    env.file(plans, Some(inner)).await;
    env.file(group, Some(inner)).await;
    env.file(env.session, Some(work)).await;
    env.change(json!({"op": "rename", "kind": "chat", "id": env.session, "title": "Main line"}))
        .await;
    env.change(json!({"op": "rename", "kind": "folder", "id": inner, "title": "Q3"}))
        .await;
    env.change(json!({"op": "pin", "id": plans, "pinned": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "folder", "id": work, "archived": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "chat", "id": env.session, "archived": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "chat", "id": notes, "archived": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "chat", "id": notes, "archived": false}))
        .await;
    assert_eq!(env.tree_events().await, 16);

    let folders = env.folders().await;
    assert_eq!(
        folders,
        BTreeMap::from([
            (work, folder_row(work, "Work", true)),
            (inner, folder_row(inner, "Q3", false)),
            (teams, folder_row(teams, "Teams", false)),
        ])
    );
    let chats = env.chats().await;
    assert_eq!(chats.len(), 5, "{chats:?}");
    let mut primary = chat_row(env.session, env.bot, &[], "Main line", 0);
    primary["folder_id"] = json!(work);
    primary["archived"] = json!(true);
    assert_eq!(chats[&env.session], primary);
    let mut launch = chat_row(plans, env.bot, &[], "Launch plans", 0);
    launch["folder_id"] = json!(inner);
    launch["pinned"] = json!(true);
    assert_eq!(chats[&plans], launch);
    assert_eq!(chats[&notes], chat_row(notes, env.bot, &[], "Notes", 0));
    let mut pair = chat_row(group, env.bot, &[env.bot, other], "Pair", 0);
    pair["folder_id"] = json!(inner);
    assert_eq!(chats[&group], pair);

    // The roster still names each bot's primary chat, archived or not.
    assert_eq!(env.chat.list(env.device).await.expect("list bots"), listed);
    let response = support::request(env.addr(), "GET", "/api/bots", &[&env.bearer()]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let roster: Value = serde_json::from_str(&response.body).expect("JSON roster");
    let sessions: Vec<(i64, i64)> = roster
        .as_array()
        .expect("a list of bots")
        .iter()
        .map(|bot| {
            (
                bot["id"].as_i64().expect("id"),
                bot["session_id"].as_i64().expect("session"),
            )
        })
        .collect();
    assert_eq!(sessions, [(env.bot, env.session), (other, other_session)]);
    // A new bot starts with its own primary chat.
    let (third, third_session) = env.bot("Third").await;
    assert_eq!(
        env.chats().await[&third_session],
        chat_row(third_session, third, &[], "General", 0)
    );
    // The order names everything, filed or archived too.
    assert_eq!(
        env.order().await,
        [
            chat_item(third_session),
            folder_item(teams),
            chat_item(group),
            folder_item(inner),
            folder_item(work),
            chat_item(notes),
            chat_item(plans),
            chat_item(other_session),
            chat_item(env.session),
        ]
    );
    // The schema allows no second primary chat.
    let second = sqlx::query("INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, true)")
        .bind(env.bot)
        .execute(&env.pool)
        .await;
    assert!(second.is_err(), "{second:?}");

    // Every change was one empty event of the device, naming no chat.
    let shapes: Vec<(i64, i64, i64, i64, String)> = sqlx::query_as(
        "SELECT DISTINCT actor_id, bot_id, session_id, approval_id, text \
         FROM croffle.events WHERE kind = 'chat_tree'",
    )
    .fetch_all(&env.pool)
    .await
    .expect("read chat_tree events");
    assert_eq!(shapes, [(env.device, 0, 0, 0, String::new())]);

    // A second device sees the same tree.
    let token = env
        .auth
        .issue(Kind::Device)
        .await
        .expect("issue pairing token");
    let second = env
        .auth
        .redeem(
            &token,
            Kind::Device,
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2)),
        )
        .await
        .expect("redeem pairing token");
    let response = support::request(
        env.addr(),
        "GET",
        TREE,
        &[&format!("Authorization: Bearer {}", second.key)],
    )
    .await;
    assert_eq!(response.status, 200, "{response:?}");
    let seen: Value = serde_json::from_str(&response.body).expect("JSON tree");
    assert_eq!(seen, env.tree().await);
    env.finish().await;
}

/// Malformed changes, titles, and group members are `invalid`, as are the
/// groups with several chats and the bot- or group-scoped folders of
/// earlier releases. Nothing refused changes the tree or emits an event.
#[tokio::test(flavor = "multi_thread")]
async fn tree_changes_are_strict() {
    let env = Env::start().await;
    let a = env.bot;
    let (b, _) = env.bot("Other").await;
    let chat = env.direct(a, "Plans").await;
    let folder = env.folder("A").await;
    let group = env.group(a, &[a, b], "Pair").await;

    // Titles: 1 to 80 characters after trimming, no control characters,
    // nothing credential-shaped.
    let longest = "가".repeat(80);
    env.change(json!({"op": "rename", "kind": "chat", "id": chat, "title": longest}))
        .await;
    assert_eq!(env.chats().await[&chat]["title"], json!(longest));
    let before = env.tree().await;
    let events = env.tree_events().await;
    for title in [
        String::new(),
        "   ".to_owned(),
        "x".repeat(81),
        "a\u{7}b".to_owned(),
        "line\nbreak".to_owned(),
        SHAPED.to_owned(),
    ] {
        for body in [
            json!({"op": "rename", "kind": "chat", "id": chat, "title": title}),
            json!({"op": "rename", "kind": "folder", "id": folder, "title": title}),
            json!({"op": "chat", "bot_id": a, "members": [], "title": title, "folder_id": null}),
            json!({"op": "chat", "bot_id": a, "members": [a, b], "title": title, "folder_id": null}),
            json!({"op": "folder", "title": title}),
        ] {
            env.refused(body).await;
        }
    }

    // Malformed requests.
    for body in [
        json!({}),
        json!({"op": "nope", "id": chat}),
        json!({"op": "chat", "bot_id": a, "members": [], "title": "x"}),
        json!({"op": "chat", "bot_id": a, "members": [], "title": "x", "folder_id": null, "pinned": true}),
        json!({"op": "folder"}),
        json!({"op": "folder", "bot_id": a, "title": "x"}),
        json!({"op": "folder", "title": "x", "parent_id": null}),
        json!({"op": "folder", "bot_id": a, "title": "x", "parent_id": null}),
        json!({"op": "chat", "bot_id": a, "members": [a, b], "group_id": group, "title": "x", "folder_id": null}),
        json!({"op": "group_chat", "group_id": group, "title": "x", "folder_id": null}),
        json!({"op": "rename", "kind": "group", "id": group, "title": "x"}),
        json!({"op": "rename", "kind": "bot", "id": a, "title": "x"}),
        json!({"op": "rename", "kind": "chat", "id": chat.to_string(), "title": "x"}),
        json!({"op": "rename", "kind": "chat", "id": -chat, "title": "x"}),
        json!({"op": "archive", "kind": "group", "id": group, "archived": true}),
        json!({"op": "archive", "kind": "chat", "id": chat, "archived": null}),
        json!({"op": "hide", "kind": "folder", "id": folder, "hidden": true}),
        json!({"op": "hide", "id": chat, "hidden": null}),
        json!({"op": "move", "kind": "group", "id": group, "folder_id": null}),
        json!({"op": "move", "kind": "chat", "id": chat}),
        json!({"op": "move", "kind": "folder", "id": folder}),
        json!({"op": "move", "kind": "folder", "id": folder, "folder_id": folder}),
        json!({"op": "pin", "kind": "chat", "id": chat, "pinned": true}),
        json!({"op": "pin", "id": chat, "pinned": "yes"}),
        json!({"op": "pin", "id": chat}),
        json!({"op": "organize", "id": 1}),
        json!({"op": "undo_organize"}),
        json!(["chat"]),
    ] {
        env.refused(body).await;
    }

    // Unknown targets.
    let missing = i64::from(i32::MAX);
    for body in [
        json!({"op": "chat", "bot_id": missing, "members": [], "title": "x", "folder_id": null}),
        json!({"op": "chat", "bot_id": a, "members": [], "title": "x", "folder_id": missing}),
        json!({"op": "chat", "bot_id": a, "members": [a, b], "title": "x", "folder_id": missing}),
        json!({"op": "rename", "kind": "chat", "id": missing, "title": "x"}),
        json!({"op": "rename", "kind": "folder", "id": missing, "title": "x"}),
        json!({"op": "move", "kind": "chat", "id": missing, "folder_id": null}),
        json!({"op": "move", "kind": "chat", "id": chat, "folder_id": missing}),
        json!({"op": "move", "kind": "folder", "id": missing, "folder_id": null}),
        json!({"op": "move", "kind": "folder", "id": folder, "folder_id": missing}),
        json!({"op": "pin", "id": missing, "pinned": true}),
        json!({"op": "archive", "kind": "folder", "id": missing, "archived": true}),
        json!({"op": "hide", "id": missing, "hidden": true}),
    ] {
        env.refused(body).await;
    }

    // Group members: 2 to 64 distinct existing bots including the lead; a
    // direct chat has none.
    for members in [
        json!([a]),
        json!([a, a]),
        json!([a, b, b]),
        json!([b, missing]),
        json!([a, missing]),
        json!((1..=65).collect::<Vec<i64>>()),
        json!([a, -b]),
        json!(null),
    ] {
        env.refused(
            json!({"op": "chat", "bot_id": a, "members": members, "title": "x", "folder_id": null}),
        )
        .await;
    }
    assert_eq!(env.tree().await, before, "nothing refused changed the tree");
    assert_eq!(env.tree_events().await, events, "nor emitted an event");
    env.finish().await;
}

/// A folder stays closed on every device, also as it is moved, until it is
/// opened again; only the change itself is refused when malformed.
#[tokio::test]
async fn a_closed_folder_is_closed_for_the_whole_account() {
    let env = Env::start().await;
    let work = env.folder("Work").await;
    let inner = env.folder("Inner").await;
    let events = env.tree_events().await;
    let fold = |id: i64, closed: bool| json!({"op": "fold", "id": id, "closed": closed});
    assert_eq!(env.change(fold(inner, true)).await, inner);
    env.change(json!({"op": "move", "kind": "folder", "id": inner, "folder_id": work}))
        .await;
    assert_eq!(env.tree_events().await, events + 2);
    let seen = by_id(&env.reopened_tree().await["folders"]);
    assert_eq!(seen[&work]["closed"], json!(false));
    assert_eq!(seen[&inner]["closed"], json!(true));

    for body in [
        json!({"op": "fold", "id": work}),
        json!({"op": "fold", "id": work, "closed": null}),
        json!({"op": "fold", "kind": "folder", "id": work, "closed": true}),
        fold(i64::from(i32::MAX), true),
    ] {
        env.refused(body).await;
    }
    env.change(fold(inner, false)).await;
    assert_eq!(env.folders().await[&inner]["closed"], json!(false));
    env.finish().await;
}

/// Moving a branch keeps its descendants and must fit the entire branch
/// within eight levels, without introducing a cycle.
#[tokio::test]
async fn folder_moves_check_the_whole_branch() {
    let env = Env::start().await;
    let place = |id: i64, parent: Option<i64>| json!({"op": "move", "kind": "folder", "id": id, "folder_id": parent});
    let root = env.folder("Root").await;
    let mut parent = root;
    for level in 2..=6 {
        let child = env.folder(&format!("Level {level}")).await;
        assert_eq!(env.change(place(child, Some(parent))).await, child);
        parent = child;
    }
    let branch = env.folder("Branch").await;
    let leaf = env.folder("Leaf").await;
    let extra = env.folder("Extra").await;
    env.change(place(leaf, Some(branch))).await;
    env.change(place(branch, Some(parent))).await;
    env.change(place(extra, Some(parent))).await;
    let folders = env.folders().await;
    assert_eq!(folders[&branch]["parent_id"], parent);
    assert_eq!(folders[&leaf]["parent_id"], branch);

    let before = env.tree().await;
    let events = env.tree_events().await;
    env.refused(place(root, Some(leaf))).await;
    env.refused(place(extra, Some(leaf))).await;
    env.refused(place(branch, Some(extra))).await;
    assert_eq!(env.tree().await, before);
    assert_eq!(env.tree_events().await, events);

    env.change(place(branch, None)).await;
    let folders = env.folders().await;
    assert_eq!(folders[&branch], folder_row(branch, "Branch", false));
    assert_eq!(folders[&leaf]["parent_id"], branch);
    env.finish().await;
}

/// Choosing the same members again, even with the same lead and title,
/// creates another chat that shares nothing with the first: title, folder,
/// pin, archive mark, and history are its own. Any folder holds group chats
/// beside others, from their creation too.
#[tokio::test(flavor = "multi_thread")]
async fn chats_with_the_same_members_are_independent() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let members = [lead, bea];
    let team = env.group(lead, &members, "Team room").await;
    let twin = env.group(lead, &members, "Team room").await;
    assert_ne!(team, twin);
    let chats = env.chats().await;
    for id in [team, twin] {
        assert_eq!(chats[&id], chat_row(id, lead, &members, "Team room", 0));
    }

    let events = env.tree_events().await;
    let plans = env.folder("Plans").await;
    let other = env.group(lead, &members, "New chat").await;
    let kickoff = env.group(lead, &members, "  Kickoff  ").await;
    let filed = env
        .change(json!({"op": "chat", "bot_id": lead, "members": members,
            "title": "Filed", "folder_id": plans}))
        .await;
    assert_eq!(env.tree_events().await, events + 4);
    let chats = env.chats().await;
    assert_eq!(chats.len(), 7, "{chats:?}");
    assert_eq!(
        chats[&other],
        chat_row(other, lead, &members, "New chat", 0)
    );
    assert_eq!(
        chats[&kickoff],
        chat_row(kickoff, lead, &members, "Kickoff", 0)
    );
    let mut nested = chat_row(filed, lead, &members, "Filed", 0);
    nested["folder_id"] = json!(plans);
    assert_eq!(chats[&filed], nested);

    // A folder takes chats with any members, one folder a chat.
    let mixed = env.folder("Mixed").await;
    for id in [team, twin, kickoff, env.session] {
        env.file(id, Some(mixed)).await;
    }
    env.file(kickoff, None).await;
    let chats = env.chats().await;
    for (id, folder) in [
        (team, Some(mixed)),
        (twin, Some(mixed)),
        (env.session, Some(mixed)),
        (kickoff, None),
        (other, None),
        (filed, Some(plans)),
    ] {
        assert_eq!(chats[&id]["folder_id"], json!(folder), "{}", chats[&id]);
    }

    // Titles, pins, and archiving change one chat or folder.
    env.change(json!({"op": "rename", "kind": "chat", "id": team, "title": "Lobby"}))
        .await;
    env.change(json!({"op": "pin", "id": kickoff, "pinned": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "chat", "id": team, "archived": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "folder", "id": plans, "archived": true}))
        .await;
    let chats = env.chats().await;
    assert_eq!(chats[&kickoff]["pinned"], json!(true));
    assert_eq!(chats[&team]["title"], json!("Lobby"));
    assert_eq!(chats[&twin]["title"], json!("Team room"));
    assert_eq!(chats[&team]["archived"], json!(true));
    assert_eq!(chats[&twin]["archived"], json!(false));
    assert_eq!(chats[&filed]["archived"], json!(false));
    assert_eq!(env.folders().await[&plans]["archived"], json!(true));

    // Each chat keeps its own history: a turn in one sees nothing said in
    // another. A rename keeps the title as given, so that `New chat` goes
    // on showing the first message.
    env.change(json!({"op": "rename", "kind": "chat", "id": other, "title": "New chat"}))
        .await;
    let turn = env.say(other, "  Plan the   offsite  marker-7c1e").await;
    assert_eq!(ending(&turn), "assistant");
    assert_eq!(env.activity(team).await, 0);
    assert_eq!(env.activity(twin).await, 0);
    assert_eq!(
        ending(&env.say(team, "what was planned?").await),
        "assistant"
    );
    assert!(!env.prompt("alpha").contains("marker-7c1e"));
    let chats = env.chats().await;
    assert_eq!(
        chats[&other]["title"],
        json!("Plan the offsite marker-7c1e")
    );
    for id in [other, team] {
        assert_eq!(chats[&id]["activity"], json!(env.activity(id).await));
        assert!(env.activity(id).await > 0);
    }
    env.finish().await;
}

/// Chats and folders share one order: a reorder places one item before or
/// after another, moves nothing between folders, and is kept for every
/// device; items added later lead, the newest first, until moved. A reorder
/// naming no item, or the item itself, is `invalid` and changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn chats_and_folders_reorder_together_and_stay_ordered() {
    let env = Env::start().await;
    let a = env.bot;
    let main = env.session;
    let (b, _) = env.bot("Bea").await;
    let bea = env.order().await[0].1;
    let folder = env.folder("Work").await;
    let group = env.group(a, &[a, b], "Gee").await;
    let direct = env.direct(b, "Notes").await;
    env.file(main, Some(folder)).await;
    env.file(direct, Some(folder)).await;
    assert_eq!(
        env.order().await,
        [
            chat_item(direct),
            chat_item(group),
            folder_item(folder),
            chat_item(bea),
            chat_item(main),
        ]
    );

    let events = env.tree_events().await;
    env.reorder(("chat", main), ("chat", direct), false).await;
    env.reorder(("folder", folder), ("chat", direct), true)
        .await;
    env.reorder(("chat", group), ("folder", folder), false)
        .await;
    env.reorder(("chat", direct), ("chat", bea), true).await;
    assert_eq!(env.tree_events().await, events + 4);
    let ordered = [
        chat_item(main),
        chat_item(group),
        folder_item(folder),
        chat_item(bea),
        chat_item(direct),
    ];
    assert_eq!(env.order().await, ordered);
    let chats = env.chats().await;
    for (id, place) in [(main, Some(folder)), (direct, Some(folder)), (group, None)] {
        assert_eq!(chats[&id]["folder_id"], json!(place), "{}", chats[&id]);
    }

    assert_eq!(order_of(&env.reopened_tree().await), ordered);

    // New items lead and move like any other.
    let later = env.folder("Later").await;
    let newest = env.group(a, &[a, b], "Newest").await;
    let mut expected = vec![chat_item(newest), folder_item(later)];
    expected.extend(ordered);
    assert_eq!(env.order().await, expected);
    env.reorder(("folder", later), ("chat", direct), true).await;
    let ordered = [
        chat_item(newest),
        chat_item(main),
        chat_item(group),
        folder_item(folder),
        chat_item(bea),
        chat_item(direct),
        folder_item(later),
    ];
    assert_eq!(env.order().await, ordered);
    // Every other change keeps the place.
    env.change(json!({"op": "rename", "kind": "chat", "id": group, "title": "Gee two"}))
        .await;
    env.change(json!({"op": "pin", "id": bea, "pinned": true}))
        .await;
    env.change(json!({"op": "archive", "kind": "folder", "id": folder, "archived": true}))
        .await;
    env.file(direct, None).await;
    assert_eq!(env.order().await, ordered);

    let before = env.tree().await;
    let events = env.tree_events().await;
    let missing = i64::from(i32::MAX);
    // Chat and folder IDs count apart; there are fewer folders, so the
    // newest chat's ID is no folder's.
    assert!(newest > later);
    for body in [
        // The item itself.
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "chat", "target_id": main, "after": true}),
        json!({"op": "reorder", "kind": "folder", "id": folder, "target_kind": "folder", "target_id": folder, "after": false}),
        // No such item.
        json!({"op": "reorder", "kind": "chat", "id": missing, "target_kind": "chat", "target_id": main, "after": true}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "folder", "target_id": missing, "after": true}),
        json!({"op": "reorder", "kind": "folder", "id": newest, "target_kind": "chat", "target_id": main, "after": true}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "folder", "target_id": newest, "after": true}),
        // Malformed, or the bots and groups of an earlier release.
        json!({"op": "reorder", "kind": "bot", "id": a, "target_kind": "bot", "target_id": b, "after": true}),
        json!({"op": "reorder", "kind": "group", "id": group, "target_kind": "chat", "target_id": main, "after": true}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "chat", "target_id": bea}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "chat", "target_id": bea, "after": null}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "chat", "target_id": bea, "after": "yes"}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_id": bea, "after": true}),
        json!({"op": "reorder", "kind": "chat", "id": main.to_string(), "target_kind": "chat", "target_id": bea, "after": true}),
        json!({"op": "reorder", "kind": "chat", "id": main, "target_kind": "chat", "target_id": bea, "after": true, "folder_id": null}),
        json!({"op": "reorder", "order": [{"kind": "chat", "id": main}]}),
    ] {
        env.refused(body).await;
    }
    assert_eq!(env.tree().await, before, "nothing refused changed the tree");
    assert_eq!(env.tree_events().await, events, "nor emitted an event");
    env.finish().await;
}

/// Shared rooms can be filed and ordered alongside bot groups, but not
/// edited as bot chats. IDs can coincide across all three kinds.
#[tokio::test(flavor = "multi_thread")]
async fn shared_rooms_reorder_with_folders_and_bot_groups_across_devices() {
    let env = Env::start().await;
    let (bot, primary) = env.bot("Bea").await;
    let group = env.group(env.bot, &[env.bot, bot], "Bots").await;
    let b = env.room("Second").await;
    let a = env.room("First").await;
    let folder = env.folder("Work").await;
    let tree = env.tree().await;
    let rooms = by_id(&tree["rooms"]);
    let room = |id| ("room".to_owned(), id);
    let key = |public: &Value| {
        rooms
            .iter()
            .find_map(|(&id, row)| (row["room_id"] == *public).then_some(id))
            .expect("shared room in tree")
    };
    let first = key(&a);
    let second = key(&b);
    assert_eq!(second, folder);
    assert_eq!(second, env.session);
    assert_eq!(first, primary);
    let mut ordered = [
        folder_item(folder),
        room(first),
        room(second),
        chat_item(group),
        chat_item(primary),
        chat_item(env.session),
    ];
    assert_eq!(order_of(&tree), ordered);
    let events = env.tree_events().await;
    env.reorder(("room", first), ("folder", folder), false)
        .await;
    ordered.swap(0, 1);
    assert_eq!(order_of(&env.reopened_tree().await), ordered);
    env.reorder(("folder", folder), ("room", second), true)
        .await;
    ordered.swap(1, 2);
    assert_eq!(env.order().await, ordered);
    env.reorder(("room", second), ("room", first), false).await;
    env.reorder(("chat", group), ("room", first), false).await;
    let before = env.tree().await;
    assert_eq!(
        order_of(&before),
        [
            room(second),
            chat_item(group),
            room(first),
            folder_item(folder),
            chat_item(primary),
            chat_item(env.session),
        ]
    );
    assert_eq!(before["rooms"], tree["rooms"]);
    assert_eq!(before["chats"], tree["chats"]);
    assert_eq!(env.tree_events().await, events + 4);

    for body in [
        json!({"op":"reorder", "kind":"room", "id":first, "target_kind":"room", "target_id":first, "after":true}),
        json!({"op":"reorder", "kind":"room", "id":group, "target_kind":"folder", "target_id":folder, "after":false}),
        json!({"op":"reorder", "kind":"chat", "id":group, "target_kind":"room", "target_id":group, "after":true}),
        json!({"op":"move", "kind":"room", "id":group, "folder_id":folder}),
        json!({"op":"move", "kind":"room", "id":first, "folder_id":group}),
        json!({"op":"move", "kind":"room", "id":a, "folder_id":folder}),
        json!({"op":"move", "kind":"room", "id":0, "folder_id":folder}),
        json!({"op":"move", "kind":"room", "id":first, "folder_id":-1}),
        json!({"op":"move", "kind":"room", "id":first}),
        json!({"op":"rename", "kind":"room", "id":first, "title":"Private"}),
        json!({"op":"archive", "kind":"room", "id":first, "archived":true}),
        json!({"op":"pin", "kind":"room", "id":first, "pinned":true}),
    ] {
        env.refused(body).await;
    }
    assert_eq!(env.tree().await, before);
    assert_eq!(env.tree_events().await, events + 4);

    let inner = env.folder("Projects").await;
    env.change(json!({"op":"move","kind":"folder","id":inner,"folder_id":folder}))
        .await;
    env.file(group, Some(inner)).await;
    let place = |id: i64, parent: Option<i64>| json!({"op":"move","kind":"room","id":id,"folder_id":parent});
    let events = env.tree_events().await;
    assert_eq!(env.change(place(first, Some(folder))).await, first);
    assert_eq!(
        by_id(&env.tree().await["rooms"])[&first]["folder_id"],
        folder
    );
    assert_eq!(env.change(place(second, Some(inner))).await, second);
    assert_eq!(env.change(place(first, Some(inner))).await, first);
    env.reorder(("room", first), ("chat", group), false).await;
    env.reorder(("room", second), ("chat", group), true).await;
    assert_eq!(env.tree_events().await, events + 5);

    let nested = env.reopened_tree().await;
    let filed = by_id(&nested["rooms"]);
    assert_eq!(
        filed[&first],
        json!({"id":first,"room_id":a,"folder_id":inner})
    );
    assert_eq!(
        filed[&second],
        json!({"id":second,"room_id":b,"folder_id":inner})
    );
    assert_eq!(by_id(&nested["chats"])[&group]["folder_id"], inner);
    assert_eq!(
        order_of(&nested),
        [
            folder_item(inner),
            room(first),
            chat_item(group),
            room(second),
            folder_item(folder),
            chat_item(primary),
            chat_item(env.session),
        ]
    );

    assert_eq!(env.change(place(first, None)).await, first);
    assert_eq!(env.change(place(second, None)).await, second);
    env.reorder(("room", second), ("folder", folder), true)
        .await;
    let loose = env.reopened_tree().await;
    assert_eq!(loose["rooms"], tree["rooms"]);
    assert_eq!(
        order_of(&loose),
        [
            folder_item(inner),
            room(first),
            chat_item(group),
            folder_item(folder),
            room(second),
            chat_item(primary),
            chat_item(env.session),
        ]
    );
    env.finish().await;
}

/// A chat that only holds a channel conversation is unknown to every
/// device: neither the list, archived chats included, nor any change or
/// message reaches it, and it takes no place from other chats. A channel
/// message in a listed chat does not count as its activity.
#[tokio::test(flavor = "multi_thread")]
async fn chats_holding_only_channel_messages_stay_out_of_the_list() {
    let env = Env::start().await;
    let notes = env.direct(env.bot, "Notes").await;
    let plans = env.direct(env.bot, "Plans").await;
    let folder = env.folder("Work").await;
    env.say(notes, "hello").await;
    let used = env.activity(notes).await;
    let before = env.tree().await;

    let mut hidden = Vec::new();
    for archived in [false, true] {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, title, archived, channel_only) \
             VALUES ($1, false, 'Slack thread', $2, true) RETURNING id",
        )
        .bind(env.bot)
        .bind(archived)
        .fetch_one(&env.pool)
        .await
        .expect("add a channel chat");
        hidden.push(id);
    }
    for session in hidden.iter().copied().chain([env.session, notes, plans]) {
        let event = v1::Event {
            kind: "channel".to_owned(),
            bot_id: env.bot,
            session_id: session,
            text: "slack 1 in U1\nhi".to_owned(),
            ..v1::Event::default()
        };
        env.events
            .append(env.device, event)
            .await
            .expect("store a channel message");
    }
    assert_eq!(env.tree().await, before);
    let chats = env.chats().await;
    assert_eq!(chats[&notes]["activity"], json!(used));
    assert_eq!(chats[&plans]["activity"], json!(0));
    assert_eq!(chats[&env.session]["activity"], json!(0));

    let latest = env.latest().await;
    for &id in &hidden {
        for body in [
            json!({"op": "rename", "kind": "chat", "id": id, "title": "Mine"}),
            json!({"op": "move", "kind": "chat", "id": id, "folder_id": folder}),
            json!({"op": "pin", "id": id, "pinned": true}),
            json!({"op": "archive", "kind": "chat", "id": id, "archived": false}),
            json!({"op": "reorder", "kind": "chat", "id": id, "target_kind": "chat", "target_id": notes, "after": true}),
            json!({"op": "reorder", "kind": "chat", "id": notes, "target_kind": "chat", "target_id": id, "after": true}),
        ] {
            env.refused(body).await;
        }
        assert_eq!(env.send(id, "hello").await, Err(Fault::Invalid));
        assert_eq!(
            env.queue(id, "hello").await.expect("join"),
            Err(Fault::Invalid)
        );
        assert_eq!(
            env.chat.session_bot(env.device, id).await,
            Err(Fault::Invalid)
        );
        assert_eq!(
            env.chat.cancel(env.device, id, 1).await,
            Err(Fault::Invalid)
        );
    }
    assert_eq!(env.latest().await, latest, "nothing refused was stored");
    assert_eq!(env.tree().await, before);

    // Listed chats still move and are made, however many are hidden.
    sqlx::query(
        "INSERT INTO croffle.sessions (bot_id, is_primary, channel_only) \
         SELECT $1, false, true FROM generate_series(1, 4096)",
    )
    .bind(env.bot)
    .execute(&env.pool)
    .await
    .expect("add many channel chats");
    env.reorder(("chat", notes), ("folder", folder), false)
        .await;
    let last = env.direct(env.bot, "Last").await;
    assert_eq!(
        env.order().await,
        [
            chat_item(last),
            chat_item(notes),
            folder_item(folder),
            chat_item(plans),
            chat_item(env.session),
        ]
    );
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM croffle.events WHERE kind = 'channel' AND session_id = ANY ($1)",
    )
    .bind(&hidden)
    .fetch_one(&env.pool)
    .await
    .expect("count the messages");
    assert_eq!(kept, 2, "the engine keeps the conversations");
    env.finish().await;
}

/// The upgrades from the first explorer to the flat list lose no chat,
/// folder, or history. Migration `0032` gave each group its own copy of the
/// folders groups once shared, with its chat inside; `0039` puts every
/// folder side by side, one below an archived folder being archived itself.
/// Titles, pins, and archive marks are kept, the first chat of a group with
/// the automatic title takes the group's, and the order is the one the
/// roots had, each with its folders before its chats.
#[tokio::test(flavor = "multi_thread")]
async fn the_upgrade_flattens_the_folders_of_bots_and_groups() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(BEFORE_CHAT_ROOTS, pool.raw())
        .await
        .expect("migrate to before chat roots");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![7_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("insert a legacy device");
    let bot = |name: &'static str, default: Option<bool>| {
        let pool = pool.clone();
        async move {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, is_default, created_by) VALUES ($1, $2, $3) \
                 RETURNING id",
            )
            .bind(name)
            .bind(default)
            .bind(device)
            .fetch_one(&pool)
            .await
            .expect("insert a legacy bot");
            let session: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("insert a legacy primary chat");
            (id, session)
        }
    };
    let (a, a_session) = bot("Croffle", Some(true)).await;
    let (b, b_session) = bot("Bea", None).await;
    let folder = |bot: Option<i64>, title: &'static str, parent: Option<i64>, archived: bool| {
        let pool = pool.clone();
        async move {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.chat_folders (bot_id, title, parent_id, archived) \
                 VALUES ($1, $2, $3, $4) RETURNING id",
            )
            .bind(bot)
            .bind(title)
            .bind(parent)
            .bind(archived)
            .fetch_one(&pool)
            .await
            .expect("insert a legacy folder");
            id
        }
    };
    let chat = |members: Vec<i64>, title: &'static str, folder: Option<i64>, pinned: bool| {
        let pool = pool.clone();
        async move {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.sessions \
                 (bot_id, is_primary, members, title, folder_id, pinned, archived) \
                 VALUES ($1, false, $2, $3, $4, $5, $5) RETURNING id",
            )
            .bind(a)
            .bind(&members)
            .bind(title)
            .bind(folder)
            .bind(pinned)
            .fetch_one(&pool)
            .await
            .expect("insert a legacy chat");
            id
        }
    };
    // A bot's folder and direct chat, untouched.
    let work = folder(Some(a), "Work", None, false).await;
    let notes = chat(vec![], "Notes", Some(work), true).await;
    // Shared group folders: Teams/Q3 holds both twins, Teams/Solo one.
    let teams = folder(None, "Teams", None, true).await;
    let q3 = folder(None, "Q3", Some(teams), false).await;
    let solo = folder(None, "Solo", Some(teams), false).await;
    let empty = folder(None, "Empty", Some(q3), false).await;
    let loose = folder(None, "Loose", None, false).await;
    let first = chat(vec![a, b], "Pair", Some(q3), true).await;
    let second = chat(vec![a, b], "Pair too", Some(q3), false).await;
    let third = chat(vec![b, a], "Alone", Some(solo), false).await;
    let top = chat(vec![a, b], "Top", None, false).await;
    let messages = [
        (first, "first room"),
        (second, "second room"),
        (top, "top room"),
    ];
    for (session, text) in messages {
        sqlx::query(
            "INSERT INTO croffle.events (actor_id, kind, bot_id, session_id, approval_id, text) \
             VALUES ($1, 'user', 0, $2, 0, $3)",
        )
        .bind(device)
        .bind(session)
        .bind(text)
        .execute(&pool)
        .await
        .expect("insert a legacy message");
    }
    let history = "SELECT session_id, text, cursor FROM croffle.events ORDER BY cursor";
    let before: Vec<(i64, String, i64)> = sqlx::query_as(history)
        .fetch_all(&pool)
        .await
        .expect("read legacy history");

    db::migrator()
        .run_to(BEFORE_FLAT_CHATS, pool.raw())
        .await
        .expect("migrate to before the flat list");
    let crew: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members, title, group_title) \
         VALUES ($1, false, $2, 'General', 'Crew') RETURNING id",
    )
    .bind(a)
    .bind([a, b])
    .fetch_one(&pool)
    .await
    .expect("insert a group with the automatic title");
    sqlx::query(
        "INSERT INTO croffle.chat_roots (position, bot_id, group_id) \
         VALUES (0, NULL, $1), (1, $2, NULL)",
    )
    .bind(second)
    .bind(a)
    .execute(&pool)
    .await
    .expect("place two roots");

    db::migrate(&pool).await.expect("upgrade");
    let env = Env::on(db, pool, None).await;
    assert_eq!((env.bot, env.session), (a, a_session));
    let after: Vec<(i64, String, i64)> = sqlx::query_as(history)
        .fetch_all(&env.pool)
        .await
        .expect("read history");
    assert_eq!(after[..before.len()], before[..], "history is kept");

    let tree = env.tree().await;
    let chats = by_id(&tree["chats"]);
    let folders = by_id(&tree["folders"]);
    let mut kept = chat_row(notes, a, &[], "Notes", 0);
    kept["folder_id"] = json!(work);
    kept["pinned"] = json!(true);
    kept["archived"] = json!(true);
    assert_eq!(chats[&notes], kept);

    // Each group chat is titled as before, where it was, pinned and
    // archived alike, with its activity.
    let mut activity = BTreeMap::new();
    for id in [first, second, third, top] {
        activity.insert(id, env.activity(id).await);
    }
    assert_eq!(activity[&third], 0);
    assert!(activity[&top] > activity[&second] && activity[&second] > activity[&first]);
    assert!(activity[&first] > 0);
    let stored = env.after(0).await;
    let row = |id: i64, members: &[i64], title: &str, folder: Option<i64>, marked: bool| {
        let mut row = chat_row(id, a, members, title, activity[&id]);
        row["folder_id"] = json!(folder);
        row["pinned"] = json!(marked);
        row["archived"] = json!(marked);
        if let Some(event) = stored
            .iter()
            .find(|event| event.session_id == id && event.kind == "user")
        {
            row["last_message"] = message_row(event, &event.text);
        }
        row
    };
    assert_eq!(chats[&first], row(first, &[a, b], "Pair", Some(q3), true));
    assert_eq!(
        chats[&third],
        row(third, &[b, a], "Alone", Some(solo), false)
    );
    assert_eq!(chats[&top], row(top, &[a, b], "Top", None, false));
    assert_eq!(chats[&crew], chat_row(crew, a, &[a, b], "Crew", 0));
    // The second twin lies in its own copy of the folder the first keeps.
    let copy = chats[&second]["folder_id"].as_i64().expect("a folder");
    assert!(copy > loose, "{copy}");
    assert_eq!(
        chats[&second],
        row(second, &[a, b], "Pair too", Some(copy), false)
    );
    for (id, title, archived) in [
        (work, "Work", false),
        (loose, "Loose", false),
        (teams, "Teams", true),
        (q3, "Q3", true),
        (empty, "Empty", true),
        (solo, "Solo", true),
        (copy, "Q3", true),
    ] {
        assert_eq!(folders[&id], folder_row(id, title, archived));
    }
    // The other two are the copies of `Teams` above `copy` and `solo`, in
    // that order.
    let above: Vec<i64> = folders
        .iter()
        .filter(|(id, _)| **id > loose && **id != copy)
        .map(|(id, folder)| {
            assert_eq!(*folder, folder_row(*id, "Teams", true));
            *id
        })
        .collect();
    assert_eq!((folders.len(), above.len()), (9, 2), "{folders:?}");

    assert_eq!(
        order_of(&tree),
        [
            // The two placed roots,
            folder_item(copy),
            folder_item(above[0]),
            chat_item(second),
            folder_item(work),
            chat_item(a_session),
            chat_item(notes),
            // the other bot, and the other groups.
            chat_item(b_session),
            folder_item(empty),
            folder_item(loose),
            folder_item(q3),
            folder_item(teams),
            chat_item(first),
            folder_item(solo),
            folder_item(above[1]),
            chat_item(third),
            chat_item(top),
            chat_item(crew),
        ]
    );

    // The upgraded tree changes like a new one.
    env.file(second, Some(work)).await;
    env.file(notes, Some(q3)).await;
    let later = env.group(a, &[a, b], "Pair").await;
    assert_eq!(
        env.chats().await[&later],
        chat_row(later, a, &[a, b], "Pair", 0)
    );
    assert_eq!(env.order().await[0], chat_item(later));
    env.finish().await;
}

/// Group folders from before migration `0032` with no group chat at all,
/// which it hid, are folders like any other after the upgrade.
#[tokio::test(flavor = "multi_thread")]
async fn the_upgrade_shows_group_folders_from_before_any_group() {
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrator()
        .run_to(BEFORE_CHAT_ROOTS, pool.raw())
        .await
        .expect("migrate to before chat roots");
    let device: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
    )
    .bind(vec![8_u8; 32])
    .fetch_one(&pool)
    .await
    .expect("insert a legacy device");
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, is_default, created_by) VALUES ('Croffle', true, $1) \
         RETURNING id",
    )
    .bind(device)
    .fetch_one(&pool)
    .await
    .expect("insert a legacy bot");
    sqlx::query("INSERT INTO croffle.sessions (bot_id) VALUES ($1)")
        .bind(bot)
        .execute(&pool)
        .await
        .expect("insert a legacy primary chat");
    let teams: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_folders (title, archived) VALUES ('Teams', true) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert a legacy group folder");
    let inner: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_folders (title, parent_id) VALUES ('Inner', $1) RETURNING id",
    )
    .bind(teams)
    .fetch_one(&pool)
    .await
    .expect("insert a nested legacy group folder");

    db::migrate(&pool).await.expect("upgrade");
    let env = Env::on(db, pool, None).await;
    assert_eq!(env.bot, bot);
    assert_eq!(
        env.folders().await,
        BTreeMap::from([
            (teams, folder_row(teams, "Teams", true)),
            (inner, folder_row(inner, "Inner", true)),
        ])
    );
    let filed = env.direct(bot, "Inside").await;
    env.file(filed, Some(inner)).await;
    env.finish().await;
}

/// The tree routes need an active device key and a small JSON body.
#[tokio::test(flavor = "multi_thread")]
async fn tree_routes_need_an_active_device() {
    let harness = support::Harness::start().await;
    let addr = harness.addr();
    let (device, key) = crate::support::mcp::pair(&harness, Kind::Device).await;
    let unauthorized = r#"{"error":"unauthorized"}"#;
    let forbidden = r#"{"error":"forbidden"}"#;
    let body = json!({"op": "folder", "title": "Teams"}).to_string();

    support::get(addr, TREE)
        .await
        .assert_json(401, unauthorized);
    let unknown = format!("Authorization: Bearer {}", "0".repeat(64));
    support::request(addr, "GET", TREE, &[&unknown])
        .await
        .assert_json(401, unauthorized);
    support::request_with_body(addr, "POST", TREE, &[JSON], &body)
        .await
        .assert_json(401, unauthorized);

    let (_, node) = crate::support::mcp::pair(&harness, Kind::Node).await;
    let node = format!("Authorization: Bearer {node}");
    support::request(addr, "GET", TREE, &[&node])
        .await
        .assert_json(403, forbidden);
    support::request_with_body(addr, "POST", TREE, &[JSON, &node], &body)
        .await
        .assert_json(403, forbidden);

    let bearer = format!("Authorization: Bearer {key}");
    support::raw_request_with_body(addr, "POST", TREE, &[&bearer], &body)
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    let query = format!("{TREE}?x=1");
    support::raw_request(addr, "GET", &query, &[&bearer])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    support::raw_request_with_body(addr, "POST", &query, &[JSON, &bearer], &body)
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    let foreign = "Origin: https://attacker.example.com";
    support::request(addr, "GET", TREE, &[&bearer, foreign])
        .await
        .assert_json(403, forbidden);
    support::request_with_body(addr, "POST", TREE, &[JSON, &bearer, foreign], &body)
        .await
        .assert_json(403, forbidden);
    support::raw_request(addr, "PUT", TREE, &[&bearer])
        .await
        .assert_json(404, r#"{"error":"not_found"}"#);
    let oversized = json!({"op": "folder", "title": "x".repeat(5000)});
    support::request_with_body(addr, "POST", TREE, &[JSON, &bearer], &oversized.to_string())
        .await
        .assert_json(413, r#"{"error":"payload_too_large"}"#);
    let response = support::request(addr, "GET", TREE, &[&bearer]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let tree: Value = serde_json::from_str(&response.body).expect("JSON tree");
    assert_eq!(tree, json!({"chats": [], "folders": [], "order": []}));
    assert_eq!(Events::new(harness.pool.clone()).latest().await, Ok(0));

    Auth::new(harness.pool.clone())
        .revoke(device)
        .await
        .expect("revoke the device");
    support::request(addr, "GET", TREE, &[&bearer])
        .await
        .assert_json(401, unauthorized);
    support::request_with_body(addr, "POST", TREE, &[JSON, &bearer], &body)
        .await
        .assert_json(401, unauthorized);
    harness.finish().await;
}

/// A chat titled `New chat` reads its first message as title, with
/// whitespace collapsed and at most 80 characters, until it is renamed;
/// other titles stay. Activity is the chat's latest event but its creation.
#[tokio::test(flavor = "multi_thread")]
async fn untitled_chats_read_their_first_message_and_activity_follows_events() {
    let env = Env::start().await;
    let fresh = env.direct(env.bot, "New chat").await;
    let long = env.direct(env.bot, "New chat").await;
    let named = env.direct(env.bot, "Notes").await;
    let renamed = env.direct(env.bot, "New chat").await;
    let chats = env.chats().await;
    assert_eq!(chats[&fresh], chat_row(fresh, env.bot, &[], "New chat", 0));
    // A rename ends the automatic title, which would replace the first
    // message.
    for id in [fresh, long] {
        env.change(json!({"op": "rename", "kind": "chat", "id": id, "title": "New chat"}))
            .await;
    }

    assert_eq!(
        ending(&env.say(fresh, "  Plan   the\nlaunch party  ").await),
        "assistant"
    );
    let later = env.say(fresh, "a later message").await;
    let text = "word ".repeat(40);
    env.say(long, &text).await;
    env.say(named, "not a title").await;
    env.change(json!({"op": "rename", "kind": "chat", "id": renamed, "title": "Mine"}))
        .await;
    env.say(renamed, "not a title either").await;
    env.say(env.session, "the primary chat stays General").await;

    let chats = env.chats().await;
    let mut row = chat_row(
        fresh,
        env.bot,
        &[],
        "Plan the launch party",
        env.activity(fresh).await,
    );
    row["last_message"] = message_row(of_kind(&later, "assistant")[0], "Hello from alpha");
    assert_eq!(chats[&fresh], row);
    let title = chats[&long]["title"].as_str().expect("title");
    assert!((1..=80).contains(&title.chars().count()), "{title:?}");
    assert!(
        text.starts_with(title.trim_end_matches('…').trim_end()),
        "{title:?}"
    );
    assert_eq!(chats[&named]["title"], "Notes");
    assert_eq!(chats[&renamed]["title"], "Mine");
    assert_eq!(chats[&env.session]["title"], "General");
    for (id, chat) in &chats {
        assert_eq!(chat["activity"], json!(env.activity(*id).await), "{chat}");
    }
    env.finish().await;
}

/// Group prose resolves the longest exact name or numeric alias anywhere,
/// including after Korean and before punctuation, without trimming text.
/// Unknown leading mentions refuse the message; unknown inline ones do not.
/// Every event of a turn names the bot that answers it. A model choice for
/// a message is refused in a group, sent or queued, and stores nothing.
#[tokio::test(flavor = "multi_thread")]
async fn group_messages_go_to_the_lead_or_the_one_named_participant() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let (bea_two, _) = env.bot("Bea Two").await;
    let (dup, _) = env.bot("Dup").await;
    let (dup_too, _) = env.bot("Dup").await;
    let room = env
        .group(lead, &[lead, bea, bea_two, dup, dup_too], "Team")
        .await;

    for (text, answering) in [
        ("Morning, all".to_owned(), lead),
        ("@Bea Two can you check?".to_owned(), bea_two),
        ("  @Bea\tplease summarize".to_owned(), bea),
        ("@Bea".to_owned(), bea),
        (format!("@#{dup_too} which one are you?"), dup_too),
        (format!("@#{lead}"), lead),
        ("tell @Bea later".to_owned(), bea),
        ("앞말@Bea, later".to_owned(), bea),
        ("tell @Unknown then @Bea.".to_owned(), bea),
        ("tell @Bea.example.com later".to_owned(), lead),
        ("@Bea prose /run echo @Bea".to_owned(), bea),
    ] {
        let turn = env.say(room, &text).await;
        assert_eq!(ending(&turn), "assistant", "{text:?}: {turn:?}");
        assert!(
            turn.iter().all(|event| event.bot_id == answering),
            "{text:?}: {turn:?}"
        );
        let users = of_kind(&turn, "user");
        assert_eq!(users.len(), 1, "{turn:?}");
        assert_eq!(users[0].text, text, "stored verbatim");
        assert!(of_kind(&turn, "approval_requested").is_empty(), "{turn:?}");
        let prompt = env.prompt("alpha");
        let (lines, asked) = group_block(&prompt);
        assert_eq!(asked, text);
        assert_eq!(lines[0]["you"]["id"], json!(answering), "{prompt}");
    }

    let before = env.latest().await;
    for text in [
        "@Nobody hi".to_owned(),
        "@Dup which one?".to_owned(),
        "@Beatrice hi".to_owned(),
        "@bea hi".to_owned(),
        "@ hi".to_owned(),
        "@".to_owned(),
        format!("@#{} hi", i64::from(i32::MAX)),
        format!("@#{bea}x hi"),
    ] {
        assert_eq!(env.send(room, &text).await, Err(Fault::Invalid), "{text:?}");
        let ticket = env.chat.queue(room).expect("a place in line");
        assert_eq!(
            env.chat
                .send_queued(ticket, env.device, &text, None, &Channels::default())
                .await,
            Err(Fault::Invalid),
            "{text:?}"
        );
    }
    let runs = env.fakes.tuning("claude").len();
    let channels = Channels::default();
    for model in [
        ModelOverride::new("claude", "claude-fake-1", Some("low"), false, None, None),
        ModelOverride::new("claude", "", Some("low"), true, None, None),
        ModelOverride::new("claude", "", None, false, None, Some(1)),
    ] {
        let model = Some(model.as_ref().expect("valid override"));
        for text in ["Tuned, lead", "@Bea tuned", "@all tuned", "/run ls"] {
            let sent = env
                .chat
                .send(env.device, room, text, model, &channels)
                .await;
            assert_eq!(sent, Err(Fault::Invalid), "{text}");
            let ticket = env.chat.queue(room).expect("a place in line");
            let queued = env
                .chat
                .send_queued(ticket, env.device, text, model, &channels)
                .await;
            assert_eq!(queued, Err(Fault::Invalid), "{text}");
        }
    }
    assert_eq!(env.latest().await, before, "nothing refused was stored");
    assert_eq!(env.fakes.tuning("claude").len(), runs, "no run started");

    // A direct chat refuses no mention: one that names nobody is text.
    let turn = env.say(env.session, "@Nobody hi").await;
    assert_eq!(ending(&turn), "assistant");
    assert!(turn.iter().all(|event| event.bot_id == lead), "{turn:?}");
    env.finish().await;
}

/// A node action typed in a group is the answering bot's, as in its direct
/// chat: the text after a leading `@` name is parsed, the message is
/// stored verbatim as that bot's, and that bot's approval policy decides
/// it, sent or queued. The approval and its decision carry that bot, and
/// an approved action dispatches the command without the name. A risky
/// tool call of a member's turn waits on the member's policy the same way,
/// while the lead's runs under the fallback.
#[tokio::test(flavor = "multi_thread")]
async fn group_actions_follow_the_answering_bots_approval_policy() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    crate::support::approvals::store_approvals(
        &env.pool,
        env.device,
        bea,
        &["commands", "computer"],
    )
    .await;
    let channels = Channels::default();
    let dispatched = |bot_id: i64| -> Result<Option<Action>, Fault> {
        Ok(Some(Action {
            session_id: room,
            bot_id,
            text: RISKY.to_owned(),
        }))
    };
    let rows = |events: &[v1::Event]| -> Vec<(String, i64, String)> {
        events
            .iter()
            .map(|event| entry(&event.kind, event.bot_id, &event.text))
            .collect()
    };

    // The lead has no policy: the automatic fallback dispatches it.
    let before = env.latest().await;
    assert_eq!(
        env.chat
            .send(env.device, room, RISKY, None, &channels)
            .await,
        dispatched(lead)
    );
    assert_eq!(
        rows(&in_session(env.after(before).await, room)),
        [entry("user", lead, RISKY)]
    );

    // Bea's policy holds it, sent or queued, for a device's decision.
    let addressed = format!("@Bea {RISKY}");
    let mut held = Vec::new();
    for queued in [false, true] {
        let before = env.latest().await;
        let sent = if queued {
            let ticket = env.chat.queue(room).expect("a place in line");
            env.chat
                .send_queued(ticket, env.device, &addressed, None, &channels)
                .await
        } else {
            env.chat
                .send(env.device, room, &addressed, None, &channels)
                .await
        };
        assert_eq!(sent, Ok(None));
        let events = in_session(env.after(before).await, room);
        assert_eq!(
            rows(&events),
            [
                entry("user", bea, &addressed),
                entry("approval_requested", bea, RISKY),
            ]
        );
        let approval = of_kind(&events, "approval_requested")[0].approval_id;
        let action: String =
            sqlx::query_scalar("SELECT action FROM croffle.approvals WHERE id = $1")
                .bind(approval)
                .fetch_one(&env.pool)
                .await
                .expect("read approval");
        assert_eq!(action, RISKY);
        held.push(approval);
    }
    let before = env.latest().await;
    assert_eq!(
        env.chat.decide(env.device, held[0], true).await,
        dispatched(bea)
    );
    assert_eq!(env.chat.decide(env.device, held[1], false).await, Ok(None));
    let decided = in_session(env.after(before).await, room);
    assert_eq!(
        decided
            .iter()
            .map(|event| (event.kind.as_str(), event.bot_id))
            .collect::<Vec<_>>(),
        [("approval_approved", bea), ("approval_denied", bea)]
    );

    // A risky tool call of Bea's turn waits on Bea's policy.
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[RISKY.to_owned()]);
    let start = env.latest().await;
    let task = env.queue(room, "@Bea clean up");
    let waiting = env
        .wait_until(start, room, |events| {
            !of_kind(events, "approval_requested").is_empty()
        })
        .await;
    let requested = of_kind(&waiting, "approval_requested")[0];
    assert_eq!((requested.bot_id, requested.text.as_str()), (bea, RISKY));
    let ai_turn: Option<i64> =
        sqlx::query_scalar("SELECT ai_turn FROM croffle.approvals WHERE id = $1")
            .bind(requested.approval_id)
            .fetch_one(&env.pool)
            .await
            .expect("read approval");
    assert_eq!(ai_turn, Some(of_kind(&waiting, "ai_started")[0].cursor));
    assert_eq!(
        env.chat
            .decide(env.device, requested.approval_id, false)
            .await,
        Ok(None)
    );
    assert_eq!(task.await.expect("join"), Ok(()));
    assert_eq!(env.answers("alpha"), [fault("forbidden")]);
    let turn = in_session(env.after(start).await, room);
    assert_eq!(ending(&turn), "assistant", "{turn:?}");
    assert!(turn.iter().all(|event| event.bot_id == bea), "{turn:?}");
    assert_eq!(of_kind(&turn, "approval_denied").len(), 1, "{turn:?}");

    // The lead's own call runs at once.
    env.fakes.actions(&[RISKY.to_owned()]);
    let turn = env.say(room, "clean up").await;
    assert_eq!(ending(&turn), "assistant", "{turn:?}");
    assert!(turn.iter().all(|event| event.bot_id == lead), "{turn:?}");
    assert!(of_kind(&turn, "approval_requested").is_empty(), "{turn:?}");
    assert_eq!(
        tool_log(&turn).first(),
        Some(&("ai_tool", r#"/shell command {"programs":["rm"]}"#))
    );
    assert_eq!(env.answers("alpha").len(), 1);
    // Only the lead has automatic Computer use in this room.
    assert_eq!(env.fakes.lines("web-claude-alpha"), ["disabled", "live"]);
    env.finish().await;
}

/// The room context tells how many images each message had, also when it had
/// no text: a reply those its own bot showed in that turn, never another
/// bot's or an earlier turn's.
#[tokio::test(flavor = "multi_thread")]
async fn group_turns_are_told_how_many_images_a_message_had() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    for (bot, kind, text, image_count) in [
        (lead, "user", "", 2),
        (lead, "ai_started", "", 0),
        (lead, "assistant_images", "two cats", 1),
        (lead, "assistant_images", "", 3),
        (lead, "assistant", "", 0),
        (lead, "user", "and now?", 0),
        (lead, "ai_started", "", 0),
        (bea, "ai_started", "", 0),
        (lead, "assistant_images", "", 1),
        (bea, "assistant", "Nice.", 0),
        (lead, "assistant", "Here.", 0),
        // Neither text nor images: no message.
        (lead, "ai_started", "", 0),
        (lead, "assistant", "", 0),
    ] {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: room,
            text: text.to_owned(),
            image_count,
            ..v1::Event::default()
        };
        env.events.append(env.device, event).await.expect("append");
    }

    let turn = env.say(room, "what did you show?").await;
    assert_eq!(ending(&turn), "assistant", "{turn:?}");
    let prompt = env.prompt("alpha");
    let (lines, _) = group_block(&prompt);
    let told: Vec<_> = lines
        .iter()
        .filter(|line| line.get("speaker").is_some())
        .map(|line| (&line["speaker"], &line["text"], line.get("images")))
        .collect();
    assert_eq!(
        told,
        [
            (&json!("user"), &json!(""), Some(&json!(2))),
            (&json!("croffle"), &json!(""), Some(&json!(4))),
            (&json!("user"), &json!("and now?"), None),
            (&json!("Bea"), &json!("Nice."), None),
            (&json!("croffle"), &json!("Here."), Some(&json!(1))),
        ],
        "{prompt}"
    );
    env.finish().await;
}

/// A group turn on an account the participants share sees the room's own
/// transcript with its speakers and its bot's SOUL and gets the memory
/// skill and the channel helper like any turn, but never a direct chat,
/// MEMORY, the user's USER profile, or a provider session; the direct
/// chat resumes its own session without the room but with the profile,
/// and the idle review reviews direct chats only, without the profile.
#[tokio::test(flavor = "multi_thread")]
async fn group_turns_see_the_room_and_nothing_private() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let direct = env
        .say(env.session, "direct-secret-marker is my locker code")
        .await;
    assert_eq!(ending(&direct), "assistant");
    env.remember(lead, "memory-secret-marker of the lead").await;
    env.remember(bea, "memory-secret-marker of Bea").await;
    let identity = "Bea answers in short haiku.";
    env.identify(bea, identity).await;
    env.profile(lead, PROFILE).await;
    let sessions = env.provider_sessions().await;
    assert_eq!(sessions.len(), 1, "{sessions:?}");

    let room = env.group(lead, &[lead, bea], "Pair").await;
    let opener = env.say(room, "Room opener from the user").await;
    assert_eq!(ending(&opener), "assistant");
    let asked = "@Bea what did croffle say?";
    let _ = std::fs::remove_file(env.fakes.rec().join("skill-claude-alpha"));
    let turn = env.say(room, asked).await;
    assert_eq!(ending(&turn), "assistant");
    assert!(turn.iter().all(|event| event.bot_id == bea), "{turn:?}");

    let prompt = env.prompt("alpha");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, asked);
    assert_eq!(lines[0]["you"]["id"], json!(bea), "{prompt}");
    assert_eq!(lines[0]["you"]["name"], json!("Bea"), "{prompt}");
    assert_eq!(lines[0]["you"]["soul"], json!(identity), "{prompt}");
    let participants = lines
        .iter()
        .find_map(|line| line.get("participants"))
        .expect("participants");
    assert_eq!(
        participants,
        &json!([{"id": lead, "name": "croffle"}, {"id": bea, "name": "Bea"}])
    );
    assert_eq!(
        transcript(&lines),
        [
            said("user", "Room opener from the user"),
            said("croffle", "Hello from alpha"),
        ]
    );
    let reply = lines
        .iter()
        .find(|line| line["speaker"] == "croffle")
        .expect("the lead's reply");
    assert_eq!(reply["bot_id"], json!(lead));
    for private in [
        "direct-secret-marker",
        "memory-secret-marker",
        PROFILE_MARKER,
        "<croffle-context>",
    ] {
        assert!(!prompt.contains(private), "{private}: {prompt}");
    }
    let guidance = env.fakes.record("skill-claude-alpha");
    assert!(guidance.contains(MEMORY_SKILL.trim()), "{guidance}");
    assert!(!guidance.contains("memory-secret-marker"), "{guidance}");
    assert!(!guidance.contains(PROFILE_MARKER), "{guidance}");
    let helper = env.fakes.env("claude", "alpha");
    assert!(
        helper
            .iter()
            .any(|(key, _)| key == "CROFFLE_HELPER_SESSION"),
        "{helper:?}"
    );
    let argv = env.fakes.lines("argv-claude-alpha");
    assert!(
        argv.iter().all(|arg| !arg.starts_with("--resume")),
        "{argv:?}"
    );
    assert!(
        argv.iter().any(|arg| arg == "--no-session-persistence"),
        "{argv:?}"
    );
    assert_eq!(
        env.fakes.lines("threads-claude").last().map(String::as_str),
        Some(format!("alpha start {CLAUDE_ALPHA} -").as_str())
    );
    assert_eq!(
        env.provider_sessions().await,
        sessions,
        "no group session kept"
    );

    // The direct chat goes on in its own provider session, without the room.
    let back = env.say(env.session, "back to the direct chat").await;
    assert_eq!(ending(&back), "assistant");
    assert_eq!(
        env.fakes.lines("threads-claude").last().map(String::as_str),
        Some(format!("alpha resume {CLAUDE_ALPHA} -").as_str())
    );
    let prompt = env.prompt("alpha");
    assert!(!prompt.contains("Room opener"), "{prompt}");
    assert!(!prompt.contains("<croffle-group>"), "{prompt}");
    assert!(
        prompt.starts_with("<croffle-context>\n") && prompt.contains(PROFILE),
        "the changed profile reaches the direct chat: {prompt}"
    );

    // Only the lead's direct chat is reviewed; Bea answered only the room.
    assert_eq!(
        idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await,
        Ok(1)
    );
    let reviews = env.fakes.lines("review-claude-alpha");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(
        reviews[0].contains("back to the direct chat"),
        "{}",
        reviews[0]
    );
    for left in ["Room opener", "what did croffle say", PROFILE_MARKER] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }
    env.finish().await;
}

/// A group turn has every `croffle` tool action of the bot that answers it,
/// as that bot: node actions, channel commands, its documents, tasks,
/// schedules, skills, nodes, and other bots answer and log just as in
/// that bot's direct chat, never another bot's documents, and its
/// tasks, skills, and skill index stay its own in the room. Only
/// `/history` reads the whole room with every speaker; direct `/history`
/// reads only its own chat, never another direct chat of the bot or a
/// room.
#[tokio::test(flavor = "multi_thread")]
async fn group_turns_act_as_the_answering_bot_and_history_stays_in_its_chat() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, bea_session) = env.bot("Bea").await;
    let (lead_soul, lead_memory) = env.context_of(lead).await;
    let (bea_soul, bea_memory) = env.context_of(bea).await;
    let side = env.direct(lead, "Side").await;
    let primary = env
        .say(env.session, "primary-marker in the main chat")
        .await;
    env.say(side, "side-marker in a second chat").await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    let opener = env.say(room, "room-marker from the user").await;
    let lead_reply = of_kind(&opener, "assistant")[0].cursor;
    let mention = env.say(room, "@Bea room-marker for Bea").await;
    let bea_reply = of_kind(&mention, "assistant")[0].cursor;

    let context = format!("/doc {}", json!({"op": "context"}));
    let actions = [
        "/run ls".to_owned(),
        "/read notes.txt".to_owned(),
        format!("/task {}", json!({"op": "list"})),
        format!("/schedule {}", json!({"op": "list"})),
        context.clone(),
        "/say slack hello".to_owned(),
        "/recent slack".to_owned(),
        format!("/skill {}", json!({"op": "list"})),
        format!("/nodes {}", json!({"op": "list"})),
        format!("/bots {}", json!({"op": "list"})),
        format!("/bots {}", json!({"op": "send"})),
        search("marker"),
        search("Hello"),
        format!("/doc {}", json!({"op": "read", "id": lead_memory})),
        format!("/doc {}", json!({"op": "read", "id": bea_memory})),
    ];
    // Compare the same tools in two replies per chat. The room also looks
    // up its history and checks access to each member's memory.
    let same = &actions[..11];
    env.fakes.plan("claude", TOKEN_A, "tools");
    let mut direct = Vec::new();
    for batch in same.chunks(8) {
        env.fakes.actions(batch);
        let turn = env.say(bea_session, "look around").await;
        assert_eq!(ending(&turn), "assistant");
        direct.extend(turn);
    }
    let expected = env.answers("alpha");
    assert_eq!(expected.len(), same.len(), "{expected:?}");

    let mut turn = Vec::new();
    for batch in actions.chunks(8) {
        env.fakes.actions(batch);
        let events = env.say(room, "@Bea look back").await;
        assert_eq!(ending(&events), "assistant");
        assert!(events.iter().all(|event| event.bot_id == bea), "{events:?}");
        turn.extend(events);
    }
    let answers = env.answers("alpha");
    assert_eq!(answers.len(), actions.len(), "{answers:?}");
    assert_eq!(
        answers[..same.len()],
        expected[..],
        "as in Bea's direct chat"
    );
    let documents: Value = serde_json::from_str(&answers[4].1).expect("JSON context");
    assert_eq!(
        (&documents["soul"]["id"], &documents["memory"]["id"]),
        (&json!(bea_soul), &json!(bea_memory))
    );
    let bots: Value = serde_json::from_str(&answers[9].1).expect("JSON bots");
    assert_eq!(bots, json!({"bots": [{"id": lead, "name": "croffle"}]}));
    let room_users = [user_cursor(&mention), user_cursor(&opener)];
    assert_eq!(
        found(&answers[same.len()]),
        room_users.map(|id| (id, json!("user")))
    );
    assert_eq!(
        found(&answers[same.len() + 1]),
        [(bea_reply, json!("Bea")), (lead_reply, json!("croffle"))]
    );
    assert_eq!(
        answers[same.len() + 2],
        fault("invalid"),
        "the lead's MEMORY"
    );
    let own: Value = serde_json::from_str(&answers[same.len() + 3].1).expect("JSON MEMORY");
    assert_eq!(own["id"], json!(bea_memory), "Bea's own MEMORY");
    let mut log = tool_log(&direct);
    log.extend([
        ("ai_tool", "/history search"),
        ("result", "ok"),
        ("ai_tool", "/history search"),
        ("result", "ok"),
        ("ai_tool", "/doc read"),
        ("error", "invalid"),
        ("ai_tool", r#"/memory read {"scope":"memory"}"#),
        ("result", "ok"),
    ]);
    assert_eq!(tool_log(&turn), log);

    // The lead's turn in the same room reads the lead's documents.
    env.fakes.actions(std::slice::from_ref(&context));
    env.say(room, "what do you keep?").await;
    let answers = env.answers("alpha");
    let documents: Value = serde_json::from_str(&answers[0].1).expect("JSON context");
    assert_eq!(
        (&documents["soul"]["id"], &documents["memory"]["id"]),
        (&json!(lead_soul), &json!(lead_memory))
    );

    // The user's request in the room renames the bot that answers it.
    let rename = json!({"op":"edit","id":lead_soul,"version":1,"bot_name":"New name"});
    env.fakes.actions(&[format!("/doc {rename}")]);
    env.say(room, "Rename yourself").await;
    let renamed = env.answers("alpha");
    assert!(renamed[0].0, "{renamed:?}");
    let name: String = sqlx::query_scalar(
        "SELECT b.name FROM croffle.bots b JOIN croffle.bot_contexts c ON c.bot_id = b.id \
         WHERE c.soul_document_id = $1",
    )
    .bind(lead_soul)
    .fetch_one(&env.pool)
    .await
    .expect("read the name");
    assert_eq!(name, "New name");

    // Bea keeps a task and a skill from the room, both its own.
    let (title, summary) = ("Room notes", "Summing up a room");
    env.fakes.actions(&[
        format!("/task {}", json!({"op": "create", "title": "Follow up"})),
        format!(
            "/skill {}",
            json!({"op": "create", "title": title, "summary": summary, "content": "SKILL-BODY-4e2a"})
        ),
    ]);
    env.say(room, "@Bea keep a task and a skill").await;
    let made: Vec<Value> = env
        .answers("alpha")
        .iter()
        .map(|(ok, text)| {
            assert!(*ok, "{text}");
            serde_json::from_str(text).expect("JSON answer")
        })
        .collect();
    let ids = made.iter().map(|made| made["id"].as_i64().expect("ID"));
    for id in ids {
        let owner: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.documents WHERE id = $1")
            .bind(id)
            .fetch_one(&env.pool)
            .await
            .expect("read owner");
        assert_eq!(owner, bea, "{id}");
    }
    let (skill, version) = (&made[1]["id"], &made[1]["version"]);
    env.fakes.actions(&[format!(
        "/skill {}",
        json!({"op": "enable", "id": skill, "version": version})
    )]);
    env.say(room, "@Bea turn it on").await;
    let enabled = env.answers("alpha");
    assert!(enabled[0].0, "{enabled:?}");
    let activation: (i64, i64) = sqlx::query_as(
        "SELECT bot_id, approved_by FROM croffle.skill_activations WHERE document_id = $1",
    )
    .bind(skill.as_i64().expect("skill ID"))
    .fetch_one(&env.pool)
    .await
    .expect("read activation");
    assert_eq!(activation, (bea, env.device));

    // Its skill index follows the room's block; the lead has none.
    env.fakes.plan("claude", TOKEN_A, "reply");
    let asked = "@Bea use it";
    env.say(room, asked).await;
    let prompt = env.prompt("alpha");
    let (_, rest) = group_block(&prompt);
    let index = rest
        .strip_prefix("<croffle-skills>\n")
        .and_then(|rest| rest.strip_suffix(&format!("\n</croffle-skills>\n\n{asked}")))
        .and_then(|block| block.rsplit('\n').next())
        .map(|line| serde_json::from_str::<Value>(line).expect("index JSON"));
    assert_eq!(
        index,
        Some(json!([{"id": skill, "version": version, "title": title, "summary": summary}])),
        "{prompt}"
    );
    assert!(!prompt.contains("SKILL-BODY"), "{prompt}");
    env.say(room, "and you?").await;
    let prompt = env.prompt("alpha");
    assert_eq!(group_block(&prompt).1, "and you?");

    // A direct chat reads only itself.
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[search("marker")]);
    env.say(env.session, "what did I say before?").await;
    let answers = env.answers("alpha");
    assert_eq!(answers.len(), 1, "{answers:?}");
    let ids: Vec<i64> = found(&answers[0]).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, [user_cursor(&primary)]);
    env.finish().await;
}

/// Queued group messages are stored as they arrive, with the bot each
/// names, and answered one at a time in order; a queued message naming no
/// participant is refused without being stored, and a turn's transcript
/// never holds messages queued after it.
#[tokio::test(flavor = "multi_thread")]
async fn queued_group_messages_are_answered_in_order_by_their_addressee() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    let start = env.latest().await;

    env.fakes.plan("claude", TOKEN_A, "hang");
    let opening = "@croffle first for the lead";
    let first = env.queue(room, opening);
    let running = env
        .wait_until(start, room, |events| {
            !of_kind(events, "ai_started").is_empty()
        })
        .await;
    // The hanging run has read its plan once it recorded itself.
    env.recorded("pid-claude-alpha").await;
    env.fakes.plan("claude", TOKEN_A, "reply");
    let second = env.queue(room, "@Bea second");
    let unknown = env.queue(room, "@Nobody third");
    let fourth = env.queue(room, "fourth for the lead");
    let waiting = env
        .wait_until(start, room, |events| of_kind(events, "user").len() == 3)
        .await;
    assert_eq!(
        of_kind(&waiting, "ai_started").len(),
        1,
        "one reply at a time"
    );

    let turn = of_kind(&running, "ai_started")[0].cursor;
    env.chat
        .cancel(env.device, room, turn)
        .await
        .expect("cancel the first turn");
    for task in [first, second, fourth] {
        assert_eq!(task.await.expect("join"), Ok(()));
    }
    assert_eq!(unknown.await.expect("join"), Err(Fault::Invalid));

    let log: Vec<(String, i64, String)> = in_session(env.after(start).await, room)
        .into_iter()
        .filter(|event| event.kind != "ai_delta")
        .map(|event| (event.kind, event.bot_id, event.text))
        .collect();
    let users = of_kind(&waiting, "user");
    let row = |kind: &str, bot: i64, text: &str| (kind.to_owned(), bot, text.to_owned());
    assert_eq!(
        log,
        [
            row("user", lead, opening),
            row("ai_started", lead, ""),
            row("user", bea, "@Bea second"),
            row("user", lead, "fourth for the lead"),
            row("ai_cancelled", lead, ""),
            row("ai_started", bea, users[1].cursor.to_string().as_str()),
            row("assistant", bea, "Hello from bravo"),
            row("ai_started", lead, users[2].cursor.to_string().as_str()),
            row("assistant", lead, "Hello from alpha"),
        ]
    );

    // Bea's turn saw the room up to its own message, nothing queued later.
    let prompt = env.prompt("bravo");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, "@Bea second");
    let quoted = transcript(&lines);
    assert!(quoted.contains(&said("user", opening)), "{prompt}");
    assert!(!prompt.contains("fourth for the lead"), "{prompt}");
    let prompt = env.prompt("alpha");
    let (lines, _) = group_block(&prompt);
    assert!(
        transcript(&lines).contains(&said("Bea", "Hello from bravo")),
        "{prompt}"
    );
    env.finish().await;
}

/// A successful group reply that starts with another participant's `@`
/// name and a question gets one answer from that participant right away,
/// in the same room and for the same device: its turn names the user's
/// message, the participant answers that message as its own prompt after
/// the room's transcript ending in the question, and no `user` event is
/// added. The answer runs like any group turn, with its bot's own tools
/// and no MEMORY, USER profile, direct chat, or provider session, and asks
/// nobody again even when it starts with an `@` name itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_reply_asking_a_participant_gets_one_answer_from_it() {
    let env = Env::start().await;
    let lead = env.bot;
    let (teste, teste_session) = env.bot_with("테스트", TOKEN_B).await;
    let (bea, _) = env.bot("Bea").await;
    let direct = env
        .say(teste_session, "direct-secret-marker is my locker code")
        .await;
    assert_eq!(ending(&direct), "assistant");
    env.remember(teste, "memory-secret-marker of 테스트").await;
    env.profile(teste, PROFILE).await;
    let sessions = env.provider_sessions().await;

    let room = env.group(lead, &[lead, teste, bea], "단톡방").await;
    let opener = env.say(room, "다들 안녕").await;
    assert_eq!(ending(&opener), "assistant");

    let answer = "@croffle 회귀 테스트 돌리는 중이야. 너는?";
    let bots = format!("/bots {}", json!({"op": "list"}));
    let pieces = [
        fakes::escaped(&search("하고 있어")),
        fakes::escaped(&bots),
        answer.to_owned(),
    ];
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas_for(TOKEN_A, &[QUESTION]);
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes
        .deltas_for(TOKEN_B, &pieces.each_ref().map(String::as_str));
    let turns = env.say(room, ASK_TESTE).await;
    let asked = user_cursor(&turns).to_string();
    assert_eq!(
        log(&turns),
        [
            entry("user", lead, ASK_TESTE),
            entry("ai_started", lead, ""),
            entry("assistant", lead, QUESTION),
            entry("ai_started", teste, &asked),
            entry("assistant", teste, answer),
        ]
    );
    assert!(
        turns.iter().all(|event| event.actor_id == env.device),
        "{turns:?}"
    );

    // The asking turn was an ordinary turn of the lead.
    let prompt = env.prompt("alpha");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, ASK_TESTE);
    assert_eq!(lines[0]["you"]["id"], json!(lead), "{prompt}");
    assert!(!prompt.contains(&asked_by(lead)), "{prompt}");
    assert!(!prompt.contains(PROFILE_MARKER), "{prompt}");

    // The answering turn sees the room up to the question, as 테스트.
    let prompt = env.prompt("bravo");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, ASK_TESTE);
    assert_eq!(lines[0]["you"]["id"], json!(teste), "{prompt}");
    assert_eq!(lines[0]["you"]["name"], json!("테스트"), "{prompt}");
    assert_eq!(
        transcript(&lines),
        [
            said("user", "다들 안녕"),
            said("croffle", "Hello from alpha"),
            said("croffle", QUESTION),
        ]
    );
    let question = lines
        .iter()
        .rfind(|line| line.get("speaker").is_some())
        .expect("the question");
    assert_eq!(question["bot_id"], json!(lead), "{prompt}");
    assert!(prompt.contains(&asked_by(lead)), "{prompt}");
    for private in [
        "direct-secret-marker",
        "memory-secret-marker",
        PROFILE_MARKER,
        "<croffle-context>",
    ] {
        assert!(!prompt.contains(private), "{private}: {prompt}");
    }
    let guidance = env.fakes.record("skill-claude-bravo");
    for present in [
        "Bringing in other participants:",
        "Brought in by a participant:",
        MEMORY_SKILL.trim(),
    ] {
        assert!(guidance.contains(present), "{present}: {guidance}");
    }
    for absent in ["memory-secret-marker", PROFILE_MARKER] {
        assert!(!guidance.contains(absent), "{absent}: {guidance}");
    }
    let argv = env.fakes.lines("argv-claude-bravo");
    assert!(
        argv.iter().all(|arg| !arg.starts_with("--resume")),
        "{argv:?}"
    );
    assert!(
        argv.iter().any(|arg| arg == "--no-session-persistence"),
        "{argv:?}"
    );
    assert_eq!(
        env.fakes.lines("threads-claude").last().map(String::as_str),
        Some(format!("bravo start {CLAUDE_BRAVO} -").as_str())
    );
    assert_eq!(
        env.provider_sessions().await,
        sessions,
        "no group session kept"
    );

    // Its `/history` reads the room up to the question, and its `/bots`
    // lists the bots but itself.
    assert_eq!(
        tool_log(&turns),
        [
            ("ai_tool", "/history search"),
            ("result", "ok"),
            ("ai_tool", "/bots list"),
            ("result", "ok"),
        ]
    );
    let answers = env.answers("bravo");
    assert_eq!(answers.len(), 2, "{answers:?}");
    let question = of_kind(&turns, "assistant")[0].cursor;
    assert_eq!(found(&answers[0]), [(question, json!("croffle"))]);
    assert!(answers[1].0, "{bots}: {answers:?}");
    let listed: Value = serde_json::from_str(&answers[1].1).expect("JSON bots");
    assert_eq!(
        listed,
        json!({"bots": [{"id": lead, "name": "croffle"}, {"id": bea, "name": "Bea"}]})
    );

    // The room goes on with both speakers quoted.
    env.fakes.plan("claude", TOKEN_A, "reply");
    let next = env.say(room, "고마워").await;
    assert_eq!(
        log(&next),
        [
            entry("user", lead, "고마워"),
            entry("ai_started", lead, ""),
            entry("assistant", lead, "Hello from alpha"),
        ]
    );
    let prompt = env.prompt("alpha");
    let (lines, _) = group_block(&prompt);
    assert!(
        transcript(&lines).ends_with(&[
            said("user", ASK_TESTE),
            said("croffle", QUESTION),
            said("테스트", answer),
        ]),
        "{prompt}"
    );
    assert!(!prompt.contains(&asked_by(lead)), "{prompt}");
    assert!(!prompt.contains(PROFILE_MARKER), "{prompt}");
    env.finish().await;
}

/// A question in the reply to a queued message is answered before the
/// next queued message: the answer's turn names the queued `user` cursor,
/// quotes nothing queued after it, and is cancelled like any turn, after
/// which the line goes on with the next message's own addressee. The
/// queued message goes to another bot than the running turn's, so it never
/// steers that turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_messages_question_is_answered_before_the_next_message() {
    let env = Env::start().await;
    let lead = env.bot;
    let (teste, _) = env.bot_with("테스트", TOKEN_B).await;
    let room = env.group(lead, &[lead, teste], "단톡방").await;
    let start = env.latest().await;

    // 테스트 hangs on the first message and again on the question.
    let opening = "@테스트 첫 번째 메시지";
    let asking_lead = format!("@croffle {ASK_TESTE}");
    env.fakes.plan("claude", TOKEN_B, "hang");
    let first = env.queue(room, opening);
    let running = env
        .wait_until(start, room, |events| {
            !of_kind(events, "ai_started").is_empty()
        })
        .await;
    // Its first record of a message, so that the next one is the question's.
    env.recorded("turn-claude-bravo").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas_for(TOKEN_A, &[QUESTION]);
    let later = "@테스트 세 번째 메시지";
    let second = env.queue(room, &asking_lead);
    let third = env.queue(room, later);
    let waiting = env
        .wait_until(start, room, |events| of_kind(events, "user").len() == 3)
        .await;
    assert_eq!(of_kind(&waiting, "ai_started").len(), 1, "{waiting:?}");
    let users: Vec<String> = of_kind(&waiting, "user")
        .iter()
        .map(|event| event.cursor.to_string())
        .collect();

    let turn = of_kind(&running, "ai_started")[0].cursor;
    let _ = std::fs::remove_file(env.fakes.rec().join("turn-claude-bravo"));
    env.chat
        .cancel(env.device, room, turn)
        .await
        .expect("cancel the first turn");
    // 테스트 hangs answering the question; nothing queued later started.
    env.recorded("turn-claude-bravo").await;
    let asking = env
        .wait_until(start, room, |events| {
            of_kind(events, "ai_started").len() == 3
        })
        .await;
    let prompt = env.prompt("alpha");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, asking_lead);
    assert_eq!(transcript(&lines), [said("user", opening)]);
    assert!(!prompt.contains(later), "{prompt}");
    let prompt = env.prompt("bravo");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, asking_lead);
    assert_eq!(lines[0]["you"]["id"], json!(teste), "{prompt}");
    assert_eq!(
        transcript(&lines),
        [said("user", opening), said("croffle", QUESTION)]
    );
    assert!(prompt.contains(&asked_by(lead)), "{prompt}");
    assert!(!prompt.contains(later), "{prompt}");

    env.fakes.plan("claude", TOKEN_B, "reply");
    let answering = of_kind(&asking, "ai_started")[2];
    assert_eq!(answering.bot_id, teste, "{asking:?}");
    env.chat
        .cancel(env.device, room, answering.cursor)
        .await
        .expect("cancel the answer");
    for task in [first, second, third] {
        assert_eq!(task.await.expect("join"), Ok(()));
    }
    assert_eq!(
        log(&in_session(env.after(start).await, room)),
        [
            entry("user", teste, opening),
            entry("ai_started", teste, ""),
            entry("user", lead, &asking_lead),
            entry("user", teste, later),
            entry("ai_cancelled", teste, ""),
            entry("ai_started", lead, &users[1]),
            entry("assistant", lead, QUESTION),
            entry("ai_started", teste, &users[1]),
            entry("ai_cancelled", teste, ""),
            entry("ai_started", teste, &users[2]),
            entry("assistant", teste, "Hello from bravo"),
        ]
    );
    // The next message is the user's own, addressed to 테스트.
    let prompt = env.prompt("bravo");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, later);
    assert!(
        transcript(&lines).ends_with(&[said("user", &asking_lead), said("croffle", QUESTION)]),
        "{prompt}"
    );
    assert!(!prompt.contains(&asked_by(lead)), "{prompt}");
    env.finish().await;
}

/// Only a successful group reply that starts with another participant's
/// exact `@` name and then text asks anyone: a bare name, the replying
/// bot itself, a bot outside the room, a name not leading the reply or
/// not followed by whitespace, and a failed reply ask nobody, nor does any
/// reply in a direct chat.
#[tokio::test(flavor = "multi_thread")]
async fn replies_asking_no_other_participant_start_no_other_turn() {
    let env = Env::start().await;
    let lead = env.bot;
    let (teste, _) = env.bot_with("테스트", TOKEN_B).await;
    env.bot("Outsider").await;
    let room = env.group(lead, &[lead, teste], "단톡방").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");

    for (reply, ended) in [
        ("@테스트".to_owned(), "assistant"),
        ("@croffle 내가 직접 할게".to_owned(), "assistant"),
        (format!("@#{lead} 내가 직접 할게"), "assistant"),
        ("@Outsider 뭐 해?".to_owned(), "assistant"),
        (
            "테스트한테 물어볼게: @테스트 뭐 해?".to_owned(),
            "assistant",
        ),
        ("@테스트뭐 해?".to_owned(), "assistant"),
        (format!("{QUESTION} {SHAPED}"), "ai_failed"),
    ] {
        env.fakes.deltas_for(TOKEN_A, &[reply.as_str()]);
        let turn = env.say(room, ASK_TESTE).await;
        assert_eq!(ending(&turn), ended, "{reply}: {turn:?}");
        assert_eq!(of_kind(&turn, "ai_started").len(), 1, "{reply}: {turn:?}");
        assert!(
            turn.iter().all(|event| event.bot_id == lead),
            "{reply}: {turn:?}"
        );
    }

    env.fakes.deltas_for(TOKEN_A, &[QUESTION]);
    let turn = env.say(env.session, ASK_TESTE).await;
    assert_eq!(
        log(&turn),
        [
            entry("user", lead, ASK_TESTE),
            entry("ai_started", lead, ""),
            entry("assistant", lead, QUESTION),
        ]
    );
    assert_eq!(
        env.fakes.record("turn-claude-bravo"),
        "",
        "테스트 never ran"
    );
    env.finish().await;
}

// Several members answering one message at the same time.

impl Env {
    /// `(ai_turn, parallel_turns, cancel_requested)` of `session`: its live
    /// turns and whether they are being stopped.
    async fn live(&self, session: i64) -> (Option<i64>, Vec<i64>, bool) {
        sqlx::query_as(
            "SELECT ai_turn, parallel_turns, cancel_requested FROM croffle.sessions \
             WHERE id = $1",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await
        .expect("read live turns")
    }

    /// The prompt and guidance of the one group turn of `bot` among the
    /// fakes' runs since they were last forgotten.
    fn run_of(&self, bot: i64) -> (String, String) {
        let mut runs: Vec<(String, String)> = self
            .fakes
            .runs()
            .into_iter()
            .filter(|(prompt, _)| answering(prompt) == bot)
            .collect();
        assert_eq!(runs.len(), 1, "one run of bot {bot}: {runs:?}");
        runs.remove(0)
    }

    /// The bots whose group turns ran since the fakes' runs were last
    /// forgotten, in ID order.
    fn ran(&self) -> Vec<i64> {
        let mut bots: Vec<i64> = self
            .fakes
            .runs()
            .iter()
            .map(|(prompt, _)| answering(prompt))
            .collect();
        bots.sort_unstable();
        bots
    }

    /// State and turn of approval `id`.
    async fn approval(&self, id: i64) -> (String, Option<i64>) {
        sqlx::query_as("SELECT state, ai_turn FROM croffle.approvals WHERE id = $1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .expect("read approval")
    }

    /// How many approvals were ever asked for.
    async fn approvals(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.approvals")
            .fetch_one(&self.pool)
            .await
            .expect("count approvals")
    }
}

/// The bot a group turn's prompt answers as.
fn answering(prompt: &str) -> i64 {
    group_block(prompt).0[0]["you"]["id"]
        .as_i64()
        .expect("the answering bot")
}

/// What only the user message line of a group turn of `bot` holds, as the
/// engine sends it to Claude Code, for [`Fakes::hold`].
fn turn_of(bot: i64) -> String {
    format!(r#"{{\"you\":{{\"id\":{bot},"#)
}

/// `(bot, text)` of each `ai_started` of `events`, in order.
pub(crate) fn starts(events: &[v1::Event]) -> Vec<(i64, String)> {
    of_kind(events, "ai_started")
        .iter()
        .map(|event| (event.bot_id, event.text.clone()))
        .collect()
}

/// `(bot, kind, text)` of each turn ending of `events`, in bot order:
/// turns that run at the same time end in any order.
fn endings(events: &[v1::Event]) -> Vec<(i64, String, String)> {
    let mut ended: Vec<(i64, String, String)> = events
        .iter()
        .filter(|event| ["assistant", "ai_cancelled", "ai_failed"].contains(&event.kind.as_str()))
        .map(|event| (event.bot_id, event.kind.clone(), event.text.clone()))
        .collect();
    ended.sort();
    ended
}

/// `(bot, kind, text)` endings of `bots`, each as `kind` with `text`.
fn ended(bots: &[i64], kind: &str, text: &str) -> Vec<(i64, String, String)> {
    let mut ended: Vec<(i64, String, String)> = bots
        .iter()
        .map(|bot| (*bot, kind.to_owned(), text.to_owned()))
        .collect();
    ended.sort();
    ended
}

/// The members a message names answer it at the same time, each in a turn
/// of its own on one shared account: the second named member's reply is
/// stored while the first's still runs, and a message queued for another
/// member waits until both ended. The message is stored once, verbatim,
/// under the first named member, and every turn of the batch names it.
/// Each member sees the room up to the message, as itself, and is told
/// whom it answers with and who was named first, never another member's
/// reply to the same message.
#[tokio::test(flavor = "multi_thread")]
async fn several_named_members_answer_at_the_same_time() {
    let env = Env::start().await;
    let lead = env.bot;
    let (quick, _) = env.bot("Quick").await;
    let (slow, _) = env.bot("Slow").await;
    let room = env.group(lead, &[lead, quick, slow], "Trio").await;
    let opener = env.say(room, "Room opener").await;
    assert_eq!(ending(&opener), "assistant");

    // Every member answers on the alpha account; only Slow's reply waits.
    env.fakes.plan("claude", TOKEN_A, "gate");
    env.fakes.hold(&turn_of(slow));
    env.fakes.forget_runs();
    let text = "@Slow @Quick 둘이 의견 좀 줘";
    let start = env.latest().await;
    let task = env.queue(room, text);
    let early = env
        .wait_until(start, room, |events| {
            !of_kind(events, "assistant").is_empty()
        })
        .await;
    let user = user_cursor(&early).to_string();
    let turns: Vec<i64> = of_kind(&early, "ai_started")
        .iter()
        .map(|event| event.cursor)
        .collect();
    assert_eq!(
        log(&early),
        [
            entry("user", slow, text),
            entry("ai_started", slow, &user),
            entry("ai_started", quick, &user),
            entry("assistant", quick, "Hello from alpha"),
        ]
    );
    assert_eq!(env.live(room).await, (Some(turns[0]), vec![], false));
    assert!(!task.is_finished(), "Slow still answers");

    // A message for the lead is stored at once and answered after both.
    let later = "and the lead after them";
    let next = env.queue(room, later);
    let waiting = env
        .wait_until(start, room, |events| of_kind(events, "user").len() == 2)
        .await;
    assert_eq!(of_kind(&waiting, "ai_started").len(), 2, "{waiting:?}");
    assert_eq!(ending(&waiting), "assistant");
    env.fakes.open_gate();
    assert_eq!(task.await.expect("join"), Ok(()));
    assert_eq!(next.await.expect("join"), Ok(()));
    let all = in_session(env.after(start).await, room);
    let queued = of_kind(&all, "user")[1].cursor.to_string();
    assert_eq!(
        log(&all),
        [
            entry("user", slow, text),
            entry("ai_started", slow, &user),
            entry("ai_started", quick, &user),
            entry("assistant", quick, "Hello from alpha"),
            entry("user", lead, later),
            entry("assistant", slow, "Hello from alpha"),
            entry("ai_started", lead, &queued),
            entry("assistant", lead, "Hello from alpha"),
        ]
    );
    assert!(
        all.iter().all(|event| event.actor_id == env.device),
        "{all:?}"
    );
    for delta in of_kind(&all, "ai_delta") {
        assert!([slow, quick, lead].contains(&delta.bot_id), "{delta:?}");
    }
    assert_eq!(env.live(room).await, (None, vec![], false));

    // Both saw the room before the message, as themselves, and are told
    // they answer together; Slow was named first.
    let mut ran = vec![lead, quick, slow];
    ran.sort_unstable();
    assert_eq!(env.ran(), ran);
    for (bot, peer, first) in [
        (slow, quick, "You are named first".to_owned()),
        (quick, slow, format!("bot_id {slow} is named first")),
    ] {
        let (prompt, guidance) = env.run_of(bot);
        let (lines, asked) = group_block(&prompt);
        assert_eq!(asked, text);
        assert_eq!(
            transcript(&lines),
            [
                said("user", "Room opener"),
                said("croffle", "Hello from alpha")
            ],
            "{prompt}"
        );
        for present in [format!("together with bot_id {peer},"), first] {
            assert!(prompt.contains(&present), "{present}: {prompt}");
        }
        assert!(!prompt.contains("not to you"), "{prompt}");
        for present in ["Answering together:", MEMORY_SKILL.trim()] {
            assert!(guidance.contains(present), "{present}: {guidance}");
        }
    }

    // The lead answers its own message alone, with both replies quoted.
    let (prompt, _) = env.run_of(lead);
    let (lines, asked) = group_block(&prompt);
    assert_eq!(asked, later);
    let quoted = transcript(&lines);
    for reply in [
        said("Quick", "Hello from alpha"),
        said("Slow", "Hello from alpha"),
    ] {
        assert!(quoted.contains(&reply), "{reply:?}: {prompt}");
    }
    for absent in ["together with", "not to you"] {
        assert!(!prompt.contains(absent), "{absent}: {prompt}");
    }
    env.finish().await;
}

/// Mentions anywhere in prose address each named member once in order:
/// `@all` (exactly) every member, the lead first; a member named `all` only
/// by ID. A message to one member is answered as
/// before; one to several stores one `user` event under the first and
/// starts every turn at once naming it. A prefix with any mention of no
/// single member, or a node action for several members, is
/// refused before anything is stored, sent or queued; a direct chat has no
/// `@all`.
#[tokio::test(flavor = "multi_thread")]
async fn leading_mentions_address_each_named_member_once_in_order() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let (all, _) = env.bot("all").await;
    let (dup, _) = env.bot("Dup").await;
    let (dup_too, _) = env.bot("Dup").await;
    let (outsider, _) = env.bot("Outsider").await;
    let room = env
        .group(lead, &[lead, bea, all, dup, dup_too], "Crowd")
        .await;
    let everyone = vec![lead, bea, all, dup, dup_too];

    for (text, answering) in [
        ("@all 다들 자기소개해봐".to_owned(), everyone.clone()),
        (
            format!("@Bea @#{dup_too} 둘이 의견 좀 줘"),
            vec![bea, dup_too],
        ),
        // A guest answers beside a member.
        (format!("@Bea @#{outsider} 같이 봐줘"), vec![bea, outsider]),
        (
            format!("@#{dup} @Bea @#{dup} @Bea 같이 봐줘"),
            vec![dup, bea],
        ),
        (
            "@Bea @all 모두 모여".to_owned(),
            vec![bea, lead, all, dup, dup_too],
        ),
        (format!("@all @#{all} @Bea"), everyone.clone()),
        (format!(" \n@Bea\t@#{all}\n같이"), vec![bea, all]),
        (format!("@#{all} 너만"), vec![all]),
        ("@Bea @Bea".to_owned(), vec![bea]),
        ("@Bea tell @Nobody later".to_owned(), vec![bea]),
        ("tell @all later".to_owned(), everyone.clone()),
        (
            format!("앞말@Bea, 중간@#{outsider}! 끝@Bea."),
            vec![bea, outsider],
        ),
    ] {
        env.fakes.forget_runs();
        let turn = env.say(room, &text).await;
        let users = of_kind(&turn, "user");
        assert_eq!(users.len(), 1, "{text:?}: {turn:?}");
        assert_eq!(
            (users[0].bot_id, users[0].text.as_str()),
            (answering[0], text.as_str()),
            "stored once, verbatim"
        );
        let cause = if answering.len() > 1 {
            users[0].cursor.to_string()
        } else {
            String::new()
        };
        let started: Vec<(i64, String)> =
            answering.iter().map(|bot| (*bot, cause.clone())).collect();
        assert_eq!(starts(&turn), started, "{text:?}");
        assert_eq!(
            endings(&turn),
            ended(&answering, "assistant", "Hello from alpha"),
            "{text:?}"
        );
        let mut ran = answering.clone();
        ran.sort_unstable();
        assert_eq!(env.ran(), ran, "{text:?}");
        assert_eq!(env.live(room).await, (None, vec![], false));
    }

    let channels = Channels::default();
    let (before, approvals) = (env.latest().await, env.approvals().await);
    let runs = env.fakes.tuning("claude").len();
    for text in [
        "@Bea @Nobody hi".to_owned(),
        "@all @Dup hi".to_owned(),
        "@Bea @ hi".to_owned(),
        "@Bea @bea hi".to_owned(),
        "@All hi".to_owned(),
        "@ALL hi".to_owned(),
        "@all@Bea hi".to_owned(),
        format!("@Bea @#{} hi", i64::from(i32::MAX)),
        format!("@Bea @#{dup} {RISKY}"),
        "@all /run ls".to_owned(),
        format!("@Bea @Bea @#{all} /read notes.txt"),
    ] {
        assert_eq!(
            env.chat
                .send(env.device, room, &text, None, &channels)
                .await,
            Err(Fault::Invalid),
            "{text:?}"
        );
        let ticket = env.chat.queue(room).expect("a place in line");
        assert_eq!(
            env.chat
                .send_queued(ticket, env.device, &text, None, &channels)
                .await,
            Err(Fault::Invalid),
            "{text:?}"
        );
    }
    assert_eq!(env.latest().await, before, "nothing refused was stored");
    assert_eq!(env.approvals().await, approvals);
    assert_eq!(env.fakes.tuning("claude").len(), runs, "no run started");

    // One addressed member still takes a node action as its own.
    assert_eq!(
        env.chat
            .send(
                env.device,
                room,
                "@Bea /run echo @croffle @Nobody",
                None,
                &channels
            )
            .await,
        Ok(Some(Action {
            session_id: room,
            bot_id: bea,
            text: "/run echo @croffle @Nobody".to_owned(),
        }))
    );

    // `@all` is only for a group.
    let turn = env.say(env.session, "@all hi").await;
    assert_eq!(
        log(&turn),
        [
            entry("user", lead, "@all hi"),
            entry("ai_started", lead, ""),
            entry("assistant", lead, "Hello from alpha"),
        ]
    );
    env.finish().await;
}

/// Stopping any turn of a batch stops all of them: each ends cancelled
/// with its own pending approvals expired under its own bot, no call of
/// the batch is decided any more, and a message queued behind the batch,
/// stored at once, is then answered by everyone it names.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_any_reply_stops_its_batch_and_the_line_goes_on() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let (cy, _) = env.bot_with("Cy", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea, cy], "Trio").await;
    crate::support::approvals::store_approvals(&env.pool, env.device, bea, &["commands"]).await;
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[RISKY.to_owned()]);
    env.fakes.plan("claude", TOKEN_B, "hang");
    let _ = std::fs::remove_file(env.fakes.rec().join("pid-claude-bravo"));
    let start = env.latest().await;
    let text = "@Bea @Cy clean up";
    let first = env.queue(room, text);
    let waiting = env
        .wait_until(start, room, |events| {
            !of_kind(events, "approval_requested").is_empty()
        })
        .await;
    env.recorded("pid-claude-bravo").await;
    let requested = of_kind(&waiting, "approval_requested")[0];
    assert_eq!((requested.bot_id, requested.text.as_str()), (bea, RISKY));
    let turns: Vec<i64> = of_kind(&waiting, "ai_started")
        .iter()
        .map(|event| event.cursor)
        .collect();
    assert_eq!(
        env.approval(requested.approval_id).await,
        ("pending".to_owned(), Some(turns[0]))
    );

    // A message to everyone waits behind the batch, stored at once.
    env.fakes.plan("claude", TOKEN_A, "reply");
    env.fakes.plan("claude", TOKEN_B, "reply");
    let everyone = "@all after the stop";
    let next = env.queue(room, everyone);
    env.wait_until(start, room, |events| of_kind(events, "user").len() == 2)
        .await;

    // Stopping Cy's reply stops Bea's too.
    assert_eq!(env.chat.cancel(env.device, room, turns[1]).await, Ok(()));
    assert_eq!(
        env.chat
            .decide(env.device, requested.approval_id, true)
            .await,
        Err(Fault::Conflict)
    );
    assert_eq!(first.await.expect("join"), Ok(()));
    assert_eq!(next.await.expect("join"), Ok(()));
    for turn in &turns {
        assert_eq!(
            env.chat.cancel(env.device, room, *turn).await,
            Err(Fault::Conflict)
        );
    }

    let all = in_session(env.after(start).await, room);
    let users: Vec<String> = of_kind(&all, "user")
        .iter()
        .map(|event| event.cursor.to_string())
        .collect();
    assert_eq!(
        of_kind(&all, "user")
            .iter()
            .map(|event| (event.bot_id, event.text.as_str()))
            .collect::<Vec<_>>(),
        [(bea, text), (lead, everyone)]
    );
    assert_eq!(
        starts(&all),
        [
            (bea, users[0].clone()),
            (cy, users[0].clone()),
            (lead, users[1].clone()),
            (bea, users[1].clone()),
            (cy, users[1].clone()),
        ]
    );
    // The second batch starts only once both stopped turns ended.
    let second = of_kind(&all, "ai_started")[2].cursor;
    let (stopped, answered): (Vec<v1::Event>, Vec<v1::Event>) =
        all.into_iter().partition(|event| event.cursor < second);
    assert_eq!(endings(&stopped), ended(&[bea, cy], "ai_cancelled", ""));
    let expired: Vec<(i64, i64, &str)> = of_kind(&stopped, "approval_denied")
        .iter()
        .map(|event| (event.bot_id, event.approval_id, event.text.as_str()))
        .collect();
    assert_eq!(expired, [(bea, requested.approval_id, tools::EXPIRED)]);
    assert_eq!(
        env.approval(requested.approval_id).await.0,
        "denied".to_owned()
    );
    let mut replies = ended(&[lead, bea], "assistant", "Hello from alpha");
    replies.extend(ended(&[cy], "assistant", "Hello from bravo"));
    replies.sort();
    assert_eq!(endings(&answered), replies);
    assert_eq!(env.live(room).await, (None, vec![], false));
    env.finish().await;
}

/// Members answering at once decide their own tool calls: each call waits
/// on, or runs under, its own bot's policy and is decided for that bot
/// and turn only. A turn that ends, first or not, leaves the others' calls
/// pending, and the first live turn takes the place of an ended one.
#[tokio::test(flavor = "multi_thread")]
async fn members_answering_at_once_decide_their_own_tool_calls() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let (cy, _) = env.bot("Cy").await;
    let room = env.group(lead, &[lead, bea, cy], "Trio").await;
    for bot in [bea, cy] {
        crate::support::approvals::store_approvals(&env.pool, env.device, bot, &["commands"]).await;
    }
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[RISKY.to_owned()]);
    let start = env.latest().await;
    let task = env.queue(room, "@all clean up");

    // The lead's call runs at once and its turn ends; Bea's and Cy's wait.
    let waiting = env
        .wait_until(start, room, |events| {
            of_kind(events, "approval_requested").len() == 2 && !ending(events).is_empty()
        })
        .await;
    let user = user_cursor(&waiting).to_string();
    assert_eq!(
        starts(&waiting),
        [(lead, user.clone()), (bea, user.clone()), (cy, user)]
    );
    let turns: Vec<i64> = of_kind(&waiting, "ai_started")
        .iter()
        .map(|event| event.cursor)
        .collect();
    assert_eq!(endings(&waiting), ended(&[lead], "assistant", "tools done"));
    let asked = |bot: i64| {
        of_kind(&waiting, "approval_requested")
            .iter()
            .find(|event| event.bot_id == bot)
            .map(|event| event.approval_id)
            .expect("an approval of the bot")
    };
    let (bea_call, cy_call) = (asked(bea), asked(cy));
    assert_eq!(
        env.approval(bea_call).await,
        ("pending".to_owned(), Some(turns[1]))
    );
    assert_eq!(
        env.approval(cy_call).await,
        ("pending".to_owned(), Some(turns[2]))
    );
    assert_eq!(
        env.live(room).await,
        (Some(turns[1]), vec![turns[2]], false)
    );

    // Cy's denial ends only Cy's turn; Bea's call still waits.
    assert_eq!(env.chat.decide(env.device, cy_call, false).await, Ok(None));
    env.wait_until(start, room, |events| {
        of_kind(events, "assistant").len() == 2
    })
    .await;
    assert_eq!(
        env.approval(bea_call).await,
        ("pending".to_owned(), Some(turns[1]))
    );
    assert_eq!(env.live(room).await, (Some(turns[1]), vec![], false));
    assert_eq!(env.chat.decide(env.device, bea_call, true).await, Ok(None));
    assert_eq!(task.await.expect("join"), Ok(()));

    let all = in_session(env.after(start).await, room);
    assert_eq!(
        endings(&all),
        ended(&[lead, bea, cy], "assistant", "tools done")
    );
    let decided: Vec<(String, i64, i64, String)> = all
        .iter()
        .filter(|event| event.kind.starts_with("approval_"))
        .map(|event| {
            (
                event.kind.clone(),
                event.bot_id,
                event.approval_id,
                event.text.clone(),
            )
        })
        .filter(|row| row.0 != "approval_requested")
        .collect();
    assert_eq!(
        decided,
        [
            ("approval_denied".to_owned(), cy, cy_call, String::new()),
            ("approval_approved".to_owned(), bea, bea_call, String::new()),
        ]
    );
    let callers: Vec<i64> = of_kind(&all, "ai_tool")
        .iter()
        .map(|event| event.bot_id)
        .collect();
    assert_eq!(callers, [lead], "only the lead's call ran at once");
    assert_eq!(env.live(room).await, (None, vec![], false));
    env.finish().await;
}

/// A reply to a message addressed to its member alone that starts by
/// asking several other members, `@all` included, gets one answer from
/// each of them at the same time, never from the asker itself; so does the
/// lead's reply to a message naming nobody; their
/// replies ask nobody, even when they start with mentions, and neither do
/// replies to a message the user addressed to several members. Each asked
/// member sees the room up to the question and is told who asked it and
/// who else was asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_asking_several_members_gets_one_answer_from_each_and_no_more() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let (cy, _) = env.bot("Cy").await;
    let room = env.group(lead, &[lead, bea, cy], "Trio").await;
    // Every reply on the shared account asks everyone again.
    let question = "@all 다들 한 줄씩 자기소개 해줄래?";
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas_for(TOKEN_A, &[question]);
    env.fakes.forget_runs();

    let asked = "다들 자기소개해봐";
    let turns = env.say(room, asked).await;
    let user = user_cursor(&turns).to_string();
    assert_eq!(of_kind(&turns, "user").len(), 1, "{turns:?}");
    assert_eq!(
        starts(&turns),
        [(lead, String::new()), (bea, user.clone()), (cy, user)]
    );
    assert_eq!(
        endings(&turns),
        ended(&[lead, bea, cy], "assistant", question)
    );
    // The question was stored before anyone was asked.
    let asking = of_kind(&turns, "assistant")
        .iter()
        .find(|event| event.bot_id == lead)
        .expect("the lead's question")
        .cursor;
    assert!(
        of_kind(&turns, "ai_started")[1..]
            .iter()
            .all(|event| event.cursor > asking),
        "{turns:?}"
    );
    assert!(
        turns.iter().all(|event| event.actor_id == env.device),
        "{turns:?}"
    );

    let (prompt, guidance) = env.run_of(lead);
    assert_eq!(group_block(&prompt).1, asked);
    for absent in ["not to you", "together with"] {
        assert!(!prompt.contains(absent), "{absent}: {prompt}");
    }
    for present in ["Bringing in other participants:", "How to talk:"] {
        assert!(guidance.contains(present), "{present}: {guidance}");
    }
    for (bot, peer) in [(bea, cy), (cy, bea)] {
        let (prompt, guidance) = env.run_of(bot);
        let (lines, text) = group_block(&prompt);
        assert_eq!(text, asked);
        assert_eq!(
            transcript(&lines),
            [said("croffle", question)],
            "the room up to the question: {prompt}"
        );
        for present in [
            asked_by(lead),
            format!("It brought in bot_id {peer} at the same time"),
        ] {
            assert!(prompt.contains(&present), "{present}: {prompt}");
        }
        assert!(!prompt.contains("together with"), "{prompt}");
        assert!(
            guidance.contains("Brought in by a participant:"),
            "{guidance}"
        );
    }

    // Replies to a message addressed to several members ask nobody.
    env.fakes.forget_runs();
    let both = "@Bea @Cy 같이 봐줘";
    let turns = env.say(room, both).await;
    let user = user_cursor(&turns).to_string();
    assert_eq!(starts(&turns), [(bea, user.clone()), (cy, user)]);
    assert_eq!(endings(&turns), ended(&[bea, cy], "assistant", question));
    assert_eq!(env.ran(), {
        let mut ran = vec![bea, cy];
        ran.sort_unstable();
        ran
    });

    // A member asking itself and the lead by ID asks only the lead.
    let reply = format!("@Bea @#{lead} @Bea 둘 다 어때?");
    env.fakes.deltas_for(TOKEN_A, &[reply.as_str()]);
    env.fakes.forget_runs();
    let turns = env.say(room, "@Bea 리드한테도 물어봐").await;
    let user = user_cursor(&turns).to_string();
    assert_eq!(starts(&turns), [(bea, String::new()), (lead, user)]);
    assert_eq!(endings(&turns), ended(&[lead, bea], "assistant", &reply));
    let (prompt, _) = env.run_of(lead);
    assert!(prompt.contains(&asked_by(bea)), "{prompt}");
    assert!(!prompt.contains("at the same time"), "{prompt}");
    env.finish().await;
}
