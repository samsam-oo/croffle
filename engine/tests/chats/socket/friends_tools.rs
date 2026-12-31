//! A real app turn and device approval, two local workspaces and
//! two fake CLIs. The recipient's normal room worker runs one pass at a time.

use croffle_engine::config::ApprovalMode;
use croffle_engine::people;

use super::*;
use crate::support::accounts::{ACCOUNTS, Device, finish};

pub(super) const SOCIAL: &str = "/api/social";
pub(super) const PEOPLE: &str = "/api/people";
const LIST: &str = r#"/friends {"op":"list"}"#;
const BRIEF: &str = "A surprise birthday party. Ask Jisu if she's free tomorrow evening.";
const PUBLIC: &str = "Is Jisu free tomorrow evening?";

pub(super) async fn choose(
    device: &Device,
    bot: i64,
    pool: &PgPool,
    fakes: &Fakes,
    prefix: &str,
    token: &str,
) {
    choose_from("codex", device, bot, pool, fakes, prefix, token).await;
}

pub(super) async fn choose_from(
    provider: &str,
    device: &Device,
    bot: i64,
    pool: &PgPool,
    fakes: &Fakes,
    prefix: &str,
    token: &str,
) {
    let bearer = format!("Authorization: Bearer {}", device.key);
    let response = request_with_body(
        device.addr,
        "POST",
        "/api/ai/accounts",
        &["Content-Type: application/json", &bearer],
        &json!({"provider":provider, "label":"Main"}).to_string(),
    )
    .await;
    assert_eq!(response.status, 201);
    let id = serde_json::from_str::<Value>(&response.body).expect("account")["id"]
        .as_i64()
        .expect("account ID");
    let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("profile");
    fakes.sign_in(provider, &format!("{prefix}{dir}"), token);
    let settings =
        json!({"bot_id":bot, "steps":[{"provider":provider, "account_id":id, "model":""}]});
    device.post("/api/ai/settings", &settings).await;
}

fn answers(fakes: &Fakes) -> Vec<String> {
    let name = "tool-codex-alpha";
    let replies = fakes.lines(name);
    std::fs::remove_file(fakes.rec().join(name)).expect("consume tool answers");
    replies
        .iter()
        .map(|line| {
            let reply: Value = serde_json::from_str(line).expect("tool response");
            reply["result"]["contentItems"][0]["text"]
                .as_str()
                .expect("tool text")
                .to_owned()
        })
        .collect()
}

/// Fail on the first failed turn or socket error, not a later close frame.
pub(super) async fn until(client: &mut Client, kind: &str) -> v1::Event {
    let mut last = String::new();
    loop {
        match client.next().await {
            Payload::Event(event) if event.kind == kind => return event,
            Payload::Event(event) => {
                assert!(
                    !matches!(
                        event.kind.as_str(),
                        "ai_failed" | "ai_cancelled" | "assistant" | "approval_requested"
                    ),
                    "expected {kind} after {last}, got {event:?}"
                );
                last = event.kind;
            }
            frame => panic!("expected {kind} after {last}, got {frame:?}"),
        }
    }
}

async fn expect_no_access(client: &mut Client, session: i64, fakes: &Fakes) {
    client.send(send_chat(session, BRIEF)).await;
    until(client, "assistant").await;
    let replies = answers(fakes);
    assert_eq!(
        serde_json::from_str::<Value>(&replies[0]).expect("list")["bots"],
        json!([])
    );
    assert!(replies[1].contains("forbidden"));
}

async fn review(client: &mut Client, session: i64) -> i64 {
    client.send(send_chat(session, BRIEF)).await;
    let event = until(client, "approval_requested").await;
    assert_eq!(event.session_id, session);
    assert!(event.text.starts_with("Ask @jisu’s shared bot?"));
    assert!(event.text.contains("From: @mina · \"Scout\""));
    assert!(event.text.contains("To: @jisu · \"Planner\""));
    assert!(event.text.contains("Both of you"));
    assert!(event.text.ends_with(PUBLIC));
    assert!(!event.text.contains(BRIEF));
    event.approval_id
}

pub(super) fn decide(approval_id: i64, approve: bool) -> Payload {
    Payload::Decide(v1::Decide {
        approval_id,
        approve,
    })
}

