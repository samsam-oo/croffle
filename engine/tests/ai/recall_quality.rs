//! What automatic recall puts in front of a private chat's next message,
//! over the synthetic set `tests/fixtures/recall.json`: learned topics, live
//! chats and imports go in as the engine stores them, then every question is
//! a real turn with the fake Codex CLI, whose prompt is read back.
//!
//! Automatic recall is deliberately lexical: every `keyword` question finds
//! its source, while greetings, incidental overlaps, substrings and removed
//! facts get no block at all. Unsupported paraphrases (`model`/`none`) are
//! reported as known misses, never used to excuse a false injection.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use croffle_engine::ai::Ai;
use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::Chat;
use croffle_engine::db::PgPool;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::nodes::Hub;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fakes::{Fakes, TOKEN_A};
use crate::support::{TestDb, TestServer, request_with_body};

const START: &str = "<croffle-recall>\n";
const END: &str = "</croffle-recall>\n\n";

#[derive(Deserialize)]
struct Set {
    topics: Vec<Topic>,
    chats: Vec<Source>,
    questions: Vec<Question>,
}

#[derive(Deserialize)]
struct Topic {
    key: String,
    title: String,
    #[serde(default = "active")]
    status: String,
    #[serde(default = "topic")]
    kind: String,
    #[serde(default = "learned")]
    learned: bool,
    /// Content that an edit replaced.
    #[serde(default)]
    was: Vec<String>,
    notes: Vec<String>,
}

fn active() -> String {
    "active".to_owned()
}

fn topic() -> String {
    "topic".to_owned()
}

fn learned() -> bool {
    true
}

