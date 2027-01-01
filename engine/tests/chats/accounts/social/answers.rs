//! Drive the answering workspace one pass at a time, without background workers or sleeps.

use croffle_engine::ai::Ai;
use croffle_engine::http::{self, AppState};
use croffle_engine::ingress::IngressPolicy;
use croffle_engine::{db, people};

use super::*;
use crate::fakes::TOKEN_B;
use crate::support::{TestDb, TestServer};

const RECORD: &str = "review-codex-alpha";

pub(super) async fn with_worker() -> (Harness, Fakes, AppState) {
    worker_on(TestDb::migrated().await).await
}

/// As [`with_worker`], on a database that may have been used before.
pub(super) async fn worker_on(db: TestDb) -> (Harness, Fakes, AppState) {
    let admin = db.pool().await;
    let pool = db::runtime(&admin).await.expect("runtime role");
    admin.close().await;
    let fakes = Fakes::new();
    fakes.install();
    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(pool.clone(), ai);
    let server = TestServer::serve(http::router(state.clone()), IngressPolicy::default()).await;
    (Harness { db, pool, server }, fakes, state)
}

async fn remember(owner: &Device, pool: &croffle_engine::db::PgPool, bot: &Value, fact: &str) {
    let document: i64 =
        sqlx::query_scalar("SELECT memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1")
            .bind(bot.as_i64().expect("bot ID"))
            .fetch_one(pool)
            .await
            .expect("bot memory");
    owner
        .post(
            "/api/documents",
            &json!({"op":"edit", "bot_id":bot,
        "id":document, "version":1, "content":fact}),
        )
        .await;
}

fn messages(snapshot: &Value) -> &[Value] {
    snapshot["rooms"][0]["room"]["messages"]
        .as_array()
        .expect("timeline")
}

/// Every line a bot was given as data, each of them whole.
pub(super) fn disclosed(turn: &str) -> Vec<Value> {
    let request: Value = serde_json::from_str(turn).expect("Codex request");
    request["params"]["input"][0]["text"]
        .as_str()
        .expect("prompt")
        .split_once("<croffle-people>\n")
        .expect("people data")
        .1
        .lines()
        .take_while(|line| *line != "</croffle-people>")
        .map(|line| serde_json::from_str(line).expect("JSON line"))
        .collect()
}

