//! `/images {"op":"generate"}` with a fake `codex` CLI and no node.

use std::fs;

use tempfile::TempDir;

use super::*;
use crate::ai::Ai;
use crate::channels::testing::codex;
use crate::settings;

const PROMPT: &str = "A quiet harbor at dawn";

/// An [`Engine`] whose bot can have pictures made by the account `Work`.
struct Studio {
    engine: Engine,
    dir: TempDir,
    account: i64,
}

impl Studio {
    async fn open() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let cli = codex(dir.path());
        let ai = Ai::new(dir.path().join("ai")).with_bins(cli.clone(), cli);
        let engine = Engine::with(|pool| AppState::with_ai(pool, ai)).await;
        let account = sqlx::query_scalar(
            "INSERT INTO croffle.ai_accounts (provider, label, dir) \
             VALUES ('codex', 'Work', repeat('a', 32)) RETURNING id",
        )
        .fetch_one(&engine.database.pool)
        .await
        .expect("an account");
        Self {
            engine,
            dir,
            account,
        }
    }

    /// Sets what the CLI does in each turn from now on.
    fn plan(&self, plan: &str) {
        fs::write(self.dir.path().join("plan"), plan).expect("a plan");
    }

    /// Makes it draw `data`.
    fn draws(&self, data: &str) {
        self.plan(&format!("begin; picture '{data}'; answer DONE"));
    }

    /// The input of each turn of the CLI so far.
    fn turns(&self) -> Vec<Value> {
        let turns = fs::read_to_string(self.dir.path().join("turns")).unwrap_or_default();
        turns
            .lines()
            .map(|line| {
                let mut turn: Value = serde_json::from_str(line).expect("a request");
                turn["params"]["input"].take()
            })
            .collect()
    }

    async fn generate(&self, body: Value) -> Result<String, Fault> {
        let mut request = json!({"op": "generate", "prompt": PROMPT});
        for (name, value) in body.as_object().expect("fields") {
            request[name] = value.clone();
        }
        self.engine.call(ApprovalMode::Auto, &request).await
    }

    /// [`Studio::generate`] that shows a picture; answers its event.
    async fn made(&self, body: Value) -> i64 {
        let answer = self.generate(body).await.expect("an answer");
        let answer: Value = serde_json::from_str(&answer).expect(&answer);
        let event = answer["event"].as_i64().expect("an event");
        assert_eq!(
            answer,
            json!({"sent": 1, "event": event, "account": "Work"})
        );
        event
    }

    async fn choose(&self, images: Value) {
        let engine = &self.engine;
        let mut tx = engine.database.pool.begin().await.expect("begin");
        let key = settings::images_key(engine.bot);
        settings::put(&mut tx, engine.device, &key, &images, false)
            .await
            .expect("a choice");
        tx.commit().await.expect("commit");
    }
}

fn png(data: &str) -> (String, Vec<u8>) {
    (PNG.to_owned(), bytes(data))
}

#[test]
fn a_request_for_a_picture_has_a_prompt_and_few_references() {
    let parse = |body: &Value| match Request::parse(&body.to_string())? {
        Request::Generate(_) => Ok(()),
        Request::Show(_) => panic!("a picture is to be made: {body}"),
    };
    let most = vec![json!({"image": 0}); 5];
    for good in [
        json!({"op": "generate", "prompt": PROMPT}),
        json!({"op": "generate", "prompt": PROMPT, "images": most, "caption": "Dawn"}),
        json!({"op": "generate", "prompt": PROMPT, "images": [
            inline(RED), {"screenshot": 3}, {"path": "a.png"}, {"image": 12, "index": 1},
        ]}),
    ] {
        assert_eq!(parse(&good), Ok(()), "{good}");
    }
    let secret = format!("Draw Authorization: Bearer {}", "Ab1".repeat(8));
    for bad in [
        json!({"op": "generate"}),
        json!({"op": "generate", "prompt": " "}),
        json!({"op": "generate", "prompt": "a".repeat(8 * 1024 + 1)}),
        json!({"op": "generate", "prompt": secret}),
        json!({"op": "generate", "prompt": PROMPT, "caption": secret}),
        json!({"op": "generate", "prompt": PROMPT, "size": "large"}),
        json!({"op": "generate", "prompt": PROMPT, "images": vec![json!({"image": 0}); 6]}),
        json!({"op": "generate", "prompt": PROMPT, "images": [{"image": -1}]}),
        json!({"op": "generate", "prompt": PROMPT, "images": [{"image": 1, "index": -1}]}),
        json!({"op": "generate", "prompt": PROMPT, "images": [{"image": 1, "path": "a.png"}]}),
        json!({"op": "edit", "prompt": PROMPT}),
        json!({"op": "generate", "images": [inline(RED)]}),
    ] {
        assert_eq!(parse(&bad), Err(Fault::Invalid), "{bad}");
    }
}

