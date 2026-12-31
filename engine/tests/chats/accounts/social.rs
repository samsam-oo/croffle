//! A room can include a friend's bot without granting access to that bot
//! elsewhere or revealing the private brief behind a delegated question.

use serde_json::{Value, json};

use super::{ACCOUNTS, Device, PEOPLE, SOCIAL, finish, parsed, start};
use crate::fakes::{Fakes, TOKEN_A};
use crate::support::Harness;
use crate::support::accounts::repeat_ids;

mod answers;
mod direct;
mod edits;
mod expand;
mod federation;
mod group;
mod load;
mod long;
mod questions;
mod rejoin;
mod room_chats;
mod room_files;
mod room_log;

fn contact<'a>(snapshot: &'a Value, peer: &Device) -> &'a Value {
    snapshot["contacts"]
        .as_array()
        .expect("contact list")
        .iter()
        .find(|contact| contact["id"] == peer.user)
        .expect("contact present")
}

/// The viewer's copy: the room with what stays on this engine beside it.
fn copy<'a>(snapshot: &'a Value, id: &Value) -> &'a Value {
    snapshot["rooms"]
        .as_array()
        .expect("room list")
        .iter()
        .find(|local| local["room"]["id"] == *id)
        .expect("room present")
}

fn room<'a>(snapshot: &'a Value, id: &Value) -> &'a Value {
    &copy(snapshot, id)["room"]
}

fn now() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after 1970");
    i64::try_from(now.as_millis()).expect("milliseconds")
}

/// One per message of the room, or the app would date the wrong posts.
fn times(snapshot: &Value, id: &Value) -> Vec<i64> {
    let copy = copy(snapshot, id);
    let times: Vec<i64> =
        serde_json::from_value(copy["sent_at"].clone()).expect("Unix milliseconds");
    let messages = copy["room"]["messages"].as_array().expect("messages");
    assert_eq!(times.len(), messages.len());
    times
}

fn quoting(room: &Value, text: &str, quote: &Value) -> Value {
    let mut post = send(room, None, text, false);
    post["quote"] = quote.clone();
    post
}

fn member<'a>(timeline: &'a Value, owner: &Device) -> &'a Value {
    timeline["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|m| m["id"] == owner.user)
        .expect("participant")
}

fn request(username: &str) -> Value {
    json!({"op":"request", "username":username})
}

fn action(op: &str, peer: &Device) -> Value {
    json!({"op":op, "user":peer.user})
}

async fn friends(from: &Device, to: &Device, username: &str) {
    from.post(SOCIAL, &request(username)).await;
    to.post(SOCIAL, &action("accept", from)).await;
}

async fn trio(harness: &Harness) -> (Device, Device, Device) {
    let alice = Device::owner(harness).await;
    let bob = alice.invite("bob").await;
    let carol = alice.invite("carol").await;
    friends(&alice, &bob, "bob").await;
    friends(&alice, &carol, "carol").await;
    friends(&bob, &carol, "carol").await;
    (alice, bob, carol)
}

async fn bots<const N: usize>(owner: &Device, names: [&str; N]) -> [Value; N] {
    for name in names {
        owner.bot(name).await;
    }
    let mut listing = owner.get("/api/bots").await;
    let roster = listing.as_array_mut().expect("bots");
    names.map(|name| {
        roster
            .iter_mut()
            .find(|bot| bot["name"] == name)
            .expect("created bot")["id"]
            .take()
    })
}

fn dm(peer: &Device) -> Value {
    json!({"op":"chat", "members":[{"user":peer.user, "bot_id":null}], "bot_id":null, "title":""})
}

fn send(room: &Value, target: Option<&Device>, text: &str, via_bot: bool) -> Value {
    json!({"op":"send", "room":room, "target":target.map(|peer| &peer.user),
           "text":text, "via_bot":via_bot})
}