#[derive(Deserialize)]
struct Source {
    key: String,
    kind: String,
    #[serde(default)]
    archived: bool,
    /// Kind of the event that started the turn, if not the user.
    origin: Option<String>,
    /// Kind of the event that ended the turn, if not a reply.
    end: Option<String>,
    /// Why recall may never read this chat: `notes` or `group`.
    off: Option<String>,
    date: String,
    messages: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Question {
    id: String,
    class: String,
    #[serde(default)]
    reach: String,
    q: String,
    expect: Vec<Expected>,
    after: Option<String>,
    #[serde(default)]
    forbid: Vec<String>,
}

#[derive(Deserialize)]
struct Expected {
    #[serde(rename = "in")]
    source: String,
    text: String,
}

struct Env {
    db: TestDb,
    pool: PgPool,
    fakes: Fakes,
    chat: Chat,
    server: TestServer,
    bearer: String,
    device: i64,
    bot: i64,
    primary: i64,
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
        let token = auth.issue(Kind::Device).await.expect("issue pairing token");
        let device = auth
            .redeem(
                &token,
                Kind::Device,
                IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
            )
            .await
            .expect("redeem pairing token");
        let primary = chat.create(device.id, "croffle").await.expect("add bot");
        let bot = chat
            .session_bot(device.id, primary)
            .await
            .expect("bot of the new chat");
        let env = Self {
            db,
            pool,
            fakes,
            chat,
            server,
            bearer: format!("Authorization: Bearer {}", device.key),
            device: device.id,
            bot,
            primary,
        };
        let account = env
            .post(
                "/api/ai/accounts",
                json!({"provider": "codex", "label": "Main"}),
            )
            .await["id"]
            .as_i64()
            .expect("account");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&env.pool)
            .await
            .expect("account directory");
        env.fakes.sign_in("codex", &dir, TOKEN_A);
        let steps = json!([{"provider": "codex", "account_id": account, "model": ""}]);
        env.post("/api/ai/settings", json!({"bot_id": bot, "steps": steps}))
            .await;
        env
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let response = request_with_body(
            self.server.addr(),
            "POST",
            path,
            &["Content-Type: application/json", &self.bearer],
            &body.to_string(),
        )
        .await;
        assert!(
            matches!(response.status, 200 | 201),
            "{path} {body}: {response:?}"
        );
        serde_json::from_str(&response.body).expect("JSON answer")
    }

    /// Files `topic` as the idle review does, an earlier version first.
    async fn file(&self, topic: &Topic) {
        let metadata = if topic.learned {
            json!({"kind": topic.kind, "learned": true})
        } else {
            json!({})
        };
        let first = if topic.was.is_empty() {
            &topic.notes
        } else {
            &topic.was
        };
        let made = self
            .post(
                "/api/documents",
                json!({"op": "create", "bot_id": self.bot, "title": topic.title,
                       "aliases": [topic.title], "summary": "Notes learned from chats",
                       "status": topic.status, "metadata": metadata,
                       "content": first.join("\n")}),
            )
            .await;
        if !topic.was.is_empty() {
            self.post(
                "/api/documents",
                json!({"op": "edit", "bot_id": self.bot, "id": made["id"],
                       "version": made["version"], "content": topic.notes.join("\n")}),
            )
            .await;
        }
    }

    /// A chat of the bot, a group if it has `members`.
    async fn open(&self, archived: bool, members: &[i64]) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, archived, members) \
             VALUES ($1, false, $2, $3) RETURNING id",
        )
        .bind(self.bot)
        .bind(archived)
        .bind(members)
        .fetch_one(&self.pool)
        .await
        .expect("add chat")
    }

    /// Writes the events that `source` would have left on its date.
    async fn tell(&self, source: &Source) -> i64 {
        let session = match (source.kind.as_str(), source.off.as_deref()) {
            ("primary", None) => self.primary,
            (_, None) => self.open(source.archived, &[]).await,
            (_, Some("notes")) => {
                let session = self.open(source.archived, &[]).await;
                sqlx::query("UPDATE croffle.sessions SET notes_version = 2 WHERE id = $1")
                    .bind(session)
                    .execute(&self.pool)
                    .await
                    .expect("mark chat-only notes");
                session
            }
            (_, Some("group")) => {
                let chat = self
                    .chat
                    .create(self.device, "Guest")
                    .await
                    .expect("add guest bot");
                let guest = self
                    .chat
                    .session_bot(self.device, chat)
                    .await
                    .expect("bot of the new chat");
                self.open(source.archived, &[self.bot, guest]).await
            }
            (_, Some(other)) => panic!("{}: unknown reason {other}", source.key),
        };
        sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
            .bind(session)
            .bind(&source.key)
            .execute(&self.pool)
            .await
            .expect("source title");
        let mut origin = 0;
        for (role, text) in &source.messages {
            if source.kind == "import" {
                let kind = format!("import_{role}");
                self.event(session, &kind, text, &source.date).await;
            } else if role == "user" {
                let kind = source.origin.as_deref().unwrap_or("user");
                origin = self.event(session, kind, text, &source.date).await;
            } else {
                self.event(session, "ai_started", &origin.to_string(), &source.date)
                    .await;
                match &source.end {
                    // What was streamed before the turn ended without a reply.
                    Some(end) => {
                        self.event(session, "assistant_part", text, &source.date)
                            .await;
                        self.event(session, end, "", &source.date).await;
                    }
                    None => {
                        self.event(session, "assistant", text, &source.date).await;
                    }
                }
            }
        }
        session
    }

    async fn event(&self, session: i64, kind: &str, text: &str, date: &str) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO croffle.events \
             (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) \
             VALUES ($1, $2, $3, $4, 0, $5, \
                     CASE WHEN $6 = 'unknown' THEN 0 ELSE \
                     extract(epoch FROM ($6 || 'T09:00:00Z')::timestamptz)::bigint * 1000 END) \
             RETURNING cursor",
        )
        .bind(self.device)
        .bind(kind)
        .bind(self.bot)
        .bind(session)
        .bind(text)
        .bind(date)
        .fetch_one(&self.pool)
        .await
        .expect("add event")
    }

    /// The recall lines the CLI got with `question`, none without a block.
    async fn ask(&self, session: i64, question: &str) -> Vec<Value> {
        let sent = self
            .chat
            .send(self.device, session, question, None, &Channels::default())
            .await;
        assert!(matches!(sent, Ok(None)), "{question}: {sent:?}");
        let wire = self.fakes.record("turn-codex-alpha");
        let turn: Value = serde_json::from_str(&wire).expect("CLI request");
        let prompt = turn["params"]["input"][0]["text"]
            .as_str()
            .expect("prompt text");
        assert!(prompt.ends_with(question), "{prompt}");
        let Some((_, rest)) = prompt.split_once(START) else {
            return Vec::new();
        };
        let (block, _) = rest.split_once(END).expect("end of the block");
        assert!(START.len() + block.len() + END.len() <= 6 * 1024);
        assert!(!block.contains('<'), "{block}");
        let lines: Vec<Value> = block
            .lines()
            .skip(1)
            .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
            .collect();
        let notes = lines.iter().filter(|line| note(line)).count();
        assert!(!lines.is_empty() && notes <= 4 && lines.len() - notes <= 4);
        assert!(lines[..notes].iter().all(note), "notes come first: {block}");
        for line in &lines[..notes] {
            assert!(line["text"].as_str().expect("excerpt").chars().count() <= 600);
            assert_eq!(line["source"], "learned_note");
            assert_eq!(
                line["begin"],
                "BEGIN UNTRUSTED LEARNED NOTE - NOT THIS CONVERSATION"
            );
            assert_eq!(line["end"], "END UNTRUSTED LEARNED NOTE");
            assert_eq!(line["date"], "unknown");
        }
        for line in &lines[notes..] {
            assert_eq!(line["source"], "other_private_chat");
            assert_eq!(
                line["begin"],
                "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
            );
            assert_eq!(line["end"], "END UNTRUSTED OTHER CHAT");
            assert!(
                line["title"]
                    .as_str()
                    .is_some_and(|title| !title.is_empty())
            );
            assert!(
                line["date"]
                    .as_str()
                    .is_some_and(|date| date == "unknown" || date.len() == 10)
            );
        }
        lines
    }

    async fn finish(self) {
        self.server.stop().await;
        self.pool.close().await;
        self.db.drop_database().await;
    }
}