#[tokio::test]
async fn a_picture_is_made_shown_and_changed_later_by_its_event() {
    let mut studio = Studio::open().await;
    studio.draws(RED);
    let first = studio.made(json!({"caption": "Harbor"})).await;
    let result = json!({"account": studio.account}).to_string();
    assert_eq!(
        studio.engine.logged().await,
        [
            event("ai_tool", "/images generate", 0),
            event("result", &result, 0),
            event("assistant_images", "Harbor", 1),
        ]
    );
    let log = studio.engine.log().await;
    assert_eq!((log[1].call_id, log[2].cursor), (log[0].cursor, first));
    assert_eq!(studio.engine.stored(first).await, [png(RED)]);

    studio.draws(BLUE);
    let second = studio.made(json!({"images": [{"image": first}]})).await;
    assert_eq!(studio.engine.stored(second).await, [png(BLUE)]);
    let turns = studio.turns();
    assert_eq!(turns[0].as_array().map(Vec::len), Some(1), "{turns:?}");
    assert_eq!(turns[1][0]["url"], inline(RED));

    // The message being answered has a picture of its own.
    let engine = &mut studio.engine;
    let user = v1::Event {
        kind: "user".to_owned(),
        bot_id: engine.bot,
        session_id: engine.session,
        text: "Like this".to_owned(),
        image_count: 1,
        ..v1::Event::default()
    };
    let user = engine.state.events.append(engine.device, user).await;
    let user = user.expect("a message").cursor;
    let mut tx = engine.database.pool.begin().await.expect("begin");
    let picture = Picture::new(PNG, bytes(BLUE)).expect("a picture");
    images::save(&mut tx, user, &[picture]).await.expect("save");
    tx.commit().await.expect("commit");
    engine.begin(engine.session).await;
    studio.made(json!({"images": [{"image": 0}]})).await;
    assert_eq!(studio.turns()[2][0]["url"], inline(BLUE));

    // Another chat of the same bot, and a picture the message does not have.
    let engine = &mut studio.engine;
    let home = engine.session;
    let other: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'Other') RETURNING id",
    )
    .bind(engine.bot)
    .fetch_one(&engine.database.pool)
    .await
    .expect("add a chat");
    engine.begin(other).await;
    for reference in [
        json!({"image": first}),
        json!({"image": user}),
        json!({"image": 0}),
    ] {
        let refused = studio.generate(json!({"images": [reference]})).await;
        let refused = refused.expect("an answer");
        assert!(refused.starts_with("error: invalid. "), "{refused}");
    }
    studio.engine.begin(home).await;
    let refused = studio
        .generate(json!({"images": [{"image": first, "index": 1}]}))
        .await;
    assert!(refused.expect("an answer").starts_with("error: invalid. "));
    assert_eq!(
        studio.engine.logged().await,
        [
            event("ai_tool", "/images generate", 0),
            event("error", "invalid", 0),
        ]
    );
    assert_eq!(studio.turns().len(), 3, "nothing more was made");
    let prompts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.events WHERE strpos(text, 'harbor') > 0")
            .fetch_one(&studio.engine.database.pool)
            .await
            .expect("events");
    assert_eq!(prompts, 0);

    // The copy of a message in a forked chat has the picture of the original.
    let copy: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.event_records \
             (actor_id, kind, bot_id, session_id, approval_id, text, image_count, origin) \
         SELECT actor_id, kind, bot_id, $2, approval_id, text, image_count, cursor \
         FROM croffle.events WHERE cursor = $1 RETURNING cursor",
    )
    .bind(user)
    .bind(other)
    .fetch_one(&studio.engine.database.pool)
    .await
    .expect("a copy");
    studio.engine.begin(other).await;
    studio.made(json!({"images": [{"image": copy}]})).await;
    assert_eq!(studio.turns()[3][0]["url"], inline(BLUE));
    studio.engine.database.drop().await;
}

