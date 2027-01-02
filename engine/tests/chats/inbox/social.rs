use serde_json::{Value, json};

use super::{INBOX, create_chat, only, poll};
use crate::support::accounts::{Device, finish, start};

const SOCIAL: &str = "/api/social";
const PEOPLE: &str = "/api/people";

#[tokio::test]
async fn friend_occurrences_and_new_direct_messages_belong_only_to_the_recipient() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let bob = owner.invite("bob").await;
    let carol = owner.invite("carol").await;
    let empty = bob.read(INBOX).await;
    let invite = json!({"op":"request", "username":"bob"});
    owner.post(SOCIAL, &invite).await;
    let first = only(&poll(&bob, empty.header("etag").expect("empty tag")).await);
    assert_eq!(first["target"], owner.user);
    assert_eq!(
        first["sender"],
        json!({"kind":"person", "id":owner.user, "name":first["title"]})
    );
    assert_eq!(first["chat"], Value::Null);
    assert_eq!(first["unread"], 1);
    assert_eq!(first["kind"], "friend");
    assert_eq!(first["pending"], true);
    assert_eq!(owner.get(INBOX).await["items"], json!([]));
    assert_eq!(carol.get(INBOX).await["items"], json!([]));
    bob.post(INBOX, &json!({"read":[first["id"]]})).await;
    bob.post(SOCIAL, &json!({"op":"reject", "user":owner.user}))
        .await;
    owner.post(SOCIAL, &invite).await;
    let second = only(&bob.read(INBOX).await);
    assert_ne!(first["id"], second["id"]);
    assert_eq!(second["read"], false);
    bob.post(SOCIAL, &json!({"op":"accept", "user":owner.user}))
        .await;
    let direct = json!({"op":"chat", "members":[{"user":bob.user, "bot_id":null}],
                        "bot_id":null, "title":"Plans"});
    let room = &owner.post(SOCIAL, &direct).await["room"];
    let send =
        |text: &str| json!({"op":"send", "room":room, "target":null, "via_bot":false, "text":text});
    owner.post(PEOPLE, &send("First")).await;
    let message = only(&bob.read(INBOX).await);
    assert_eq!(message["room"], *room);
    assert_eq!(message["kind"], "reply");
    owner.post(PEOPLE, &send("Second")).await;
    bob.post(INBOX, &json!({"read":[message["id"]]})).await;
    let latest = bob.read(INBOX).await;
    let item = only(&latest);
    assert_eq!(item["count"], 2);
    assert_eq!(item["unread"], 2);
    assert_eq!(item["read"], false);
    assert_eq!(item["body"], "Second");
    assert_ne!(item["target"], message["target"]);
    assert_eq!(owner.get(INBOX).await["items"], json!([]));
    assert_eq!(carol.get(INBOX).await["items"], json!([]));
    let tag = latest.header("etag").expect("message tag");
    assert_eq!(poll(&bob, tag).await.status, 304);
    bob.post(INBOX, &json!({"read":[item["id"]]})).await;
    assert_eq!(only(&poll(&bob, tag).await)["unread"], 0);
    owner.post(PEOPLE, &send("Third")).await;
    let next = only(&bob.read(INBOX).await);
    assert_eq!(next["count"], 3);
    assert_eq!(next["unread"], 1);
    bob.post(SOCIAL, &json!({"op":"block", "user":owner.user}))
        .await;
    assert_eq!(poll(&bob, tag).await.status, 200);
    assert_eq!(bob.get(INBOX).await["items"], json!([]));
    finish(harness).await;
}

fn post(n: u32, author: &str, kind: &str, parent: Option<u32>, text: &str) -> Value {
    json!({"id":format!("{n:032x}"), "author":author, "kind":kind, "target":null,
           "reply_to":parent.map(|id| format!("{id:032x}")), "text":text,
           "via_bot":matches!(kind, "reply" | "offer")})
}

#[tokio::test]
async fn room_inbox_previews_use_only_the_saved_chat_link_labels() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let me = &owner.user;
    let peer = "a".repeat(32);
    let room = "d".repeat(32);
    let raw = "@OWNER **#[9223372036854775807:%23%5B7:Nested%5D]** #[8:%2523]";
    let timeline = json!({
        "id":room, "title":"#[42:%23%5B7:Room%5D]", "host":me, "status":"active",
        "members":[{"id":me,"name":"Owner"},{"id":peer,"name":"Sam"}],
        "messages":[post(1, &peer, "message", None, raw)]
    });
    sqlx::query("INSERT INTO croffle.people_rooms (id, me, timeline) VALUES ($1, $2, $3)")
        .bind(&room)
        .bind(me)
        .bind(&timeline)
        .execute(&harness.pool)
        .await
        .expect("room with a saved mention");
    let item = only(&owner.read(INBOX).await);
    assert_eq!(item["kind"], "mention");
    assert_eq!(item["body"], "@OWNER ##[7:Nested] #%23");
    assert_eq!(item["chat"], "#[42:%23%5B7:Room%5D]");
    assert_eq!(item["title"], "#[42:%23%5B7:Room%5D] · Sam");
    let stored: Value =
        sqlx::query_scalar("SELECT timeline FROM croffle.people_rooms WHERE id = $1")
            .bind(&room)
            .fetch_one(&harness.pool)
            .await
            .expect("stored room");
    assert_eq!(stored, timeline);
    finish(harness).await;
}