#[tokio::test]
async fn requests_use_current_handles_and_blocking_ends_an_existing_dm() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let eve = alice.invite("eve").await;
    let update = |username: &str| {
        json!({"op":"update", "username":username, "name":"Bobby",
               "status":"On holiday", "avatar":""})
    };
    assert_eq!(bob.write(ACCOUNTS, &update("@OWNER")).await.status, 409);
    let mut unsafe_picture = update("traveler");
    unsafe_picture["avatar"] = json!("https://example.com/tracker.png");
    bob.deny(ACCOUNTS, &unsafe_picture).await;
    let mut forged = update("traveler");
    forged["user"] = json!(alice.user);
    bob.deny(ACCOUNTS, &forged).await;
    bob.post(ACCOUNTS, &update("Traveler")).await;
    assert_eq!(bob.get(PEOPLE).await["profile"]["name"], "Bobby");
    alice.deny(SOCIAL, &request("bob")).await;
    alice.deny(SOCIAL, &request("@owner")).await;
    alice.post(SOCIAL, &request("@TRAVELER")).await;
    let outgoing = alice.get(SOCIAL).await;
    let peer = contact(&outgoing, &bob);
    assert_eq!(peer["relation"], "outgoing");
    assert_eq!(peer["name"], "Bobby");
    assert_eq!(peer["status"], "On holiday");
    assert_eq!(peer["username"], "traveler");
    let incoming = bob.get(SOCIAL).await;
    assert_eq!(contact(&incoming, &alice)["relation"], "incoming");
    bob.deny(SOCIAL, &request("owner")).await;
    alice.deny(SOCIAL, &action("accept", &bob)).await;
    alice.deny(SOCIAL, &dm(&bob)).await;
    bob.post(SOCIAL, &action("reject", &alice)).await;
    assert_eq!(alice.get(SOCIAL).await["contacts"], json!([]));

    friends(&alice, &bob, "traveler").await;
    let (first, reverse) = tokio::join!(async { alice.post(SOCIAL, &dm(&bob)).await }, async {
        bob.post(SOCIAL, &dm(&alice)).await
    });
    assert_eq!(first, reverse);
    let id = &first["room"];
    let post = send(id, None, "Just us", false);
    bob.post(PEOPLE, &post).await;
    let listing = alice.get(PEOPLE).await;
    let message = &room(&listing, id)["messages"][0];
    assert_eq!(message["author"], bob.user);
    assert_eq!(message["text"], "Just us");
    // Knowing a room ID never makes another paired device a participant.
    assert_eq!(eve.get(PEOPLE).await["rooms"], json!([]));
    eve.deny(PEOPLE, &post).await;
    eve.deny(PEOPLE, &json!({"op":"close", "room":id})).await;
    alice.post(SOCIAL, &action("block", &bob)).await;
    let blocked = alice.get(SOCIAL).await;
    assert_eq!(contact(&blocked, &bob)["relation"], "blocked");
    bob.deny(PEOPLE, &post).await;
    bob.deny(SOCIAL, &request("owner")).await;
    bob.deny(SOCIAL, &dm(&alice)).await;
    alice.post(SOCIAL, &action("unblock", &bob)).await;
    alice.deny(SOCIAL, &dm(&bob)).await;
    friends(&bob, &alice, "owner").await;
    assert_ne!(alice.post(SOCIAL, &dm(&bob)).await["room"], *id);
    bob.deny(PEOPLE, &post).await;
    finish(harness).await;
}

fn grant(peer: &Device, bots: &[&Value]) -> Value {
    json!({"op":"grant", "user":peer.user, "bot_ids":bots})
}

fn revoke(peer: &Device, bot: &Value) -> Value {
    json!({"op":"revoke", "user":peer.user, "bot_id":bot})
}

