//! A local contact can read the shared timeline, not the other account's
//! rules or its unshared bots. A grant is specific to the entire audience.

use serde_json::{Value, json};

use super::{ACCOUNTS, Device, PEOPLE, SOCIAL, finish, parsed, start};
use crate::fakes::{Fakes, TOKEN_A};
use crate::support::Harness;

mod answers;
mod direct;
mod expand;
mod group;

fn contact<'a>(snapshot: &'a Value, peer: &Device) -> &'a Value {
    snapshot["contacts"]
        .as_array()
        .expect("contact list")
        .iter()
        .find(|contact| contact["id"] == peer.user)
        .expect("contact present")
}

fn room<'a>(snapshot: &'a Value, id: &Value) -> &'a Value {
    &snapshot["rooms"]
        .as_array()
        .expect("room list")
        .iter()
        .find(|local| local["room"]["id"] == *id)
        .expect("room present")["room"]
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

fn grant(bot: &Value, allow_bots: bool, rules: &str) -> Value {
    json!({"bot_id":bot, "allow_bots":allow_bots, "rules":rules})
}

fn share(peer: &Device, grants: &[&Value]) -> Value {
    json!({"op":"share", "user":peer.user, "sharing":grants})
}

#[tokio::test]
async fn chat_shares_only_the_callers_bot_with_the_confirmed_recipient() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let carol = alice.invite("carol").await;
    friends(&alice, &bob, "bob").await;
    friends(&bob, &carol, "carol").await;
    bob.bot("Planner").await;
    let planner = &bob.get("/api/bots").await[0]["id"];
    let rule = "Keep the guest list private.";
    let mut chat = dm(&alice);
    chat["share"] = Value::Null;
    bob.deny(SOCIAL, &chat).await;
    chat["share"] = json!({"users":[alice.user]});
    bob.deny(SOCIAL, &chat).await;
    chat["bot_id"] = planner.clone();
    for users in [
        json!([alice.user, carol.user]),
        json!([alice.user, bob.user]),
        json!([alice.user, alice.user]),
        json!(["owner"]),
    ] {
        chat["share"]["users"] = users;
        bob.deny(SOCIAL, &chat).await;
    }
    chat["share"]["users"] = json!([alice.user]);
    for rules in ["", rule] {
        let mut invalid = chat.clone();
        invalid["share"]["rules"] = json!(rules);
        bob.deny(SOCIAL, &invalid).await;
    }
    let oversized = grant(planner, false, &"가".repeat(1366));
    bob.deny(SOCIAL, &share(&alice, &[&oversized])).await;
    let before = bob.get(SOCIAL).await;
    for friend in [&alice, &carol] {
        assert_eq!(contact(&before, friend)["sharing"], json!([]));
    }
    assert_eq!(bob.get(PEOPLE).await["rooms"], json!([]));

    // Alice has no bot, even though this number exists in Bob's workspace.
    let mut forged = dm(&bob);
    forged["bot_id"] = planner.clone();
    forged["share"] = json!({"users":[bob.user]});
    alice.deny(SOCIAL, &forged).await;

    let created = bob.post(SOCIAL, &chat).await;
    let after = bob.get(SOCIAL).await;
    assert_eq!(
        contact(&after, &alice)["sharing"],
        json!([grant(planner, false, "")])
    );
    assert_eq!(contact(&carol.get(SOCIAL).await, &bob)["bots"], json!([]));

    // Instructions added later in Friends stay private.
    let edited = grant(planner, false, rule);
    bob.post(SOCIAL, &share(&alice, &[&edited])).await;
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &alice)["sharing"],
        json!([edited])
    );
    let visible = alice.get(SOCIAL).await;
    assert_eq!(
        contact(&visible, &bob)["bots"],
        json!([{"id":planner, "name":"Planner", "allow_bots":false}])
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
async fn group_chat_commits_only_missing_grants_and_only_if_every_bot_can_join() {
    let (harness, _home) = start().await;
    let (alice, bob, carol) = trio(&harness).await;
    alice.bot("Scout").await;
    alice.bot("Weather").await;
    bob.bot("Planner").await;
    let bots = alice.get("/api/bots").await;
    let scout = &bots[0]["id"];
    let weather = grant(&bots[1]["id"], true, "Forecasts only.");
    let planner = &bob.get("/api/bots").await[0]["id"];
    let dates = grant(planner, false, "Dates only.");
    alice.post(SOCIAL, &share(&bob, &[&weather])).await;
    bob.post(SOCIAL, &share(&alice, &[&dates])).await;

    let mut group = json!({"op":"chat", "bot_id":scout, "title":"Trip", "members":[
        {"user":bob.user, "bot_id":planner}, {"user":carol.user, "bot_id":null}
    ], "share":{"users":[bob.user,carol.user]}});
    // Alice's consent cannot grant Bob's bot to Carol, even when IDs coincide.
    let before = alice.get(SOCIAL).await;
    alice.deny(SOCIAL, &group).await;
    assert_eq!(alice.get(SOCIAL).await, before);
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &carol)["sharing"],
        json!([])
    );
    assert_eq!(alice.get(PEOPLE).await["rooms"], json!([]));

    bob.post(SOCIAL, &share(&carol, &[&dates])).await;
    group["share"]["users"] = json!([bob.user]);
    assert_eq!(alice.write(SOCIAL, &group).await.status, 403);
    assert_eq!(
        contact(&alice.get(SOCIAL).await, &bob)["sharing"],
        json!([weather])
    );
    group["share"]["users"] = json!([bob.user, carol.user]);
    alice.post(SOCIAL, &group).await;
    let shared = grant(scout, false, "");
    let after = alice.get(SOCIAL).await;
    assert_eq!(contact(&after, &bob)["sharing"], json!([shared, weather]));
    assert_eq!(contact(&after, &carol)["sharing"], json!([shared]));

    // A stale confirmation cannot replace Carol's rules or silently regrant Bob.
    alice.post(SOCIAL, &share(&bob, &[&weather])).await;
    let trails = grant(scout, true, "Trails only.");
    alice.post(SOCIAL, &share(&carol, &[&trails])).await;
    assert_eq!(alice.write(SOCIAL, &group).await.status, 409);
    group.as_object_mut().expect("chat").remove("share");
    alice.deny(SOCIAL, &group).await;
    group["share"] = json!({"users":[bob.user]});
    alice.post(SOCIAL, &group).await;
    let updated = alice.get(SOCIAL).await;
    assert_eq!(contact(&updated, &bob)["sharing"], json!([shared, weather]));
    assert_eq!(contact(&updated, &carol)["sharing"], json!([trails]));
    assert_eq!(
        contact(&bob.get(SOCIAL).await, &carol)["sharing"],
        json!([dates])
    );
    finish(harness).await;
}