#[tokio::test]
async fn group_activity_requires_a_mention_a_personal_reply_or_the_right_consent() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let (_, bot) = create_chat(&owner, "Atlas").await;
    let me = &owner.user;
    let peer = &"a".repeat(32);
    let other = &"b".repeat(32);
    let room = &"d".repeat(32);
    let member =
        |id: &str, name: &str| json!({"id":id,"name":name,"bot":"Atlas","allow_bots":true});
    let question = |n, author: &str, target: &str| {
        let mut msg = post(n, author, "message", None, "When?");
        msg["target"] = json!(target);
        msg
    };
    let asked = question(5, peer, me);
    let offer = post(6, me, "offer", Some(5), "Shall I ask?");
    let confirm = post(7, peer, "confirm", Some(6), "Yes, please ask.");
    let pending = post(9, peer, "offer", Some(8), "Shall I ask?");
    let timeline = json!({"id":room,"title":"Outing","host":me,"status":"active",
    "members":[member(me,"Owner"),member(peer,"Sam"),member(other,"Kim")],
    "messages":[post(1, peer, "message", None, "(@OWNER), ready?"),
        post(2, other, "message", None, "x@owner.test @owner2 @owner_team"),
        question(3, other, peer),post(4, peer, "reply", Some(3), "Unrelated"),
        asked,offer,confirm,question(8, me, peer),pending,
        question(10, me, peer),post(11, peer, "reply", Some(10), "Tomorrow"),
        question(12, other, peer),post(13, peer, "offer", Some(12), "Shall I ask?"),
        question(14, me, peer),post(15, peer, "offer", Some(14), "Shall I ask?"),
        post(16, me, "confirm", Some(15), "Yes, please ask."),
        post(17, peer, "decision", Some(16), "Friday")
    ]});
    sqlx::query(
        "INSERT INTO croffle.people_rooms (id, me, bot_id, timeline) VALUES ($1, $2, $3, $4)",
    )
    .bind(room)
    .bind(me)
    .bind(bot)
    .bind(timeline)
    .execute(&harness.pool)
    .await
    .expect("room");
    let feed = owner.get(INBOX).await;
    let items = feed["items"].as_array().expect("items");
    assert_eq!(items.len(), 3);
    let find = |kind: &str| {
        items
            .iter()
            .find(|item| item["kind"] == kind)
            .expect("personal activity")
    };
    assert_eq!(find("mention")["body"], "(@OWNER), ready?");
    assert_eq!(find("mention")["count"], 1);
    let sam = json!({"kind":"person", "id":peer, "name":"Sam"});
    assert_eq!(find("mention")["sender"], sam);
    assert_eq!(find("reply")["sender"], sam);
    assert_eq!(
        find("offer")["sender"],
        json!({"kind":"bot", "id":null, "name":"Atlas"})
    );
    for item in items {
        assert_eq!(item["chat"], "Outing");
        assert_eq!(item["unread"], item["count"]);
        assert_eq!(item["action"], Value::Null);
    }
    assert_eq!(find("reply")["body"], "Friday");
    assert_eq!(find("reply")["count"], 2);
    assert_eq!(find("offer")["target"], pending["id"]);
    assert_eq!(find("offer")["pending"], true);
    let before = owner.read(INBOX).await;
    sqlx::query("UPDATE croffle.inbox_posts SET received_at = now() - interval '8 days'")
        .execute(&harness.pool)
        .await
        .expect("age posts");
    let old = poll(&owner, before.header("etag").expect("recent tag")).await;
    assert_eq!(only(&old)["id"], find("offer")["id"]);
    owner
        .post(
            PEOPLE,
            &json!({"op":"cancel", "room":room, "offer":pending["id"]}),
        )
        .await;
    let empty = owner.read(INBOX).await;
    // A public confirmation alone can never open an owner's private request.
    assert_eq!(owner.get(INBOX).await["items"], json!([]));
    sqlx::query(
        "INSERT INTO croffle.people_requests \
        (room, question, revision, response, draft, rule, confirmation) \
        VALUES ($1, $2, 0, $3, 'private draft', 'private rule', $4)",
    )
    .bind(room)
    .bind(asked)
    .bind(offer)
    .bind(confirm["id"].as_str().expect("confirmation"))
    .execute(&harness.pool)
    .await
    .expect("worker confirmation");
    let request = only(&poll(&owner, empty.header("etag").expect("tag")).await);
    assert_eq!(request["target"], confirm["id"]);
    assert_eq!(request["kind"], "request");
    assert_eq!(request["sender"], sam);
    assert!(!request.to_string().contains("private"));
    // The owner of a bot asked in private learns no more than the title has.
    let direct = async |change: &str| {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE croffle.people_rooms SET timeline = timeline {change}"
        )))
        .execute(&harness.pool)
        .await
        .expect("change the room");
    };
    direct(r#"|| '{"direct":true}'"#).await;
    let hidden = only(&owner.read(INBOX).await);
    assert_eq!(hidden["title"], "Atlas · Sam");
    assert_eq!(hidden["chat"], "Atlas");
    assert_eq!(
        hidden["sender"],
        json!({"kind":"person", "id":null, "name":"Sam"})
    );
    direct("- 'direct'").await;
    let pending = &owner.get(PEOPLE).await["pending"][0];
    assert_eq!(pending["draft"], "private draft");
    assert!(pending.get("rule").is_none());
    owner.post(INBOX, &json!({"read":[request["id"]]})).await;
    let read = only(&owner.read(INBOX).await);
    assert_eq!(read["read"], true);
    assert_eq!(read["pending"], true);
    owner
        .post(
            PEOPLE,
            &json!({"op":"resolve","room":room,"request":confirm["id"],
                               "action":"decline","text":""}),
        )
        .await;
    assert_eq!(owner.get(INBOX).await["items"], json!([]));
    let saved: String =
        sqlx::query_scalar("SELECT rule FROM croffle.people_requests WHERE room = $1")
            .bind(room)
            .fetch_one(&harness.pool)
            .await
            .expect("historical request");
    assert_eq!(saved, "private rule");
    finish(harness).await;
}
