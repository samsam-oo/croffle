//! A friend's question is a turn of the owner's bot with all of its tools:
//! what needs an approval waits for the owner's device, and the friend gets
//! only the answer.

use croffle_engine::config::ApprovalMode;
use croffle_engine::people;

use super::friends_tools::{PEOPLE, SOCIAL, choose, decide, until};
use super::*;
use crate::support::accounts::{Device, finish};

const PROMPTS: &str = "review-codex-alpha";
const ANSWERS: &str = "people-codex-alpha";
const DECLINE: &str = "I can’t answer that.";

struct Shared {
    harness: Harness,
    state: AppState,
    fakes: Fakes,
    owner: Device,
    friend: Device,
    bot: i64,
    helper: i64,
    room: Value,
}

impl Shared {
    /// The owner shares Guide, but not Helper, with a friend who opened a
    /// private chat with it.
    async fn start(mode: ApprovalMode) -> Self {
        let db = TestDb::migrated().await;
        let admin = db.pool().await;
        let pool = db::runtime(&admin).await.expect("runtime role");
        admin.close().await;
        let fakes = Fakes::new();
        fakes.install();
        let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
        let state = AppState::with_ai(pool.clone(), ai).with_approval_mode(mode);
        let server = TestServer::serve(http::router(state.clone()), IngressPolicy::default()).await;
        let harness = Harness { db, pool, server };
        let owner = Device::owner(&harness).await;
        let friend = owner.invite("mina").await;
        owner
            .post(SOCIAL, &json!({"op":"request", "username":"mina"}))
            .await;
        friend
            .post(SOCIAL, &json!({"op":"accept", "user":owner.user}))
            .await;
        owner.bot("Guide").await;
        owner.bot("Helper").await;
        let bots = owner.get("/api/bots").await;
        let bot = |name: &str| {
            let mut bots = bots.as_array().expect("bots").iter();
            bots.find(|b| b["name"] == name).expect("bot")["id"]
                .as_i64()
                .expect("bot ID")
        };
        let (bot, helper) = (bot("Guide"), bot("Helper"));
        choose(&owner, bot, &harness.pool, &fakes, "", TOKEN_A).await;
        owner
            .post(
                SOCIAL,
                &json!({"op":"grant", "user":friend.user, "bot_ids":[bot]}),
            )
            .await;
        let chat = json!({"op":"chat", "direct":true, "title":"", "bot_id":null,
            "members":[{"user":owner.user, "bot_id":bot}]});
        let room = friend.post(SOCIAL, &chat).await["room"].clone();
        Self {
            harness,
            state,
            fakes,
            owner,
            friend,
            bot,
            helper,
            room,
        }
    }

    async fn ask(&self, text: &str) {
        let question = json!({"op":"send", "room":self.room, "target":self.owner.user,
            "text":text, "via_bot":false});
        self.friend.post(PEOPLE, &question).await;
    }

    async fn tick(&self) {
        people::tick(&self.state).await.expect("worker pass");
    }

    /// The room as the friend sees it.
    async fn messages(&self) -> Vec<Value> {
        let view = self.friend.get(PEOPLE).await;
        view["rooms"][0]["room"]["messages"]
            .as_array()
            .expect("messages")
            .clone()
    }

    fn reply(&self, text: &str) {
        self.fakes
            .review(&json!({"kind":"reply", "text":text}).to_string());
    }

    async fn count(&self, query: &'static str) -> i64 {
        sqlx::query_scalar(query)
            .fetch_one(&self.harness.pool)
            .await
            .expect("count")
    }

    async fn finish(self) {
        drop(self.state);
        finish(self.harness).await;
    }
}