#[tokio::test]
async fn chat_rejects_obsolete_sharing_even_when_the_caller_owns_the_bot() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    friends(&alice, &bob, "bob").await;
    let [planner] = bots(&bob, ["Planner"]).await;
    let rule = "Keep the guest list private.";
    let mut chat = dm(&alice);
    chat["bot_id"] = planner.clone();
    bob.deny(SOCIAL, &chat).await;
    let mut fresh = chat.clone();
    fresh["fresh"] = json!(true);
    for request in [&chat, &fresh] {
        for (field, value) in [
            ("share", Value::Null),
            ("share", json!({"users":[alice.user]})),
            ("share", json!({"users":[alice.user],"rules":rule})),
            ("shares", json!([{"bot_id":planner,"users":[alice.user]}])),
            (
                "shares",
                json!([{"bot_id":planner,"users":[alice.user],"rules":""}]),
            ),
            ("rules", json!(rule)),
        ] {
            let mut obsolete = request.clone();
            obsolete[field] = value;
            assert_eq!(bob.write(SOCIAL, &obsolete).await.status, 400);
        }
    }
    // The number exists in Bob's workspace, not in Alice's.
    let mut forged = dm(&bob);
    forged["fresh"] = json!(true);
    forged["bot_id"] = planner.clone();
    alice.deny(SOCIAL, &forged).await;
    forged["user"] = json!(bob.user);
    alice.deny(SOCIAL, &forged).await;
    let obsolete = json!({"bot_id":planner, "rules":rule});
    for request in [
        json!({"op":"share","user":alice.user,"sharing":[obsolete]}),
        json!({"op":"share","user":alice.user,"sharing":[]}),
        json!({"op":"grant","user":alice.user,"bot_ids":[obsolete]}),
        json!({"op":"grant","user":alice.user,"bot_ids":[planner],"rules":rule}),
    ] {
        assert_eq!(bob.write(SOCIAL, &request).await.status, 400);
    }
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &alice)["sharing"],
        json!([])
    );
    assert_eq!(bob.get(PEOPLE).await["rooms"], json!([]));

    // Legacy chats still need standing access.
    bob.post(SOCIAL, &grant(&alice, &[&planner])).await;
    let created = bob.post(SOCIAL, &chat).await;
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &alice)["sharing"],
        json!([{"bot_id":planner}])
    );
    let visible = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&visible, &bob)["bots"],
        json!([{"id":planner, "name":"Planner"}])
    );
    assert!(!visible.to_string().contains(rule));
    let mut reverse = dm(&bob);
    reverse["members"][0]["bot_id"] = planner.clone();
    assert_eq!(alice.post(SOCIAL, &reverse).await, created);
    let id = &created["room"];
    let question = send(id, Some(&bob), "When is the party?", false);
    alice.post(PEOPLE, &question).await;
    assert_eq!(
        room(&bob.get(PEOPLE).await, id)["messages"][0]["target"],
        bob.user
    );
    assert!(!alice.get(PEOPLE).await.to_string().contains(rule));
    finish(harness).await;
}