#[tokio::test]
async fn a_private_question_needs_fresh_consent_and_only_the_public_reply_returns() {
    let db = TestDb::migrated().await;
    let admin = db.pool().await;
    let pool = db::runtime(&admin).await.expect("runtime role");
    admin.close().await;
    let fakes = Fakes::new();
    fakes.install();
    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(pool.clone(), ai).with_approval_mode(ApprovalMode::Auto);
    let server = TestServer::serve(http::router(state.clone()), IngressPolicy::default()).await;
    let harness = Harness { db, pool, server };
    let jisu = Device::owner(&harness).await;
    let profile = |username| json!({"op":"update", "username":username, "name":"Jisu", "avatar":"", "status":""});
    jisu.post(ACCOUNTS, &profile("jisu")).await;
    let mina = jisu.invite("mina").await;
    mina.post(SOCIAL, &json!({"op":"request", "username":"jisu"}))
        .await;
    jisu.post(SOCIAL, &json!({"op":"accept", "user":mina.user}))
        .await;
    let session = mina.bot("Scout").await["session_id"]
        .as_i64()
        .expect("session");
    jisu.bot("Planner").await;
    let bot = |owner: &Value, name: &str| {
        owner
            .as_array()
            .expect("bots")
            .iter()
            .find(|b| b["name"] == name)
            .expect("named bot")["id"]
            .as_i64()
            .expect("bot ID")
    };
    let sender = bot(&mina.get("/api/bots").await, "Scout");
    let recipient = bot(&jisu.get("/api/bots").await, "Planner");
    let member = harness.pool.workspace(&mina.user);
    let prefix = format!("user-{}/", mina.user);
    choose(&mina, sender, &member, &fakes, &prefix, TOKEN_A).await;
    choose(&jisu, recipient, &harness.pool, &fakes, "", TOKEN_B).await;
    let (mut client, _, _) = Client::connect(mina.addr, &mina.key, 0).await;
    let target = format!("{}:{recipient}", jisu.user);
    let ask = format!(
        "/friends {}",
        json!({"op":"ask", "target":target, "text":PUBLIC})
    );
    fakes.plan("codex", TOKEN_A, "tools");
    let attempts = [LIST.to_owned(), ask.clone()];
    fakes.actions(&attempts);

    // A pre-upgrade grant is enough for the recipient, but the sender must
    // also be shared. Adding it in Friends needs no further settings.
    sqlx::query(
        "INSERT INTO croffle.bot_shares (owner_id, friend_id, bot_id, bot_name, allow_bots, rules) \
         VALUES ($1, $2, $3, 'Planner', false, '')",
    )
    .bind(&jisu.user)
    .bind(&mina.user)
    .bind(recipient)
    .execute(&harness.pool)
    .await
    .expect("pre-upgrade grant");
    expect_no_access(&mut client, session, &fakes).await;
    mina.post(
        SOCIAL,
        &json!({"op":"grant", "user":jisu.user, "bot_ids":[sender]}),
    )
    .await;
    let approval = review(&mut client, session).await;
    assert_eq!(jisu.get(PEOPLE).await["rooms"], json!([]));
    client.send(decide(approval, false)).await;
    until(&mut client, "assistant").await;
    let replies = answers(&fakes);
    let listed: Value = serde_json::from_str(&replies[0]).expect("list");
    assert_eq!(
        listed["bots"],
        json!([{"name":"Jisu", "username":"jisu", "bot":"Planner", "target":target}])
    );
    assert!(replies[1].contains("forbidden"));
    assert_eq!(jisu.get(PEOPLE).await["rooms"], json!([]));

    // Restoring either grant with identical labels or changing a handle
    // must invalidate an outstanding approval.
    fakes.actions(std::slice::from_ref(&ask));
    for change in [
        Some((&mina, &jisu, sender)),
        Some((&jisu, &mina, recipient)),
        None,
    ] {
        let approval = review(&mut client, session).await;
        if let Some((owner, friend, id)) = change {
            owner
                .post(
                    SOCIAL,
                    &json!({"op":"revoke","user":friend.user,"bot_id":id}),
                )
                .await;
            owner
                .post(
                    SOCIAL,
                    &json!({"op":"grant","user":friend.user,"bot_ids":[id]}),
                )
                .await;
        } else {
            jisu.post(ACCOUNTS, &profile("renamed")).await;
        }
        client.send(decide(approval, true)).await;
        until(&mut client, "assistant").await;
        assert!(answers(&fakes)[0].contains("conflict"));
        assert_eq!(jisu.get(PEOPLE).await["rooms"], json!([]));
    }
    jisu.post(ACCOUNTS, &profile("jisu")).await;

    // One send even when the model repeats the call. A subsequent turn
    // uses the same chat, and cannot receive the earlier reply by mistake.
    fakes.actions(&[ask.clone(), ask]);
    let reply = json!({"kind":"reply", "text":"After 7 pm."});
    let offer = json!({"kind":"offer", "language":"en", "draft":"Private draft"});
    for (index, output) in [&reply, &offer].into_iter().enumerate() {
        fakes.review(&output.to_string());
        let approval = review(&mut client, session).await;
        client.send(decide(approval, true)).await;
        let sent = until(&mut client, "result").await;
        assert_eq!(sent.approval_id, approval);
        people::tick(&state).await.expect("answer shared question");
        let end = until(&mut client, "assistant").await;
        assert_eq!(end.session_id, session);
        let replies = answers(&fakes);
        let answer: Value = serde_json::from_str(&replies[0]).expect("answer in private turn");
        if index == 0 {
            assert_eq!(answer, reply);
        } else {
            assert_eq!(answer, json!({"kind":"offer", "text":"Shall I ask?"}));
        }
        assert!(replies[1].contains("limited"));
        let view = mina.get(PEOPLE).await;
        let rooms = view["rooms"].as_array().expect("shared chats");
        assert_eq!(rooms.len(), 1);
        let messages = rooms[0]["room"]["messages"].as_array().expect("timeline");
        assert_eq!(messages.len(), (index + 1) * 2);
        let question = &messages[index * 2];
        assert_eq!(question["author"], mina.user);
        assert_eq!(question["target"], jisu.user);
        assert_eq!(question["via_bot"], true);
        assert_eq!(question["text"], PUBLIC);
        assert_eq!(messages[index * 2 + 1]["reply_to"], question["id"]);
        assert!(!view.to_string().contains(BRIEF));
        assert!(!view.to_string().contains("Private draft"));
    }
    let prompt = fakes.record("review-codex-bravo");
    assert!(prompt.contains(PUBLIC));
    assert!(!prompt.contains(BRIEF));
    // Even with a real offer ID, no tool op can accept it for Mina.
    let view = mina.get(PEOPLE).await;
    let room = &view["rooms"][0]["room"];
    let confirm = json!({"op":"confirm", "room":room["id"], "offer":room["messages"][3]["id"]});
    fakes.actions(&[format!("/friends {confirm}")]);
    client.send(send_chat(session, "Continue")).await;
    until(&mut client, "assistant").await;
    assert!(answers(&fakes)[0].contains("invalid"));
    people::tick(&state)
        .await
        .expect("check for owner requests");
    assert_eq!(jisu.get(PEOPLE).await["pending"], json!([]));

    let target = format!("{}:{sender}", mina.user);
    ask_from_a_channel(&harness, &state, &jisu, recipient, &target).await;

    // Selecting Scout for a new room cannot replace the reciprocal grant
    // for a private turn.
    mina.post(
        SOCIAL,
        &json!({"op":"revoke","user":jisu.user,"bot_id":sender}),
    )
    .await;
    let fresh = json!({"op":"chat","fresh":true,"title":"","bot_id":sender,
        "members":[{"user":jisu.user,"bot_id":recipient}]});
    let id = &mina.post(SOCIAL, &fresh).await["room"];
    fakes.actions(&attempts);
    expect_no_access(&mut client, session, &fakes).await;
    let view = jisu.get(PEOPLE).await;
    let active = view["rooms"]
        .as_array()
        .expect("rooms")
        .iter()
        .find(|r| r["room"]["id"] == *id)
        .expect("new room");
    assert_eq!(active["room"]["messages"], json!([]));
    client.close().await;
    drop(state);
    finish(harness).await;
}