#[tokio::test]
async fn a_friends_question_uses_tools_and_waits_for_the_owners_device() {
    let shared = Shared::start(ApprovalMode::Manual).await;
    let brief = "Check the lantern stock.";
    let note = json!({"op":"create", "title":"Lanterns", "content":"Mina asked about lanterns."});
    let send = json!({"op":"send", "target":shared.helper, "text":brief});
    shared
        .fakes
        .people(&[format!("/doc {note}"), format!("/bots {send}")]);
    shared.reply("I asked for a count.");
    shared.ask("How many lanterns are left?").await;
    let (mut client, _, _) = Client::connect(shared.owner.addr, &shared.owner.key, 0).await;
    let ((), ()) = tokio::join!(shared.tick(), async {
        let asked = until(&mut client, "approval_requested").await;
        // Among the channel approvals: no device learns of the hidden chat.
        assert_eq!(asked.session_id, 0);
        assert!(asked.text.contains(brief));
        // The question comes again while its turn waits; it runs no second.
        shared.tick().await;
        assert_eq!(shared.fakes.lines(PROMPTS).len(), 1);
        assert_eq!(shared.messages().await.len(), 1);
        client.send(decide(asked.approval_id, true)).await;
    });
    shared.tick().await;
    let messages = shared.messages().await;
    let [question, answer] = messages.as_slice() else {
        panic!("one question and one answer: {messages:?}")
    };
    assert_eq!(answer["reply_to"], question["id"]);
    assert_eq!(answer["text"], "I asked for a count.");
    let prompts = shared.fakes.lines(PROMPTS);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("everything your owner's own chat with you has"));
    let answers = shared.fakes.lines(ANSWERS);
    assert_eq!(answers.len(), 2);
    assert!(answers.iter().all(|a| a.contains(r#""success":true"#)));
    let saved = "SELECT count(*) FROM croffle.documents WHERE title = 'Lanterns'";
    assert_eq!(shared.count(saved).await, 1);

    // The turn is a root one step deep, so what it starts is bounded.
    let place: (bool, i16, i32) = sqlx::query_as(
        "SELECT c.root = c.turn, c.depth, r.started FROM croffle.turn_chains c \
         JOIN croffle.events e ON e.cursor = c.turn \
         JOIN croffle.people_sessions p ON p.session_id = e.session_id AND p.bot_id = $1 \
         JOIN croffle.chain_roots r ON r.root = c.root",
    )
    .bind(shared.bot)
    .fetch_one(&shared.harness.pool)
    .await
    .expect("chain");
    assert_eq!(place, (true, 1, 1));

    // Neither side sees what the turn did, nor a chat of it.
    let seen = shared.friend.get(PEOPLE).await.to_string();
    assert!(!seen.contains(brief) && !seen.contains("ai_tool"));
    let tree = shared.owner.get("/api/chat/tree").await.to_string();
    assert!(!tree.contains("Shared chat"));
    let hidden = shared
        .count("SELECT session_id FROM croffle.people_sessions")
        .await;
    let page = json!({"session_id":hidden, "before":i64::from(i32::MAX)});
    shared.owner.deny("/api/chat/history", &page).await;
    client.close().await;

    // The next question uses the same hidden chat.
    shared.fakes.people(&[]);
    shared.reply("Seven.");
    shared.ask("And now?").await;
    shared.tick().await;
    assert_eq!(shared.messages().await[3]["text"], "Seven.");
    let sessions = "SELECT count(*) FROM croffle.people_sessions";
    assert_eq!(shared.count(sessions).await, 1);
    shared.finish().await;
}

#[tokio::test]
async fn a_revoked_question_ends_its_waiting_turn() {
    let shared = Shared::start(ApprovalMode::Manual).await;
    let send = json!({"op":"send", "target":shared.helper, "text":"Look around."});
    shared.fakes.people(&[format!("/bots {send}")]);
    shared.reply("Done.");
    shared.ask("Can Helper look around?").await;
    let (mut client, _, _) = Client::connect(shared.owner.addr, &shared.owner.key, 0).await;
    let ((), approval) = tokio::join!(shared.tick(), async {
        let asked = until(&mut client, "approval_requested").await;
        shared
            .owner
            .post(
                SOCIAL,
                &json!({"op":"revoke", "user":shared.friend.user, "bot_id":shared.bot}),
            )
            .await;
        asked.approval_id
    });
    // The turn closes behind the pass that gave it up.
    let denied = until(&mut client, "approval_denied").await;
    assert_eq!(denied.approval_id, approval);
    client.close().await;
    assert_eq!(shared.messages().await.len(), 1);
    assert_eq!(
        shared.count("SELECT count(*) FROM croffle.handoffs").await,
        0
    );
    shared.finish().await;
}

#[tokio::test]
async fn an_interrupted_question_and_one_over_the_limit_run_nothing() {
    let shared = Shared::start(ApprovalMode::Auto).await;
    shared.reply("All good.");
    // The engine that claimed it is gone.
    shared.ask("First?").await;
    shared.friend.get(PEOPLE).await;
    shared.owner.get(PEOPLE).await;
    let claimed = sqlx::query(
        "INSERT INTO croffle.people_requests (room, question, revision, alive_until) \
         SELECT id, timeline->'messages'->0, revision, now() - interval '1 second' \
         FROM croffle.people_rooms",
    )
    .execute(&shared.harness.pool)
    .await
    .expect("claim");
    assert_eq!(claimed.rows_affected(), 1);
    shared.tick().await;
    assert_eq!(shared.messages().await[1]["text"], DECLINE);

    let filled = sqlx::query(
        "INSERT INTO croffle.people_turns (room) \
         SELECT id FROM croffle.people_rooms, generate_series(1, 60)",
    )
    .execute(&shared.harness.pool)
    .await
    .expect("busy hour");
    assert_eq!(filled.rows_affected(), 60);
    shared.ask("Second?").await;
    shared.tick().await;
    assert_eq!(shared.messages().await[3]["text"], DECLINE);
    assert!(shared.fakes.record(PROMPTS).is_empty());

    sqlx::query("UPDATE croffle.people_turns SET started_at = now() - interval '61 minutes'")
        .execute(&shared.harness.pool)
        .await
        .expect("an hour later");
    shared.ask("Third?").await;
    shared.tick().await;
    assert_eq!(shared.messages().await[5]["text"], "All good.");
    assert_eq!(shared.fakes.lines(PROMPTS).len(), 1);
    assert_eq!(
        shared
            .count("SELECT count(*) FROM croffle.people_turns")
            .await,
        1
    );
    shared.finish().await;
}

/// More calls than may start at once wait, and failures leave the friend an
/// answer. Only a turn that repeats one failing call against every refusal
/// ends without one.
#[tokio::test]
async fn a_turn_of_many_failing_calls_answers_unless_it_only_repeats_itself() {
    let shared = Shared::start(ApprovalMode::Auto).await;
    let reads: Vec<String> = (0..22).map(|file| format!("/read@999 {file}")).collect();
    shared.fakes.people(&reads);
    shared.reply("I found nothing.");
    shared.ask("Where are the lanterns?").await;
    let start = std::time::Instant::now();
    shared.tick().await;
    assert!(start.elapsed() >= std::time::Duration::from_secs(2));
    assert_eq!(shared.messages().await[1]["text"], "I found nothing.");
    let answers = shared.fakes.lines(ANSWERS);
    let count = |answers: &[String], what: &str| {
        answers
            .iter()
            .filter(|answer| answer.contains(what))
            .count()
    };
    assert_eq!(count(&answers, "invalid"), 22);
    assert_eq!(count(&answers, "Engine note"), 5);

    shared
        .fakes
        .people(&vec!["/read@999 lanterns".to_owned(); 300]);
    shared.ask("Look again?").await;
    shared.tick().await;
    assert_eq!(shared.messages().await[3]["text"], DECLINE);
    let answers = &shared.fakes.lines(ANSWERS)[22..];
    assert_eq!(count(answers, "invalid"), 20);
    let refused = count(answers, "runaway: too many tool calls");
    assert!((5..=200).contains(&refused), "{refused}");
    shared.finish().await;
}