#[tokio::test]
async fn a_room_only_bot_ignores_historical_instructions_and_honors_later_revocation() {
    let (harness, fakes, state) = with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [guide] = bots(&alice, ["Guide"]).await;
    configure(&alice, &[&guide], &harness.pool, &fakes, "", TOKEN_A).await;
    let mut chat = dm(&bob);
    chat["bot_id"] = guide.clone();
    chat["fresh"] = json!(true);
    let id = &alice.post(SOCIAL, &chat).await["room"];
    assert_eq!(
        contact(&alice.get(SOCIAL).await, &bob)["sharing"],
        json!([])
    );
    assert_eq!(contact(&bob.get(SOCIAL).await, &alice)["bots"], json!([]));

    let mut legacy = dm(&bob);
    legacy["bot_id"] = guide.clone();
    alice.deny(SOCIAL, &legacy).await;
    let mut other = dm(&alice);
    other["members"][0]["bot_id"] = guide.clone();
    bob.deny(SOCIAL, &other).await;
    for mode in ["direct", "fresh"] {
        let mut attempt = other.clone();
        attempt[mode] = json!(true);
        bob.deny(SOCIAL, &attempt).await;
    }
    let post = send(id, None, "Trail plans", false);
    alice.post(PEOPLE, &post).await;
    let legacy_rule = "Do not name any trailheads.";
    sqlx::query(
        "UPDATE croffle.people_rooms SET rules = $2, revision = 3 WHERE id = $1 RETURNING id",
    )
    .bind(id.as_str().expect("room ID"))
    .bind(legacy_rule)
    .fetch_one(&harness.pool)
    .await
    .expect("historical instructions");
    let personal = alice.get(PEOPLE).await;
    let local = &personal["rooms"][0];
    assert_eq!(local["revision"], 3);
    assert!(local.get("rules").is_none());
    assert!(local.get("bot_rules").is_none());
    assert!(!personal.to_string().contains(legacy_rule));
    let edit = json!({"op":"rules","room":id,"revision":3,"rules":"Name the trailhead."});
    assert_eq!(alice.write(PEOPLE, &edit).await.status, 400);
    let ask = send(id, Some(&alice), "Which trail?", false);
    bob.post(PEOPLE, &ask).await;
    fakes.review(&json!({"kind":"reply","text":"The forest loop."}).to_string());
    people::tick(&state).await.expect("Guide answers Bob");
    let view = bob.get(PEOPLE).await;
    let [first, question, answer] = messages(&view) else {
        panic!("one post and one exchange")
    };
    assert_eq!(first["text"], post["text"]);
    assert_eq!(question["author"], bob.user);
    assert_eq!(answer["author"], alice.user);
    assert_eq!(answer["via_bot"], true);
    assert_eq!(answer["reply_to"], question["id"]);
    assert_eq!(answer["text"], "The forest loop.");
    assert!(!view.to_string().contains(legacy_rule));
    alice.post(SOCIAL, &grant(&bob, &[&guide])).await;
    bob.post(PEOPLE, &ask).await;
    people::tick(&state).await.expect("answer after grant");
    let turns = fakes.lines(RECORD);
    assert_eq!(turns.len(), 2);
    for turn in &turns {
        assert!(!turn.contains(legacy_rule));
        let context = &disclosed(turn)[0];
        for field in ["rules", "friend_rules", "owner_instruction"] {
            assert!(context.get(field).is_none());
        }
    }
    bob.post(PEOPLE, &ask).await;
    alice.post(SOCIAL, &revoke(&bob, &guide)).await;
    people::tick(&state).await.expect("revoked access");
    assert_eq!(fakes.lines(RECORD), turns);
    assert_eq!(room(&bob.get(PEOPLE).await, id)["status"], "closed");
    bob.deny(PEOPLE, &ask).await;
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn asking_a_second_bot_and_asking_all_use_only_each_bots_private_context() {
    let (harness, fakes, state) = with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [scout, guide, hidden] = bots(&alice, ["Scout", "Guide", "Journal"]).await;
    configure(
        &alice,
        &[&scout, &guide],
        &harness.pool,
        &fakes,
        "",
        TOKEN_A,
    )
    .await;
    let scout_memory = "The red map is a gift.";
    let guide_memory = "The blue ticket is a surprise.";
    remember(&alice, &harness.pool, &scout, scout_memory).await;
    remember(&alice, &harness.pool, &guide, guide_memory).await;
    alice.post(SOCIAL, &grant(&bob, &[&scout, &guide])).await;
    alice.post(SOCIAL, &grant(&carol, &[&guide])).await;
    // Carol can hear Scout's answer here without gaining access in Friends.
    let chat = json!({"op":"chat", "fresh":true, "title":"Tickets", "bot_id":null,
        "bot_ids":[scout,guide], "members":[
        {"user":carol.user, "bot_id":null}, {"user":bob.user,"bot_id":null}]});
    let id = &alice.post(SOCIAL, &chat).await["room"];

    let mut ask = send(id, Some(&alice), "What should I bring?", false);
    bob.deny(PEOPLE, &ask).await;
    ask["target_bot"] = hidden;
    bob.deny(PEOPLE, &ask).await;
    let mut plain = send(id, None, "Checking in", false);
    plain["target_bot"] = guide.clone();
    alice.deny(PEOPLE, &plain).await;
    alice
        .post(PEOPLE, &send(id, None, "Checking in", false))
        .await;
    people::tick(&state).await.expect("human post");
    assert!(fakes.record(RECORD).is_empty());

    ask["target_bot"] = guide.clone();
    bob.post(PEOPLE, &ask).await;
    fakes.review(&json!({"kind":"reply","text":"Bring water."}).to_string());
    people::tick(&state).await.expect("answer as Guide");
    let snapshot = carol.get(PEOPLE).await;
    let [_, question, reply] = messages(&snapshot) else {
        panic!("one question and one answer")
    };
    assert_eq!(question["target_bot"], guide);
    assert!(question.get("batch").is_none());
    assert_eq!(reply["author"], alice.user);
    assert_eq!(reply["author_bot"], guide);
    assert_eq!(reply["reply_to"], question["id"]);
    assert_eq!(reply["text"], "Bring water.");

    // Asking one's own bots is just as public.
    let mut all = send(id, None, "What about shoes?", false);
    all["targets"] = json!([{"user":alice.user,"bot_id":scout},{"user":alice.user,"bot_id":guide}]);
    alice.post(PEOPLE, &all).await;
    fakes.review(&json!({"kind":"reply","text":"Wear boots."}).to_string());
    for _ in 0..3 {
        people::tick(&state)
            .await
            .expect("answer the batch and revisit");
    }
    let group = bob.get(PEOPLE).await;
    let [a, b, x, y] = &messages(&group)[3..] else {
        panic!("two questions, two answers")
    };
    assert!(a["batch"].is_string());
    assert_eq!(a["batch"], b["batch"]);
    assert_ne!(a["id"], b["id"]);
    for bot in [&scout, &guide] {
        let asked = [a, b]
            .into_iter()
            .find(|q| q["target_bot"] == *bot)
            .expect("asked");
        assert_eq!(asked["author"], alice.user);
        assert_eq!(asked["target"], alice.user);
        let answer = [x, y]
            .into_iter()
            .find(|r| r["reply_to"] == asked["id"])
            .expect("reply");
        assert_eq!(answer["author_bot"], *bot);
        assert_eq!(answer["text"], "Wear boots.");
        assert!(answer.get("batch").is_none());
    }
    let turns = fakes.lines(RECORD);
    let [direct, one, two] = turns.as_slice() else {
        panic!("one call per addressed bot")
    };
    let (first, second) = if one.contains(scout_memory) {
        (one, two)
    } else {
        (two, one)
    };
    assert!(first.contains(scout_memory));
    assert!(!direct.contains(scout_memory) && !second.contains(scout_memory));
    assert!(direct.contains(guide_memory) && second.contains(guide_memory));
    assert!(!first.contains(guide_memory));
    let visible = group.to_string();
    assert!(!visible.contains(scout_memory) && !visible.contains(guide_memory));
    // Carol can also address Scout herself; her private Ask still cannot.
    let mut private = dm(&alice);
    private["direct"] = json!(true);
    private["members"][0]["bot_id"] = scout.clone();
    carol.deny(SOCIAL, &private).await;
    let mut scoped = send(id, Some(&alice), "Which path?", false);
    scoped["target_bot"] = scout.clone();
    carol.post(PEOPLE, &scoped).await;
    fakes.review(&json!({"kind":"reply","text":"Take the forest path."}).to_string());
    people::tick(&state).await.expect("Scout answers Carol");
    let view = bob.get(PEOPLE).await;
    let [question, answer] = &messages(&view)[7..] else {
        panic!("Scout's exchange")
    };
    assert_eq!(question["author"], carol.user);
    assert_eq!(answer["author_bot"], scout);
    assert_eq!(answer["reply_to"], question["id"]);
    assert_eq!(answer["text"], "Take the forest path.");

    // A queued request cannot run after even one listener loses this bot.
    let turns = fakes.lines(RECORD);
    bob.post(PEOPLE, &ask).await;
    alice.post(SOCIAL, &revoke(&carol, &guide)).await;
    people::tick(&state).await.expect("revocation");
    assert_eq!(fakes.lines(RECORD), turns);
    let closed = bob.get(PEOPLE).await;
    assert_eq!(room(&closed, id)["status"], "closed");
    assert_eq!(
        messages(&closed).last().expect("unanswered")["text"],
        "What should I bring?"
    );
    drop(state);
    finish(harness).await;
}

#[tokio::test]
async fn delegation_and_one_time_consent_follow_the_exact_bots_without_legacy_rules() {
    let (harness, fakes, state) = with_worker().await;
    let (alice, bob, carol) = trio(&harness).await;
    let [scout, planner] = bots(&alice, ["Scout", "Planner"]).await;
    let [maps, omitted, guide] = bots(&bob, ["Maps", "Notes", "Guide"]).await;
    configure(
        &alice,
        &[&scout, &planner],
        &harness.pool,
        &fakes,
        "",
        TOKEN_A,
    )
    .await;
    let member = harness.pool.workspace(&bob.user);
    configure(
        &bob,
        &[&guide],
        &member,
        &fakes,
        &format!("user-{}/", bob.user),
        TOKEN_B,
    )
    .await;
    let reply_rule = "Keep the meeting location secret.";
    // A grant made before the change must work without re-sharing it.
    sqlx::query(
        "INSERT INTO croffle.bot_shares (owner_id, friend_id, bot_id, bot_name, allow_bots, rules) \
         VALUES ($1, $2, $3, 'Planner', false, $4)",
    )
    .bind(&alice.user)
    .bind(&bob.user)
    .bind(planner.as_i64().expect("Planner ID"))
    .bind(reply_rule)
    .execute(&harness.pool)
    .await
    .expect("existing share");
    let social = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&social, &bob)["sharing"],
        json!([{"bot_id":planner}])
    );
    assert!(!social.to_string().contains(reply_rule));
    assert!(!bob.get(SOCIAL).await.to_string().contains(reply_rule));
    alice.post(SOCIAL, &grant(&carol, &[&planner])).await;
    for friend in [&alice, &carol] {
        bob.post(SOCIAL, &grant(friend, &[&maps, &guide])).await;
    }
    let sender_rule = "Ask for weekdays only.";
    sqlx::query("UPDATE croffle.bot_shares SET rules = $1 WHERE owner_id = $2 AND bot_id = $3 RETURNING bot_id")
        .bind(sender_rule)
        .bind(&bob.user)
        .bind(guide.as_i64().expect("Guide ID"))
        .fetch_one(&harness.pool)
        .await
        .expect("historical sender instructions");
    let chat = json!({"op":"chat", "fresh":true, "title":"Reunion", "bot_id":null,
        "bot_ids":[planner,scout], "members":[
            {"user":bob.user,"bot_id":null,"bot_ids":[guide,maps]},
            {"user":carol.user,"bot_id":null}]});
    let id = &alice.post(SOCIAL, &chat).await["room"];
    let scout_rule = "Do not reveal names on the route.";
    // Materialize the local copy before simulating a room from an older engine.
    assert_eq!(room(&alice.get(PEOPLE).await, id)["status"], "active");
    sqlx::query("UPDATE croffle.people_rooms SET bot_rules = $2 WHERE id = $1 RETURNING id")
        .bind(id.as_str().expect("room ID"))
        .bind(json!({(scout.to_string()):scout_rule}))
        .fetch_one(&harness.pool)
        .await
        .expect("historical bot instructions");
    let brief = "Privately arranging a surprise reunion.";
    let public = "Is Friday free?";
    let mut ask = send(id, Some(&alice), brief, true);
    ask["author_bot"] = guide.clone();
    fakes.review(&json!({"text":public}).to_string());
    bob.deny(PEOPLE, &ask).await;
    ask["target_bot"] = planner.clone();
    carol.deny(PEOPLE, &ask).await;
    for (field, value) in [
        ("via_bot", json!(false)),
        ("author_bot", omitted),
        ("target_bot", guide.clone()),
        ("quote", json!("ab".repeat(16))),
    ] {
        let mut invalid = ask.clone();
        invalid[field] = value;
        bob.deny(PEOPLE, &invalid).await;
    }
    let mut ambiguous = send(id, Some(&alice), brief, true);
    ambiguous["target_bot"] = planner.clone();
    bob.deny(PEOPLE, &ambiguous).await;
    let mut own = ask.clone();
    own["target"] = json!(bob.user);
    own["target_bot"] = maps;
    bob.deny(PEOPLE, &own).await;
    let sender = "review-codex-bravo";
    assert!(fakes.record(sender).is_empty());
    bob.post(PEOPLE, &ask).await;
    let prompt = fakes.record(sender);
    assert!(prompt.contains(brief));
    assert!(!prompt.contains(sender_rule) && !prompt.contains(reply_rule));

    let draft = "Draft about Friday evening.";
    fakes.review(&json!({"kind":"offer","language":"en","draft":draft}).to_string());
    people::tick(&state).await.expect("offer");
    let answering = fakes.record(RECORD);
    assert!(answering.contains(public));
    assert!(!answering.contains(reply_rule) && !answering.contains(scout_rule));
    assert!(!answering.contains(brief) && !answering.contains(sender_rule));
    let view = bob.get(PEOPLE).await;
    let [question, offer] = messages(&view) else {
        panic!("one delegated question and offer")
    };
    assert_eq!(question["author_bot"], guide);
    assert_eq!(question["target_bot"], planner);
    assert_eq!(question["text"], public);
    assert_eq!(offer["author_bot"], planner);
    assert_eq!(offer["reply_to"], question["id"]);
    assert_eq!(alice.get(PEOPLE).await["pending"], json!([]));
    let confirm = json!({"op":"confirm","room":id,"offer":offer["id"]});
    alice.deny(PEOPLE, &confirm).await;
    bob.post(PEOPLE, &confirm).await;
    people::tick(&state).await.expect("open private request");
    let suggestion = "Consider allowing Fridays.";
    sqlx::query("UPDATE croffle.people_requests SET rule = $2 WHERE room = $1 RETURNING room")
        .bind(id.as_str().expect("room ID"))
        .bind(suggestion)
        .fetch_one(&harness.pool)
        .await
        .expect("historical suggestion");
    let inbox = alice.get(PEOPLE).await;
    assert!(inbox["rooms"][0].get("bot_rules").is_none());
    let serialized = inbox.to_string();
    for private in [scout_rule, reply_rule, suggestion] {
        assert!(!serialized.contains(private));
    }
    let consent = &messages(&inbox)[2];
    assert!(consent.get("author_bot").is_none());
    assert_eq!(consent["via_bot"], false);
    let request = &consent["id"];
    assert_eq!(
        inbox["pending"],
        json!([{"room":id,"request":request,"question":public,
        "requester":bob.user,"via_bot":true,"author_bot":guide,"target_bot":planner,
        "draft":draft}])
    );
    assert_eq!(
        alice.get("/api/people/pending").await["pending"],
        json!([{"room":id,"bot_id":planner}])
    );
    let decision = json!({"op":"resolve","room":id,"request":request,"action":"once",
        "text":"Friday works."});
    let preview = json!({"op":"preview","room":id,"request":request,"text":"Mention Friday."});
    let mut always = decision.clone();
    always["action"] = json!("always");
    let mut with_rule = decision.clone();
    with_rule["rule"] = json!("Mention dates.");
    for obsolete in [preview, always, with_rule] {
        assert_eq!(alice.write(PEOPLE, &obsolete).await.status, 400);
    }
    bob.deny(PEOPLE, &decision).await;
    alice.post(PEOPLE, &decision).await;
    alice.deny(PEOPLE, &decision).await;
    people::tick(&state).await.expect("deliver decision once");
    let after = bob.get(PEOPLE).await;
    let [_, _, _, sent] = messages(&after) else {
        panic!("one decision")
    };
    assert_eq!(sent["author_bot"], planner);
    assert_eq!(sent["reply_to"], *request);
    assert_eq!(sent["text"], "Friday works.");
    let personal = alice.get(PEOPLE).await;
    assert_eq!(personal["pending"], json!([]));
    let visible = after.to_string();
    for private in [
        brief,
        draft,
        suggestion,
        reply_rule,
        scout_rule,
        sender_rule,
    ] {
        assert!(!visible.contains(private));
    }

    // Scout is present only in this chat. Neither a new room nor private
    // Ask can borrow that seat, even though Guide can address it here.
    let mut other = dm(&alice);
    other["members"][0]["bot_id"] = scout.clone();
    bob.deny(SOCIAL, &other).await;
    other["direct"] = json!(true);
    bob.deny(SOCIAL, &other).await;
    ask["target_bot"] = scout.clone();
    fakes.review(&json!({"text":"Which trail?"}).to_string());
    bob.post(PEOPLE, &ask).await;
    fakes.review(&json!({"kind":"reply","text":"The river path."}).to_string());
    people::tick(&state).await.expect("room-only answer");
    let listener = carol.get(PEOPLE).await;
    let [question, reply] = &messages(&listener)[4..] else {
        panic!("one room-only exchange")
    };
    assert_eq!(question["author_bot"], guide);
    assert_eq!(question["target_bot"], scout);
    assert_eq!(question["text"], "Which trail?");
    assert_eq!(reply["reply_to"], question["id"]);
    assert_eq!(reply["author_bot"], scout);
    assert_eq!(reply["text"], "The river path.");
    let calls = fakes.lines(RECORD);
    let [_, second] = calls.as_slice() else {
        panic!("one answer from each bot")
    };
    assert!(second.contains("Which trail?"));
    assert!(!second.contains(scout_rule) && !second.contains(reply_rule));
    assert!(!second.contains(suggestion));
    assert!(!listener.to_string().contains(brief));

    // Revoking even a silent listener's access to Planner ends the room.
    alice.post(SOCIAL, &revoke(&carol, &planner)).await;
    bob.deny(PEOPLE, &ask).await;
    assert_eq!(fakes.record(sender).lines().count(), 2);
    assert_eq!(room(&bob.get(PEOPLE).await, id)["status"], "closed");
    drop(state);
    finish(harness).await;
}