/// A person's message in a hidden channel conversation asks the same way: a
/// paired device decides, and the reply comes back in the same call.
async fn ask_from_a_channel(
    harness: &Harness,
    state: &AppState,
    owner: &Device,
    bot: i64,
    target: &str,
) {
    let pool = &harness.pool;
    let session: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Channel', true) RETURNING id",
    )
    .bind(bot)
    .fetch_one(pool)
    .await
    .expect("conversation");
    let events = state.events();
    let append = async |kind: &str, text: &str| {
        let event = v1::Event {
            session_id: session,
            bot_id: bot,
            kind: kind.to_owned(),
            text: text.to_owned(),
            ..v1::Event::default()
        };
        let stored = events.append(owner.number, event).await;
        stored.expect("event").cursor
    };
    append("channel", &format!("slack 1.2 in U7\n{BRIEF}")).await;
    let turn = append("ai_started", "").await;
    sqlx::query(
        "UPDATE croffle.sessions SET ai_turn = $2, lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(session)
    .bind(turn)
    .execute(pool)
    .await
    .expect("lease");
    let context = tools::Context {
        ai: &croffle_engine::ai::Ai::new("/nonexistent".into()),
        pool,
        nodes: &Hub::default(),
        channels: &Channels::default(),
        events,
        session,
        turn,
        device: owner.number,
        bot,
        approval_mode: ApprovalMode::Auto,
        calls: None,
        call: None,
    };
    let question = "Are you free at noon?";
    let ask = json!({"op":"ask", "target":target, "text":question});
    let ask = format!("/friends {ask}");
    let focus = tools::Focus::default();
    let (mut client, _, _) = Client::connect(owner.addr, &owner.key, 0).await;
    let (answer, ()) = tokio::join!(tools::execute(&context, &focus, &ask), async {
        let asked = until(&mut client, "approval_requested").await;
        // Devices never learn of the hidden conversation.
        assert_eq!(asked.session_id, 0);
        assert!(asked.text.ends_with(question));
        client.send(decide(asked.approval_id, true)).await;
        // As the friend's own worker, which belongs to another workspace.
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let answered = sqlx::query(
                    "UPDATE croffle.local_rooms r SET timeline = jsonb_set(r.timeline, \
                         '{messages}', r.timeline->'messages' || jsonb_build_array( \
                             q.m || jsonb_build_object('id', repeat('0a', 16), 'kind', 'reply', \
                                 'text', 'Yes, at noon.', 'reply_to', q.m->>'id'))) \
                     FROM croffle.local_rooms o \
                     CROSS JOIN LATERAL jsonb_array_elements(o.timeline->'messages') q(m) \
                     WHERE o.id = r.id AND q.m->>'text' = $1",
                )
                .bind(question)
                .execute(pool)
                .await
                .expect("reply");
                if answered.rows_affected() == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("question sent in time");
    });
    client.close().await;
    let answer: Value = serde_json::from_str(&answer.expect("a reply").text).expect("JSON");
    assert_eq!(answer, json!({"kind":"reply", "text":"Yes, at noon."}));
}

