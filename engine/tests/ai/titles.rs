//! Automatic chat titles end to end: the engine's helper model names a
//! chat created as `New chat`, direct or group, from its first stored
//! message, in the background and once; a rename by hand and a revoked
//! device win over it, and whatever goes wrong leaves the chat under its
//! first message. The fakes are in [`crate::fakes`]; no test runs a real
//! CLI or uses a real credential.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::Chat;
use croffle_engine::db::PgPool;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::fakes::{self, Fakes, TOKEN_A};
use crate::support::{self, TestDb, TestServer};

/// Longest wait for a title or a fake to react.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);
const JSON: &str = "Content-Type: application/json";
const TREE: &str = "/api/chat/tree";

mod auto_organize;

/// An engine whose first bot answers through the fake Claude account
/// `alpha`, already known to be signed in, as the helper model does.
struct Env {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    chat: Chat,
    auth: Auth,
    server: TestServer,
    device: i64,
    key: String,
    bot: i64,
    account: i64,
}

impl Env {
    async fn start() -> Self {
        let db = TestDb::migrated().await;
        let pool = db.pool().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home())
            .with_bins(fakes.codex(), fakes.claude())
            .with_limits(Duration::from_secs(20), Duration::from_secs(60));
        let state = AppState::with_ai(pool.clone(), ai.clone());
        let chat = Chat::new(pool.clone(), state.events().clone(), ai, Hub::default());
        let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
        let auth = Auth::new(pool.clone());
        let (device, key) = pair(&auth, 1).await;
        let session = chat.create(device, "croffle").await.expect("add bot");
        let bot = chat.session_bot(device, session).await.expect("its bot");
        let mut env = Self {
            db,
            pool,
            fakes,
            chat,
            auth,
            server,
            device,
            key,
            bot,
            account: 0,
        };
        let created = env
            .post(
                "/api/ai/accounts",
                &json!({"provider": "claude", "label": "Main"}),
            )
            .await;
        env.account = created["id"].as_i64().expect("account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(env.account)
            .fetch_one(&env.pool)
            .await
            .expect("read account directory");
        env.fakes.sign_in("claude", &dir, TOKEN_A);
        env.choose(env.bot).await;
        // The first reply records that the account is signed in.
        env.say(session, "hello").await;
        env
    }

    /// `POST` by the device, expected to succeed.
    async fn post(&self, path: &str, body: &Value) -> Value {
        let bearer = format!("Authorization: Bearer {}", self.key);
        let response = support::request_with_body(
            self.server.addr(),
            "POST",
            path,
            &[JSON, &bearer],
            &body.to_string(),
        )
        .await;
        assert!(matches!(response.status, 200 | 201), "{body}: {response:?}");
        serde_json::from_str(&response.body).expect("JSON answer")
    }

    async fn change(&self, body: Value) -> i64 {
        self.post(TREE, &body).await["id"].as_i64().expect("an ID")
    }

    /// A new chat of the first bot, or a group it leads with `others`.
    async fn new_chat(&self, others: &[i64], title: &str) -> i64 {
        let members: Vec<i64> = if others.is_empty() {
            Vec::new()
        } else {
            [&[self.bot][..], others].concat()
        };
        self.change(json!({"op": "chat", "bot_id": self.bot, "members": members,
            "title": title, "folder_id": null}))
            .await
    }

    async fn rename(&self, chat: i64, title: &str) {
        self.change(json!({"op": "rename", "kind": "chat", "id": chat, "title": title}))
            .await;
    }

    async fn choose(&self, bot: i64) {
        self.post(
            "/api/ai/settings",
            &json!({"bot_id": bot, "steps": [
                {"provider": "claude", "account_id": self.account, "model": ""}
            ]}),
        )
        .await;
    }

    async fn add_bot(&self, name: &str) -> i64 {
        let session = self.chat.create(self.device, name).await.expect("add bot");
        let bot = self
            .chat
            .session_bot(self.device, session)
            .await
            .expect("its bot");
        self.choose(bot).await;
        bot
    }