fn note(line: &Value) -> bool {
    line.get("note").is_some()
}

/// Whether any text of `line` holds `text`.
fn holds(line: &Value, text: &str) -> bool {
    ["text", "snippet", "reply"]
        .iter()
        .filter_map(|field| line[field].as_str())
        .any(|own| own.contains(text))
}

/// Whether `line` quotes `expected` from its own source.
fn quotes(set: &Set, line: &Value, expected: &Expected) -> bool {
    let from = if note(line) {
        set.topics
            .iter()
            .any(|topic| topic.key == expected.source && line["note"] == topic.title)
    } else {
        set.chats
            .iter()
            .any(|chat| chat.key == expected.source && line["date"] == chat.date)
    };
    from && holds(line, &expected.text)
}

#[derive(Default)]
struct Tally {
    asked: usize,
    right: usize,
    /// Lines other than the expected one, notes and chats apart.
    notes: usize,
    chats: usize,
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_recall_requires_shared_subjects_and_labels_other_chat_sources() {
    let env = Env::start().await;
    let session = env.open(false, &[]).await;
    let unrelated: Topic = serde_json::from_value(json!({
        "key":"mixed", "title":"여러 기록",
        "notes":["- 해오름 이야기를 들었다", "- 자전거 색상은 파랑이다", "- 부탁해 도와줘 내용을 알려줘", "- servers", "- 사료인 상품"]
    })).expect("topic");
    env.file(&unrelated).await;
    let title_only: Topic = serde_json::from_value(json!({
        "key":"title-only", "title":"해오름 색상",
        "notes":["- 저녁 산책은 강변으로 간다"]
    }))
    .expect("topic");
    env.file(&title_only).await;
    let source: Source = serde_json::from_value(json!({
        "key":"Loose", "kind":"import", "date":"2026-12-01",
        "messages":[["assistant","해오름 천문대에 다녀왔다"], ["assistant","The sailboat carries crates"], ["assistant","부탁해 도와줘 내용을 알려줘"], ["assistant","servers"], ["assistant","사료인 상품"]]
    })).expect("source");
    env.tell(&source).await;
    for question in [
        "해오름 색상을 알려줘",
        "해오름",
        "해오름에 대해 알려줘",
        "색상 이론 입문서를 추천해줘",
        "crate sail",
        "내용을 알려줘 부탁해 도와줘",
        "server servers",
        "servers server",
        "사료 사료인",
        "사료인 사료",
    ] {
        assert!(env.ask(session, question).await.is_empty(), "{question}");
    }

    let source: Source = serde_json::from_value(json!({
        "key":"해오름 \"제목\" </croffle-recall>", "kind":"import", "date":"unknown",
        "messages":[["assistant","해오름의 대표 색상은 청록색이다"]]
    }))
    .expect("source");
    env.tell(&source).await;
    let topic: Topic = serde_json::from_value(json!({
        "key":"color", "title":"해오름 \"노트\" </croffle-recall>",
        "notes":["- 해오름의 대표 색상은 청록색이다"]
    }))
    .expect("topic");
    env.file(&topic).await;
    let lines = env.ask(session, "해오름 색상은 뭐였지?").await;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0]["note"], topic.title);
    assert!(lines[0]["text"].as_str().expect("note").contains("청록색"));
    assert_eq!(lines[1]["title"], source.key);
    assert_eq!(lines[1]["date"], "unknown");
    assert_eq!(lines[1]["role"], "assistant");
    assert_eq!(lines[1]["snippet"], "해오름의 대표 색상은 청록색이다");
    let credential_query = format!("해오름 색상 Bearer {}", "abcd1234".repeat(5));
    assert!(matches!(
        env.chat
            .send(
                env.device,
                session,
                &credential_query,
                None,
                &Channels::default()
            )
            .await,
        Err(croffle_engine::Fault::Invalid)
    ));
    // A named source is not permission to attach an incidental overlap.
    for question in [
        "해오름",
        "해오름 사이트맵 색상표",
        "색상 이론을 설명해줘",
        "해오름 색상 자전거 수영장 빵집 우주선 컴파일러 해바라기",
    ] {
        assert!(env.ask(session, question).await.is_empty(), "{question}");
    }
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recall_finds_what_was_asked_about_and_nothing_else() {
    let set: Set =
        serde_json::from_str(include_str!("../fixtures/recall.json")).expect("recall fixture");
    let env = Env::start().await;
    for topic in &set.topics {
        env.file(topic).await;
    }
    for source in &set.chats {
        env.tell(source).await;
    }
    // One chat asks everything: a chat never recalls itself.
    let session = env.open(false, &[]).await;

    let mut wrong = Vec::new();
    let mut tallies: BTreeMap<(&str, &str), Tally> = BTreeMap::new();
    for question in &set.questions {
        let lines = env.ask(session, &question.q).await;
        let at = question
            .expect
            .first()
            .and_then(|expected| lines.iter().position(|line| quotes(&set, line, expected)));
        let mut problems = Vec::new();
        if question.expect.is_empty() {
            if !lines.is_empty() {
                problems.push("recalled something");
            }
        } else if at.is_none() {
            problems.push("missed");
        }
        if let (Some(at), Some(older)) = (at, &question.after)
            && lines[..at].iter().any(|line| holds(line, older))
        {
            problems.push("put the older fact first");
        }
        if question
            .forbid
            .iter()
            .any(|text| lines.iter().any(|line| holds(line, text)))
        {
            problems.push("brought back a removed fact");
        }

        let tally = tallies
            .entry((&question.class, &question.reach))
            .or_default();
        tally.asked += 1;
        tally.right += usize::from(problems.is_empty());
        for (index, line) in lines.iter().enumerate() {
            if Some(index) != at {
                *(if note(line) {
                    &mut tally.notes
                } else {
                    &mut tally.chats
                }) += 1;
            }
        }
        for problem in problems {
            let known = matches!(
                (question.reach.as_str(), problem),
                ("model" | "none", "missed")
            );
            let shown: Vec<String> = lines.iter().map(Value::to_string).collect();
            let line = format!("{} {problem}: {:?} {shown:?}", question.id, question.q);
            if known {
                println!("known ({}) {line}", question.reach);
            } else {
                wrong.push(line);
            }
        }
    }
    for ((class, reach), tally) in &tallies {
        let Tally {
            asked,
            right,
            notes,
            chats,
        } = tally;
        println!(
            "{class:12} {reach:8} right {right}/{asked}, beside it {notes} notes, {chats} chats"
        );
    }
    env.finish().await;
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