#[tokio::test]
async fn any_turn_can_discover_friends_but_ask_only_what_they_share() {
    let harness = Harness::start().await;
    let device = Device::owner(&harness).await;
    device.bot("First").await;
    device.bot("Second").await;
    device.bot("Third").await;
    let bots = device.get("/api/bots").await;
    let bot = bots[0]["id"].as_i64().expect("first");
    let other = bots[1]["id"].as_i64().expect("second");
    let third = bots[2]["id"].as_i64().expect("third");
    let events = Events::new(harness.pool.clone());
    for cause in [
        "group",
        "guest",
        "channel",
        "connected",
        "assignment",
        "report",
        "bot_message",
        "scheduled",
        "check_back",
    ] {
        let (lead, members) = match cause {
            "group" => (bot, vec![bot, other]),
            "guest" => (other, vec![other, third]),
            _ => (bot, Vec::new()),
        };
        let session = sqlx::query_scalar(
            "INSERT INTO croffle.sessions (bot_id, is_primary, members, channel_only, connected_app) \
             VALUES ($1, false, $2, $3, $4) RETURNING id",
        )
        .bind(lead)
        .bind(members)
        .bind(cause == "channel")
        .bind(cause == "connected")
        .fetch_one(&harness.pool)
        .await
        .expect("session");
        let event = |kind: &str, text: String| v1::Event {
            session_id: session,
            bot_id: bot,
            kind: kind.to_owned(),
            text,
            ..v1::Event::default()
        };
        let kind = match cause {
            "group" | "guest" | "channel" | "connected" => "user",
            _ => cause,
        };
        let origin = events
            .append(device.number, event(kind, BRIEF.into()))
            .await
            .expect("cause");
        let turn = events
            .append(
                device.number,
                event("ai_started", origin.cursor.to_string()),
            )
            .await
            .expect("turn")
            .cursor;
        sqlx::query(
            "UPDATE croffle.sessions SET ai_turn = $2, lease = nextval('croffle.session_leases'), \
             lease_expires = now() + interval '1 hour' WHERE id = $1",
        )
        .bind(session)
        .bind(turn)
        .execute(&harness.pool)
        .await
        .expect("lease");
        let context = tools::Context {
            ai: &croffle_engine::ai::Ai::new("/nonexistent".into()),
            pool: &harness.pool,
            nodes: &Hub::default(),
            channels: &Channels::default(),
            events: &events,
            session,
            turn,
            device: device.number,
            bot,
            approval_mode: ApprovalMode::Auto,
            calls: None,
            call: None,
        };
        for action in [
            LIST,
            r#"/friends {"op":"ask","target":"someone","text":"When?"}"#,
        ] {
            let answer = tools::execute(&context, &tools::Focus::default(), action).await;
            if action == LIST {
                let listed = answer
                    .unwrap_or_else(|fault| panic!("{cause}: {fault:?}"))
                    .text;
                let listed: Value = serde_json::from_str(&listed).expect("JSON");
                assert_eq!(listed["bots"], json!([]));
            } else {
                // Nobody shared this target.
                assert!(matches!(answer, Err(Fault::Forbidden)), "{cause}: {action}");
            }
        }
    }
    harness.finish().await;
}