#[tokio::test]
async fn fresh_chat_allows_delegation_only_in_the_room_and_checks_every_listener() {
    let (harness, fakes) = start().await;
    fakes.install();
    let (sender, host, carol) = trio(&harness).await;
    let [scout, weather] = bots(&host, ["Scout", "Weather"]).await;
    repeat_ids(
        &harness.db,
        &[("bot_records", scout.as_i64().expect("bot ID"))],
    )
    .await;
    let [planner] = bots(&sender, ["Planner"]).await;
    assert_eq!(scout, planner);
    configure(&sender, &[&planner], &harness.pool, &fakes, "", TOKEN_A).await;
    host.post(SOCIAL, &grant(&sender, &[&weather])).await;
    sender.post(SOCIAL, &grant(&host, &[&planner])).await;

    let group = json!({"op":"chat", "fresh":true, "bot_id":scout, "title":"Trip", "members":[
        {"user":sender.user, "bot_id":planner}, {"user":carol.user, "bot_id":null}
    ]});
    let before = host.get(SOCIAL).await;
    host.deny(SOCIAL, &group).await;
    assert_eq!(host.get(SOCIAL).await, before);
    assert_eq!(
        contact(&sender.get(SOCIAL).await, &carol)["sharing"],
        json!([])
    );
    assert_eq!(host.get(PEOPLE).await["rooms"], json!([]));

    sender.post(SOCIAL, &grant(&carol, &[&planner])).await;
    let id = &host.post(SOCIAL, &group).await["room"];
    let after = host.get(SOCIAL).await;
    assert_eq!(
        contact(&after, &sender)["sharing"],
        json!([{"bot_id":weather}])
    );
    assert_eq!(contact(&after, &carol)["sharing"], json!([]));
    assert_eq!(
        contact(&sender.get(SOCIAL).await, &carol)["sharing"],
        json!([{"bot_id":planner}])
    );

    let question = send(id, Some(&host), "Any good trails?", false);
    let mut forged = question.clone();
    forged["author"] = json!(host.user);
    sender.deny(PEOPLE, &forged).await;
    let mut forged = question.clone();
    forged["author_bot"] = planner;
    sender.deny(PEOPLE, &forged).await;
    sender.post(PEOPLE, &question).await;
    let brief = send(id, Some(&host), "Have Planner ask Scout", true);
    carol.deny(PEOPLE, &brief).await;
    fakes.review(r#"{"text":"Which days work?"}"#);
    sender.post(PEOPLE, &brief).await;
    let view = carol.get(PEOPLE).await;
    let [post, delegated] = room(&view, id)["messages"]
        .as_array()
        .expect("messages")
        .as_slice()
    else {
        panic!("one human and one delegated question")
    };
    assert_eq!(post["author"], sender.user);
    assert_eq!(post["via_bot"], false);
    assert_eq!(post["text"], question["text"]);
    assert_eq!(delegated["author"], sender.user);
    assert_eq!(delegated["target"], host.user);
    assert_eq!(delegated["via_bot"], true);
    assert_eq!(delegated["text"], "Which days work?");
    let mut elsewhere = dm(&host);
    elsewhere["members"][0]["bot_id"] = scout;
    sender.deny(SOCIAL, &elsewhere).await;
    finish(harness).await;
}

#[tokio::test]
async fn every_listener_must_have_a_grant_and_revocation_stops_existing_rooms() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let carol = alice.invite("carol").await;
    alice.bot("Scout").await;
    let mine = &alice.get("/api/bots").await[0]["id"];
    repeat_ids(
        &harness.db,
        &[("bot_records", mine.as_i64().expect("bot ID"))],
    )
    .await;
    bob.bot("Weather").await;
    let his = &bob.get("/api/bots").await[0]["id"];
    assert_eq!(mine, his, "bot numbers overlap across these workspaces");
    bob.bot("Planner").await;
    bob.bot("Hidden journal").await;
    let planner = &bob.get("/api/bots").await[1]["id"];
    let both = grant(&alice, &[planner, his]);
    bob.deny(SOCIAL, &both).await;
    friends(&alice, &bob, "bob").await;
    friends(&alice, &carol, "carol").await;
    let group = json!({"op":"chat", "bot_id":null, "title":"Workshop", "members":[
        {"user":bob.user, "bot_id":planner}, {"user":carol.user, "bot_id":null}
    ]});
    let mut strangers = group.clone();
    strangers["members"][0]["bot_id"] = Value::Null;
    alice.deny(SOCIAL, &strangers).await;
    friends(&bob, &carol, "carol").await;
    let ask = json!({"op":"chat", "members":[{"user":bob.user, "bot_id":planner}],
                     "bot_id":null, "title":""});
    alice.deny(SOCIAL, &ask).await;
    bob.post(SOCIAL, &both).await;
    let contacts = alice.get(SOCIAL).await;
    let visible = contact(&contacts, &bob)["bots"]
        .as_array()
        .expect("shared bots");
    assert_eq!(visible.len(), 2);
    assert!(visible.contains(&json!({"id":planner, "name":"Planner"})));
    assert!(visible.contains(&json!({"id":his, "name":"Weather"})));
    assert_eq!(contact(&contacts, &bob)["sharing"], json!([]));
    let private = bob.get(SOCIAL).await;
    let grants = contact(&private, &alice)["sharing"]
        .as_array()
        .expect("grants");
    assert_eq!(grants.len(), 2);
    assert!(grants.contains(&json!({"bot_id":planner})));
    assert!(grants.contains(&json!({"bot_id":his})));
    assert_eq!(contact(&carol.get(SOCIAL).await, &bob)["bots"], json!([]));

    let direct = alice.post(SOCIAL, &ask).await;
    let people_only = alice.post(SOCIAL, &dm(&bob)).await;
    assert_ne!(direct, people_only);
    let mut two_bots = ask.clone();
    two_bots["bot_id"] = mine.clone();
    // Legacy DM lookup cannot authorize the caller's bot.
    alice.deny(SOCIAL, &two_bots).await;
    alice.post(SOCIAL, &grant(&bob, &[mine])).await;
    let bots = alice.post(SOCIAL, &two_bots).await;
    assert_ne!(bots, direct);
    let reverse = json!({"op":"chat", "members":[{"user":alice.user, "bot_id":mine}],
                         "bot_id":planner, "title":""});
    assert_eq!(bob.post(SOCIAL, &reverse).await, bots);
    // A standing grant doesn't put the sender's bot in the people-to-bot DM.
    let brief = send(&direct["room"], Some(&bob), "Ask for a date", true);
    alice.deny(PEOPLE, &brief).await;
    assert!(!bob.get(PEOPLE).await.to_string().contains("Ask for a date"));

    alice.deny(SOCIAL, &group).await;
    bob.post(SOCIAL, &grant(&carol, &[planner])).await;
    let created = alice.post(SOCIAL, &group).await;
    let id = &created["room"];
    let question = send(id, Some(&bob), "Which day?", false);
    alice.post(PEOPLE, &question).await;
    for listener in [&alice, &bob, &carol] {
        let listing = listener.get(PEOPLE).await;
        let message = &room(&listing, id)["messages"][0];
        assert_eq!(message["author"], alice.user);
        assert_eq!(message["target"], bob.user);
        assert_eq!(message["text"], "Which day?");
        if listener.user != bob.user {
            assert!(!listing.to_string().contains("Hidden journal"));
        }
    }
    // Carol loses access. Alice may still ask in her DM, not in the group.
    bob.post(SOCIAL, &revoke(&carol, planner)).await;
    alice.deny(PEOPLE, &question).await;
    let private_question = send(&direct["room"], Some(&bob), "Which day?", false);
    alice.post(PEOPLE, &private_question).await;
    bob.post(SOCIAL, &revoke(&alice, planner)).await;
    assert_eq!(
        contact(&alice.get(SOCIAL).await, &bob)["bots"],
        json!([{"id":his,"name":"Weather"}])
    );
    alice.deny(PEOPLE, &private_question).await;
    alice.deny(SOCIAL, &ask).await;
    let delegated = send(&bots["room"], Some(&bob), "Ask for a date", true);
    alice.deny(PEOPLE, &delegated).await;
    assert_eq!(
        room(&alice.get(PEOPLE).await, &bots["room"])["status"],
        "closed"
    );
    let human = send(&people_only["room"], None, "Hello", false);
    alice.post(PEOPLE, &human).await;
    let suspend = json!({"op":"suspend", "user":bob.user, "suspended":true});
    alice.post(ACCOUNTS, &suspend).await;
    alice.deny(PEOPLE, &human).await;
    alice.deny(SOCIAL, &dm(&bob)).await;
    finish(harness).await;
}

