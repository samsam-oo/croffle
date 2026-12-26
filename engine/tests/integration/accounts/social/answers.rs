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
    let db = TestDb::create().await;
    let pool = db.pool().await;
    db::migrate(&pool).await.expect("migrate");
    let fakes = Fakes::new();
    fakes.install();
    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(pool.clone(), ai);
    let server = TestServer::serve(http::router(state.clone()), IngressPolicy::default()).await;
    (Harness { db, pool, server }, fakes, state)
}

async fn remember(owner: &Device, pool: &sqlx::PgPool, bot: &Value, fact: &str) {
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
    let scout_rule = "Keep the route private.";
    let guide_rule = "Do not disclose ticket prices.";
    let bob_rule = "Omit the venue for Bob.";
    let carol_rule = "Omit the dates for Carol.";
    let scout_grant = grant(&scout, false, "No street names.");
    for (viewer, rule) in [(&bob, bob_rule), (&carol, carol_rule)] {
        alice
            .post(
                SOCIAL,
                &share(viewer, &[&scout_grant, &grant(&guide, false, rule)]),
            )
            .await;
    }
    let chat = json!({"op":"chat", "title":"Tickets", "bot_id":null, "members":[
        {"user":alice.user, "bot_id":null,"bot_ids":[scout,guide]}, {"user":bob.user,"bot_id":null}]});
    let id = &carol.post(SOCIAL, &chat).await["room"];
    let mut rules = json!({"op":"rules", "room":id,"revision":0,"rules":scout_rule});
    alice.deny(PEOPLE, &rules).await;
    rules["bot_id"] = hidden.clone();
    alice.deny(PEOPLE, &rules).await;
    rules["bot_id"] = scout.clone();
    carol.deny(PEOPLE, &rules).await;
    alice.post(PEOPLE, &rules).await;
    rules["bot_id"] = guide.clone();
    rules["rules"] = json!(guide_rule);
    alice.deny(PEOPLE, &rules).await;
    rules["revision"] = json!(1);
    alice.post(PEOPLE, &rules).await;
    let personal = alice.get(PEOPLE).await;
    let saved = &personal["rooms"][0]["bot_rules"];
    assert_eq!(saved[scout.to_string()], scout_rule);
    assert_eq!(saved[guide.to_string()], guide_rule);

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

    // Asking one's own bots is just as public and subject to both friends' restrictions.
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
    let visible = group.to_string();
    for private in [scout_memory, scout_rule, "No street names."] {
        assert!(first.contains(private));
        assert!(!direct.contains(private) && !second.contains(private));
        assert!(!visible.contains(private));
    }
    for private in [guide_memory, guide_rule, bob_rule, carol_rule] {
        assert!(direct.contains(private) && second.contains(private));
        assert!(!first.contains(private));
        assert!(!visible.contains(private));
    }
    // A queued request cannot run after even one listener loses this bot.
    bob.post(PEOPLE, &ask).await;
    alice.post(SOCIAL, &share(&carol, &[&scout_grant])).await;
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
async fn delegation_consent_and_a_standing_rule_follow_the_exact_bots() {
    let (harness, fakes, state) = with_worker().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [scout, planner] = bots(&alice, ["Scout", "Planner"]).await;
    let [maps, omitted, guide] = bots(&bob, ["Maps", "Notes", "Guide"]).await;
    configure(&alice, &[&planner], &harness.pool, &fakes, "", TOKEN_A).await;
    let member = db::connect(
        harness
            .db
            .options()
            .database(&format!("croffle_user_{}", bob.user)),
    )
    .await
    .expect("sender workspace");
    configure(
        &bob,
        &[&guide],
        &member,
        &fakes,
        &format!("user-{}/", bob.user),
        TOKEN_B,
    )
    .await;
    member.close().await;
    let sender_rule = "Ask for weekdays only.";
    let reply_rule = "Keep the meeting location secret.";
    alice
        .post(
            SOCIAL,
            &share(
                &bob,
                &[
                    &grant(&scout, false, ""),
                    &grant(&planner, true, reply_rule),
                ],
            ),
        )
        .await;
    bob.post(
        SOCIAL,
        &share(
            &alice,
            &[&grant(&maps, true, ""), &grant(&guide, true, sender_rule)],
        ),
    )
    .await;
    let chat = json!({"op":"chat", "title":"", "bot_id":null,"bot_ids":[guide,maps],
        "members":[{"user":alice.user,"bot_id":null,"bot_ids":[planner,scout]}]});
    let id = &bob.post(SOCIAL, &chat).await["room"];
    let scout_rule = "Do not reveal names on the route.";
    alice
        .post(
            PEOPLE,
            &json!({"op":"rules","room":id,"bot_id":scout,"revision":0,"rules":scout_rule}),
        )
        .await;
    let brief = "Privately arranging a surprise reunion.";
    let public = "Is Friday free?";
    let mut ask = send(id, Some(&alice), brief, true);
    ask["target_bot"] = planner.clone();
    fakes.review(&json!({"text":public}).to_string());
    bob.deny(PEOPLE, &ask).await;
    ask["author_bot"] = omitted;
    bob.deny(PEOPLE, &ask).await;
    ask["author_bot"] = guide.clone();
    for (field, value) in [
        ("via_bot", json!(false)),
        ("target_bot", scout.clone()),
        ("target_bot", guide.clone()),
    ] {
        let mut invalid = ask.clone();
        invalid[field] = value;
        bob.deny(PEOPLE, &invalid).await;
    }
    let mut own = ask.clone();
    own["target"] = json!(bob.user);
    own["target_bot"] = maps;
    bob.deny(PEOPLE, &own).await;
    let sender = "review-codex-bravo";
    assert!(fakes.record(sender).is_empty());
    bob.post(PEOPLE, &ask).await;
    let prompt = fakes.record(sender);
    assert!(prompt.contains(brief) && prompt.contains(sender_rule));
    assert!(!prompt.contains(reply_rule));

    let draft = "Draft about Friday evening.";
    let suggestion = "Consider allowing Fridays.";
    fakes.review(
        &json!({"kind":"offer","language":"en","draft":draft,"rule":suggestion}).to_string(),
    );
    people::tick(&state).await.expect("offer");
    let answering = fakes.record(RECORD);
    assert!(answering.contains(public) && answering.contains(reply_rule));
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
    let inbox = alice.get(PEOPLE).await;
    let consent = &messages(&inbox)[2];
    assert!(consent.get("author_bot").is_none());
    assert_eq!(consent["via_bot"], false);
    let request = &consent["id"];
    assert_eq!(
        inbox["pending"],
        json!([{"room":id,"request":request,"question":public,
        "requester":bob.user,"via_bot":true,"author_bot":guide,"target_bot":planner,
        "draft":draft,"rule":suggestion}])
    );
    assert_eq!(
        alice.get("/api/people/pending").await["pending"],
        json!([{"room":id,"bot_id":planner}])
    );
    let permission = "You may give a weekday in this room.";
    let decision = json!({"op":"resolve","room":id,"request":request,"action":"always",
        "text":"Friday works.","rule":permission});
    bob.deny(PEOPLE, &decision).await;
    alice.post(PEOPLE, &decision).await;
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
    let room_rules = &personal["rooms"][0]["bot_rules"];
    assert_eq!(room_rules[planner.to_string()], permission);
    assert_eq!(room_rules[scout.to_string()], scout_rule);
    let visible = after.to_string();
    for private in [
        brief,
        draft,
        suggestion,
        permission,
        reply_rule,
        sender_rule,
    ] {
        assert!(!visible.contains(private));
    }
    drop(state);
    finish(harness).await;
}