    /// The title of `chat` as the tree lists it.
    async fn title(&self, chat: i64) -> String {
        let bearer = format!("Authorization: Bearer {}", self.key);
        let response = support::request(self.server.addr(), "GET", TREE, &[&bearer]).await;
        let tree: Value = serde_json::from_str(&response.body).expect("JSON tree");
        tree["chats"]
            .as_array()
            .expect("chats")
            .iter()
            .find(|row| row["id"] == json!(chat))
            .and_then(|row| row["title"].as_str())
            .expect("the chat is listed")
            .to_owned()
    }

    async fn titled(&self, chat: i64, title: &str) {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let shown = self.title(chat).await;
            if shown == title {
                return;
            }
            assert!(tokio::time::Instant::now() < deadline, "still {shown:?}");
            tokio::time::sleep(POLL).await;
        }
    }

    /// Sends `text` from the device; the reply is finished on return.
    async fn say(&self, chat: i64, text: &str) {
        self.chat
            .send(self.device, chat, text, None, &Channels::default())
            .await
            .expect("chat answered");
    }

    /// Sends `text` from `device` in the background.
    fn spawn(&self, device: i64, chat: i64, text: &str) -> JoinHandle<Result<(), Fault>> {
        let (engine, text) = (self.chat.clone(), text.to_owned());
        tokio::spawn(async move {
            engine
                .send(device, chat, &text, None, &Channels::default())
                .await
                .map(drop)
        })
    }

    /// The opening messages the helper was asked to name so far.
    fn openings(&self) -> Vec<String> {
        self.fakes
            .lines("title-claude-alpha")
            .iter()
            .map(|line| {
                let request: Value = serde_json::from_str(line).expect("JSON user message");
                let content = &request["message"]["content"];
                let prompt = content
                    .as_str()
                    .or_else(|| content[0]["text"].as_str())
                    .expect("prompt text");
                let quoted = prompt.lines().last().expect("a last line");
                let quoted: Value = serde_json::from_str(quoted).expect("quoted message");
                quoted["opening_message"]
                    .as_str()
                    .expect("opening message")
                    .to_owned()
            })
            .collect()
    }

    /// Waits until the helper was asked for `count` titles.
    async fn asked(&self, count: usize) {
        self.recorded("title-claude-alpha", count).await;
    }

    /// Waits until the helper read its answer for `count` titles.
    async fn answered(&self, count: usize) {
        self.recorded("titled-claude-alpha", count).await;
    }

    async fn recorded(&self, name: &str, count: usize) {
        let deadline = tokio::time::Instant::now() + WAIT;
        while self.fakes.lines(name).len() < count {
            assert!(tokio::time::Instant::now() < deadline, "{count} in {name}");
            tokio::time::sleep(POLL).await;
        }
    }

    /// The running turn of `chat`, once one runs.
    async fn turn(&self, chat: i64) -> i64 {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let turn: Option<i64> =
                sqlx::query_scalar("SELECT ai_turn FROM croffle.sessions WHERE id = $1")
                    .bind(chat)
                    .fetch_one(&self.pool)
                    .await
                    .expect("read the turn");
            if let Some(turn) = turn {
                return turn;
            }
            assert!(tokio::time::Instant::now() < deadline, "a turn runs");
            tokio::time::sleep(POLL).await;
        }
    }

    async fn tree_events(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE kind = 'chat_tree'")
            .fetch_one(&self.pool)
            .await
            .expect("count chat_tree events")
    }

    async fn finish(self) {
        fakes::assert_no_secret(&self.pool, &[], &[TOKEN_A]).await;
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

async fn pair(auth: &Auth, host: u8) -> (i64, String) {
    let token = auth.issue(Kind::Device).await.expect("issue pairing token");
    let device = auth
        .redeem(
            &token,
            Kind::Device,
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, host)),
        )
        .await
        .expect("redeem pairing token");
    (device.id, device.key)
}