#[tokio::test]
async fn every_listener_must_have_a_grant_and_revocation_stops_existing_rooms() {
    let (harness, _home) = start().await;
    let alice = Device::owner(&harness).await;
    let bob = alice.invite("bob").await;
    let carol = alice.invite("carol").await;
    alice.bot("Scout").await;
    bob.bot("Weather").await;
    let mine = &alice.get("/api/bots").await[0]["id"];
    let his = &bob.get("/api/bots").await[0]["id"];
    assert_eq!(mine, his, "bot numbers overlap across these workspaces");
    bob.bot("Planner").await;
    bob.bot("Hidden journal").await;
    let planner = &bob.get("/api/bots").await[1]["id"];
    let rule = "Only mention the workshop dates, not the venue.";
    let schedule = grant(planner, false, rule);
    let backup = grant(his, true, "Only weather forecasts.");
    let both = share(&alice, &[&schedule, &backup]);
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
    assert!(!contacts.to_string().contains(rule));
    let visible = contact(&contacts, &bob)["bots"]
        .as_array()
        .expect("shared bots");
    assert_eq!(visible.len(), 2);
    assert!(visible.contains(&json!({"id":planner, "name":"Planner", "allow_bots":false})));
    let shared = visible
        .iter()
        .find(|bot| bot["id"] == *his)
        .expect("second bot");
    assert_eq!(shared["allow_bots"], true);
    assert_eq!(contact(&contacts, &bob)["sharing"], json!([]));
    let private = bob.get(SOCIAL).await;
    let grants = contact(&private, &alice)["sharing"]
        .as_array()
        .expect("grants");
    assert!(grants.contains(&schedule));
    assert!(grants.contains(&backup));
    assert_eq!(contact(&carol.get(SOCIAL).await, &bob)["bots"], json!([]));

    let direct = alice.post(SOCIAL, &ask).await;
    let people_only = alice.post(SOCIAL, &dm(&bob)).await;
    assert_ne!(direct, people_only);
    let mut two_bots = ask.clone();
    two_bots["bot_id"] = mine.clone();
    // Choosing one's own bot is not consent to share it with a friend.
    alice.deny(SOCIAL, &two_bots).await;
    let delegate = grant(mine, true, "Only ask about dates.");
    alice.post(SOCIAL, &share(&bob, &[&delegate])).await;
    let bots = alice.post(SOCIAL, &two_bots).await;
    assert_ne!(bots, direct);
    let reverse = json!({"op":"chat", "members":[{"user":alice.user, "bot_id":mine}],
                         "bot_id":planner, "title":""});
    assert_eq!(bob.post(SOCIAL, &reverse).await, bots);
    let brief = send(&bots["room"], Some(&bob), "Ask for a date", true);
    alice.deny(PEOPLE, &brief).await;
    assert!(!bob.get(PEOPLE).await.to_string().contains("Ask for a date"));

    alice.deny(SOCIAL, &group).await;
    bob.post(SOCIAL, &share(&carol, &[&schedule])).await;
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
            let snapshot = listing.to_string();
            assert!(!snapshot.contains(rule));
            assert!(!snapshot.contains("Hidden journal"));
        }
    }
    // Carol loses access. Alice may still ask in her DM, not in the group.
    bob.post(SOCIAL, &share(&carol, &[])).await;
    alice.deny(PEOPLE, &question).await;
    let private_question = send(&direct["room"], Some(&bob), "Which day?", false);
    alice.post(PEOPLE, &private_question).await;
    bob.post(SOCIAL, &share(&alice, &[&backup])).await;
    alice.deny(PEOPLE, &private_question).await;
    alice.deny(SOCIAL, &ask).await;
    alice.deny(PEOPLE, &brief).await;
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
    pool: &sqlx::PgPool,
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
async fn delegation_uses_only_the_senders_rules_and_publishes_only_the_question() {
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
    let rule = "Do not name the guest of honour.";
    let private = "Never disclose my home address.";
    let outgoing = grant(sender, false, rule);
    let incoming = grant(target, true, private);
    alice.post(SOCIAL, &share(&bob, &[&outgoing])).await;
    bob.post(SOCIAL, &share(&alice, &[&incoming])).await;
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
    assert!(prompt.contains(rule));
    assert!(!prompt.contains(private));
    let listing = bob.get(PEOPLE).await;
    let message = &room(&listing, id)["messages"][0];
    assert_eq!(message["text"], public);
    assert_eq!(message["author"], alice.user);
    assert_eq!(message["via_bot"], true);
    let snapshot = listing.to_string();
    assert!(!snapshot.contains(brief));
    assert!(!snapshot.contains(rule));

    // Keep sharing the same bot but withdraw permission to delegate to it.
    let restricted = grant(target, false, private);
    bob.post(SOCIAL, &share(&alice, &[&restricted])).await;
    alice.deny(PEOPLE, &question).await;
    assert_eq!(fakes.record("review-codex-alpha"), prompt);
    finish(harness).await;
}