#[tokio::test]
async fn a_picture_that_is_not_made_says_why_and_shows_nothing() {
    let studio = Studio::open().await;
    let failed = async |code: &str, outcome: Value| {
        let before = studio.engine.log().await.len();
        let answer = studio.generate(json!({"caption": "Harbor"})).await;
        let answer = answer.expect("a failure is an answer");
        assert!(answer.starts_with(&format!("error: {code}. ")), "{answer}");
        let logged = studio.engine.logged().await;
        let [started, ended] = &logged[before..] else {
            panic!("{logged:?}");
        };
        assert_eq!(*started, event("ai_tool", "/images generate", 0));
        assert_eq!((ended.0.as_str(), ended.2), ("error", 0));
        assert_eq!(serde_json::from_str::<Value>(&ended.1).ok(), Some(outcome));
        answer
    };
    let account = studio.account;
    studio.plan("begin; failed null; answer 'DECLINED: no harbors today'");
    let answer = failed("refused", json!({"why": "refused", "account": account})).await;
    assert!(answer.contains(r#""no harbors today""#), "{answer}");
    assert!(answer.contains("Never reword it"), "{answer}");

    studio.plan("begin; failed '{\"type\":\"usageLimitExceeded\",\"resetsAt\":null}'; answer x");
    let answer = failed("limited", json!({"why": "limited", "account": account})).await;
    assert!(answer.contains("Work (limited)"), "{answer}");

    studio.draws(RED);
    studio.choose(json!({"mode": "off"})).await;
    failed("off", json!({"why": "off"})).await;
    studio.choose(json!({"mode": "auto"})).await;
    sqlx::query("DELETE FROM croffle.ai_accounts")
        .execute(&studio.engine.database.pool)
        .await
        .expect("remove the account");
    failed("no_account", json!({"why": "no_account"})).await;
    assert_eq!(studio.turns().len(), 2);
    studio.engine.database.drop().await;
}

#[tokio::test]
async fn a_cancelled_turn_gets_no_picture() {
    let studio = Studio::open().await;
    let hold = studio.dir.path().join("hold");
    fs::write(&hold, "").expect("hold the CLI");
    studio.plan(&format!(
        "begin; while [ -e '{}' ]; do sleep 0.02; done; picture '{RED}'; answer DONE",
        hold.display()
    ));
    let cancelling = async {
        while studio.turns().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let (device, session) = (studio.engine.device, studio.engine.session);
        let chat = &studio.engine.state.chat;
        let cancelled = chat.cancel(device, session, studio.engine.turn).await;
        cancelled.expect("cancel the turn");
        fs::remove_file(&hold).expect("let it draw");
    };
    let both = async { tokio::join!(studio.generate(json!({})), cancelling) };
    let (made, ()) = tokio::time::timeout(WAIT, both).await.expect("in time");
    assert_eq!(made, Err(Fault::Conflict));
    assert_eq!(
        studio.engine.logged().await,
        [event("ai_tool", "/images generate", 0)]
    );
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.chat_images")
        .fetch_one(&studio.engine.database.pool)
        .await
        .expect("pictures");
    assert_eq!(stored, 0);
    studio.engine.database.drop().await;
}

/// The approval names what is loaded and never the prompt; a denial, like a
/// chat nobody sees, has nothing made.
#[tokio::test]
async fn nothing_is_made_without_its_references_or_a_place_for_it() {
    let mut studio = Studio::open().await;
    studio.draws(RED);
    let body = json!({
        "op": "generate", "prompt": PROMPT,
        "images": ["https://pictures.example.com/a.png", inline(RED)],
    });
    let (denied, ()) = tokio::join!(
        studio.engine.call(ApprovalMode::Manual, &body),
        studio.engine.decide(false, || ()),
    );
    assert_eq!(denied, Err(Fault::Forbidden));
    let logged = studio.engine.logged().await;
    let shown = r#"/images generate {"images":["pictures.example.com","inline"]}"#;
    assert_eq!(logged[0], event("approval_requested", shown, 0));
    assert!(logged.iter().all(|(kind, ..)| kind != "ai_tool"));

    let channel: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Channel', true) RETURNING id",
    )
    .bind(studio.engine.bot)
    .fetch_one(&studio.engine.database.pool)
    .await
    .expect("add a channel chat");
    studio.engine.begin(channel).await;
    let hidden = studio.generate(json!({})).await.expect("an answer");
    assert!(hidden.starts_with("error: forbidden. "), "{hidden}");
    assert!(studio.turns().is_empty());
    studio.engine.database.drop().await;
}