/// Derived list titles and latest-message previews render the stored label
/// before their cut, without changing the message or a saved literal title.
#[tokio::test(flavor = "multi_thread")]
async fn derived_titles_and_latest_previews_render_links_but_keep_saved_text() {
    use croffle_engine::chat::tree::latest;

    let env = Env::start().await;
    env.post("/api/chat/auto-organize", &json!({"enabled": false}))
        .await;
    let padding = "가".repeat(76);
    for (raw, title, preview) in [
        (
            format!("{padding}#[42:선택%40봇%23제목] 끝"),
            format!("{padding}#선택@"),
            format!("{padding}#선택@봇#제목 끝"),
        ),
        (
            "#[1:%23%5B2:literal%5D]".to_owned(),
            "##[2:literal]".to_owned(),
            "##[2:literal]".to_owned(),
        ),
        (
            "#[42:a\nb] #[01:invalid] #[42:unfinished".to_owned(),
            "#[42:a b] #[01:invalid] #[42:unfinished".to_owned(),
            "#[42:a b] #[01:invalid] #[42:unfinished".to_owned(),
        ),
    ] {
        let chat = env.new_chat(&[], "New chat").await;
        env.say(chat, &raw).await;
        assert_eq!(env.title(chat).await, title);
        let (cursor, stored): (i64, String) = sqlx::query_as(
            "SELECT cursor, text FROM croffle.events \
             WHERE session_id = $1 AND kind = 'user' ORDER BY cursor LIMIT 1",
        )
        .bind(chat)
        .fetch_one(&env.pool)
        .await
        .expect("stored opening");
        assert_eq!(stored, raw);
        let mut tx = env.pool.begin().await.expect("snapshot");
        let latest = latest::load(&mut tx, Some(&[chat]), cursor, false)
            .await
            .expect("latest user message");
        let message =
            serde_json::to_value(latest.get(&chat).expect("listed message")).expect("message JSON");
        assert_eq!(message["text"], preview);
    }
    let literal = "#[42:저장한 제목]";
    let chat = env.new_chat(&[], literal).await;
    assert_eq!(env.title(chat).await, literal);
    env.finish().await;
}

/// A direct chat is named while its first reply still runs and a group
/// after its replies, from the message without its mentions; each change
/// is one `chat_tree` event, and later messages ask for nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_message_names_direct_and_group_chats_in_the_background() {
    let env = Env::start().await;
    let other = env.add_bot("Bea").await;
    let direct = env.new_chat(&[], "New chat").await;
    let group = env.new_chat(&[other], "New chat").await;
    let changes = env.tree_events().await;

    env.fakes.title("\"Launch party.\"");
    env.fakes.plan("claude", TOKEN_A, "gate");
    let reply = env.spawn(env.device, direct, "Plan the launch party");
    env.titled(direct, "Launch party").await;
    assert!(
        !reply.is_finished(),
        "the title does not wait for the reply"
    );
    env.fakes.open_gate();
    assert_eq!(reply.await.expect("join"), Ok(()));

    env.fakes.plan("claude", TOKEN_A, "reply");
    env.fakes.title("여행 계획");
    env.fakes.hold_titles();
    // Finished replies: they do not wait for the title.
    env.say(group, "@all 여행 계획을 세워 줘").await;
    assert_eq!(env.title(group).await, "@all 여행 계획을 세워 줘");
    env.fakes.release_titles();
    env.titled(group, "여행 계획").await;

    assert_eq!(env.tree_events().await, changes + 2);
    env.fakes.title("Another pick");
    env.say(direct, "And the invitations").await;
    env.say(group, "그리고 숙소도").await;
    let last = env.new_chat(&[], "New chat").await;
    env.say(last, "@Bea Third chat").await;
    env.titled(last, "Another pick").await;
    assert_eq!(
        env.openings(),
        [
            "Plan the launch party",
            "여행 계획을 세워 줘",
            "@Bea Third chat"
        ]
    );
    assert_eq!(env.title(direct).await, "Launch party");
    assert_eq!(env.title(group).await, "여행 계획");
    env.finish().await;
}