async fn configure(
    owner: &Device,
    bots: &[&Value],
    pool: &croffle_engine::db::PgPool,
    fakes: &Fakes,
    prefix: &str,
    token: &str,
) {
    let account = json!({"provider":"codex", "label":"Main"});
    let added = parsed(owner.write("/api/ai/accounts", &account).await, 201);
    let id = added["id"].as_i64().expect("AI account ID");
    let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("AI profile");
    fakes.sign_in("codex", &format!("{prefix}{dir}"), token);
    for bot in bots {
        let settings = json!({"bot_id":bot, "steps":[
            {"provider":"codex", "account_id":id, "model":""}
        ]});
        owner.post("/api/ai/settings", &settings).await;
    }
}

#[tokio::test]
async fn delegation_keeps_the_brief_private_and_stops_on_revocation() {
    let (harness, fakes) = start().await;
    fakes.install();
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    alice.bot("Scout").await;
    bob.bot("Planner").await;
    let sender = &alice.get("/api/bots").await[0]["id"];
    let target = &bob.get("/api/bots").await[0]["id"];
    configure(&alice, &[sender], &harness.pool, &fakes, "", TOKEN_A).await;

    friends(&alice, &bob, "bob").await;
    alice.post(SOCIAL, &grant(&bob, &[sender])).await;
    bob.post(SOCIAL, &grant(&alice, &[target])).await;
    let chat = json!({"op":"chat", "bot_id":sender, "title":"",
                      "members":[{"user":bob.user, "bot_id":target}]});
    let id = &alice.post(SOCIAL, &chat).await["room"];
    let brief = "Ask about dates for a surprise party for Sam.";
    let public = "Is next Thursday free?";
    fakes.review(&json!({"text":public}).to_string());
    let question = send(id, Some(&bob), brief, true);
    alice.post(PEOPLE, &question).await;
    let prompt = fakes.record("review-codex-alpha");
    assert!(prompt.contains(brief));
    let listing = bob.get(PEOPLE).await;
    let message = &room(&listing, id)["messages"][0];
    assert_eq!(message["text"], public);
    assert_eq!(message["author"], alice.user);
    assert_eq!(message["via_bot"], true);
    assert!(!listing.to_string().contains(brief));

    bob.post(SOCIAL, &revoke(&alice, target)).await;
    alice.deny(PEOPLE, &question).await;
    assert_eq!(fakes.record("review-codex-alpha"), prompt);
    finish(harness).await;
}