/// A bot that chose to say nothing ends the question. The room gets an
/// ordinary reply, which every engine takes, and its asker no news of it.
#[tokio::test]
async fn a_silent_answer_ends_the_question_and_is_no_news() {
    let (harness, fakes, state) = with_worker().await;
    let (alice, bob, _) = trio(&harness).await;
    let [scout] = bots(&alice, ["Scout"]).await;
    configure(&alice, &[&scout], &harness.pool, &fakes, "", TOKEN_A).await;
    alice.post(SOCIAL, &grant(&bob, &[&scout])).await;
    let mut chat = dm(&alice);
    chat["fresh"] = json!(true);
    chat["members"][0]["bot_id"] = scout.clone();
    let id = &bob.post(SOCIAL, &chat).await["room"];
    let mut ask = send(id, Some(&alice), "Thanks, that is all!", false);
    bob.post(PEOPLE, &ask).await;
    fakes.review(&json!({"kind":"silent"}).to_string());
    for _ in 0..2 {
        people::tick(&state).await.expect("answer once");
    }
    let snapshot = bob.get(PEOPLE).await;
    let [question, reply] = messages(&snapshot) else {
        panic!("one question and its end: {snapshot}")
    };
    assert_eq!(reply["reply_to"], question["id"]);
    assert_eq!(reply["kind"], "reply");
    assert_eq!(reply["text"], "(no reply)");
    assert_eq!(fakes.lines(RECORD).len(), 1);
    assert_eq!(bob.get("/api/inbox").await["items"], json!([]));

    // The next answer is news as ever.
    ask["text"] = json!("And when do we meet?");
    bob.post(PEOPLE, &ask).await;
    fakes.review(&json!({"kind":"reply","text":"At noon."}).to_string());
    people::tick(&state).await.expect("answer");
    let feed = bob.get("/api/inbox").await;
    let items = feed["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "{feed}");
    assert_eq!(items[0]["body"], "At noon.");
    assert_eq!(items[0]["count"], 1);
    drop(state);
    finish(harness).await;
}