/// While the helper still works, a rename by hand (even to the
/// placeholder) and a revocation of the sending device keep its title
/// out, but cancelling the reply does not.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_or_revocation_beats_a_pending_title_and_a_cancelled_reply_does_not() {
    let env = Env::start().await;
    let (guest, _) = pair(&env.auth, 2).await;
    let renamed = env.new_chat(&[], "New chat").await;
    let reset = env.new_chat(&[], "New chat").await;
    let revoked = env.new_chat(&[], "New chat").await;
    let cancelled = env.new_chat(&[], "New chat").await;
    env.fakes.title("AI pick");
    env.fakes.hold_titles();

    env.say(renamed, "First opening").await;
    env.asked(1).await;
    env.rename(renamed, "Mine").await;
    env.fakes.release_titles();
    env.answered(1).await;

    env.fakes.hold_titles();
    env.say(reset, "Second opening").await;
    env.asked(2).await;
    env.rename(reset, "New chat").await;
    env.fakes.release_titles();
    env.answered(2).await;

    env.fakes.hold_titles();
    assert_eq!(
        env.spawn(guest, revoked, "Third opening")
            .await
            .expect("join"),
        Ok(())
    );
    env.asked(3).await;
    env.auth.revoke(guest).await.expect("revoke the guest");
    env.fakes.release_titles();
    env.answered(3).await;

    env.fakes.plan("claude", TOKEN_A, "hang");
    env.fakes.hold_titles();
    let reply = env.spawn(env.device, cancelled, "Fourth opening");
    env.asked(4).await;
    let turn = env.turn(cancelled).await;
    env.chat
        .cancel(env.device, cancelled, turn)
        .await
        .expect("cancel the reply");
    assert_eq!(reply.await.expect("join"), Ok(()));
    env.fakes.release_titles();
    // The titles let go before this one had their whole run to be stored.
    env.titled(cancelled, "AI pick").await;

    assert_eq!(env.title(renamed).await, "Mine");
    assert_eq!(env.title(reset).await, "Second opening");
    assert_eq!(env.title(revoked).await, "Third opening");
    env.finish().await;
}

/// A failed helper or an answer that is no title (several lines, too
/// long, the placeholder, credential-shaped) leaves the chat under its
/// first message for good. A chat named by hand and a chat opened with a
/// node action never reach the helper.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_answer_keeps_the_first_message_and_some_chats_are_never_sent() {
    let env = Env::start().await;
    let named = env.new_chat(&[], "Notes").await;
    env.say(named, "Opening of a named chat").await;
    let action = env.new_chat(&[], "New chat").await;
    env.say(action, "/run uname -a").await;
    env.say(action, "What did that print?").await;

    let failed = env.new_chat(&[], "New chat").await;
    env.say(failed, "Opening without a helper answer").await;
    env.answered(1).await;
    let mut kept = vec![(failed, "Opening without a helper answer".to_owned())];
    for (n, answer) in [
        "Here is a title:\nLaunch plan",
        "long ".repeat(40).as_str(),
        "new CHAT",
        "ghp_0123456789abcdefghijABCDEFGHIJ012345",
    ]
    .into_iter()
    .enumerate()
    {
        env.fakes.title(answer);
        let chat = env.new_chat(&[], "New chat").await;
        let opening = format!("Opening {n}");
        env.say(chat, &opening).await;
        kept.push((chat, opening));
        // Read before the next answer replaces it.
        env.answered(kept.len()).await;
    }

    env.fakes.title("Good title");
    env.say(failed, "A second message").await;
    let last = env.new_chat(&[], "New chat").await;
    env.say(last, "Last opening").await;
    env.titled(last, "Good title").await;
    for (chat, opening) in &kept {
        assert_eq!(env.title(*chat).await, *opening);
    }
    assert_eq!(env.title(named).await, "Notes");
    assert_eq!(env.title(action).await, "/run uname -a");
    let mut expected: Vec<String> = kept.into_iter().map(|(_, opening)| opening).collect();
    expected.push("Last opening".to_owned());
    assert_eq!(env.openings(), expected);
    env.finish().await;
}
