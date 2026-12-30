//! A schedule that runs in an archived chat brings the chat back into the
//! list, with one `chat_tree` event before its own (one that opens a chat for
//! each run does not, see `schedule_new_chat.rs`). Out of an archived
//! folder only that chat comes, to the root. A schedule that does not run
//! leaves the list as it is, and an archive or a cancel at the same moment
//! ends as if one had come after the other. Nested in `schedules.rs` for its
//! [`Env`].

use croffle_engine::auth::Auth;
use croffle_engine::channels::Channels;
use croffle_engine::chat::schedule;
use croffle_proto::v1;
use serde_json::{Value, json};

use super::handoffs::add_bot;
use super::{DAY, Env, joined, kinds};
use crate::fakes::TOKEN_A;
use crate::support::request;

const TREE: &str = "/api/chat/tree";

/// A change of the chat list; answers the ID of the item.
pub(super) async fn change(env: &Env, change: Value) -> i64 {
    let response = env.post(TREE, &change).await;
    assert_eq!(response.status, 200, "{change}: {response:?}");
    serde_json::from_str::<Value>(&response.body).expect("JSON")["id"]
        .as_i64()
        .expect("item ID")
}

pub(super) async fn chat_in(env: &Env, title: &str, members: &[i64], folder: Option<i64>) -> i64 {
    let chat = json!({"op": "chat", "bot_id": env.bot, "members": members, "title": title,
                      "folder_id": folder});
    change(env, chat).await
}

pub(super) async fn folder_in(env: &Env, title: &str, parent: Option<i64>) -> i64 {
    let id = change(env, json!({"op": "folder", "title": title})).await;
    let moved = json!({"op": "move", "kind": "folder", "id": id, "folder_id": parent});
    change(env, moved).await
}

pub(super) async fn archive(env: &Env, kind: &str, id: i64) {
    change(
        env,
        json!({"op": "archive", "kind": kind, "id": id, "archived": true}),
    )
    .await;
}

/// The chat list as devices read it.
pub(super) async fn tree(env: &Env) -> Value {
    let bearer = format!("Authorization: Bearer {}", env.key);
    let response = request(env.addr(), "GET", TREE, &[&bearer]).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON")
}

/// The chat or folder `id` in `list` of `tree`.
fn item<'t>(tree: &'t Value, list: &str, id: i64) -> &'t Value {
    tree[list]
        .as_array()
        .expect("list")
        .iter()
        .find(|item| item["id"] == id)
        .expect("listed")
}

/// The own archive flag and folder of chat `id`.
pub(super) async fn place(env: &Env, id: i64) -> (bool, Option<i64>) {
    sqlx::query_as("SELECT archived, folder_id FROM croffle.sessions WHERE id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .expect("read chat")
}

/// Cursor and actor of every `chat_tree` event after `after`.
pub(super) async fn changes(env: &Env, after: i64) -> Vec<(i64, i64)> {
    sqlx::query_as(
        "SELECT cursor, actor_id FROM croffle.events \
         WHERE kind = 'chat_tree' AND cursor > $1 ORDER BY cursor",
    )
    .bind(after)
    .fetch_all(&env.pool)
    .await
    .expect("read tree events")
}

/// Runs one pass that delivers only an item of `env.session`, stored first
/// as `kind`, and checks that the list changed once, just before it.
async fn brought_back(env: &Env, kind: &str) {
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    assert_eq!(events[0].kind, kind, "{events:?}");
    assert_eq!(
        changes(env, before).await,
        [(events[0].cursor - 1, env.other)],
        "announced once, for the approving device"
    );
}

/// A legacy reminder, a waking one and a prompt each bring back an archived
/// direct chat, and a prompt a group. The chat keeps its pin, title, folder
/// and place. Once it is visible, or was all along, nothing is announced.
#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_that_runs_brings_its_archived_chat_back() {
    let mut env = Env::start().await;
    let folder = folder_in(&env, "Work", None).await;
    env.session = chat_in(&env, "Deploys", &[], Some(folder)).await;
    change(
        &env,
        json!({"op": "pin", "id": env.session, "pinned": true}),
    )
    .await;
    let shown = tree(&env).await;

    for kind in ["reminder", "check_back", "scheduled"] {
        archive(&env, "chat", env.session).await;
        let stored = if kind == "scheduled" {
            "prompt"
        } else {
            "reminder"
        };
        let (id, _) = env.add(stored, "Check the build", -1, "daily", None).await;
        if kind == "check_back" {
            env.waking(id, None).await;
        }
        brought_back(&env, kind).await;
        let now = tree(&env).await;
        let (was, is) = (
            item(&shown, "chats", env.session),
            item(&now, "chats", env.session),
        );
        for field in ["archived", "folder_id", "pinned", "title"] {
            assert_eq!(is[field], was[field], "{kind}: {is}");
        }
        assert_eq!(now["order"], shown["order"], "{kind}");
        assert_eq!(now["folders"], shown["folders"], "{kind}");

        // The next occurrence finds a visible chat.
        env.advance(id, DAY).await;
        let before = env.latest().await;
        assert_eq!(env.pass().await, 1);
        assert_eq!(env.after(before).await[0].kind, kind);
        assert!(changes(&env, before).await.is_empty(), "{kind}");
    }

    let (scout, _) = add_bot(&env, "Scout").await;
    env.session = chat_in(&env, "Team", &[env.bot, scout], None).await;
    // A group's schedule is answered by the bot of the turn that made it.
    let turn = v1::Event {
        kind: "ai_started".to_owned(),
        bot_id: env.bot,
        session_id: env.session,
        ..v1::Event::default()
    };
    let turn = env.events.append(env.device, turn).await.expect("turn");
    env.add_from(Some(turn.cursor), "prompt", "Sum up", -1, "once", None)
        .await;
    archive(&env, "chat", env.session).await;
    brought_back(&env, "scheduled").await;
    assert_eq!(place(&env, env.session).await, (false, None));
    env.finish().await;
}

/// Below an archived folder, with or without a flag of its own, the chat
/// moves to the root. The folders stay archived with the chats left in them.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_leaves_an_archived_folder_alone() {
    let mut env = Env::start().await;
    let outer = folder_in(&env, "Old", None).await;
    let inner = folder_in(&env, "Reports", Some(outer)).await;
    let hidden = chat_in(&env, "Weekly", &[], Some(inner)).await;
    let flagged = chat_in(&env, "Monthly", &[], Some(inner)).await;
    let sibling = chat_in(&env, "Yearly", &[], Some(inner)).await;
    archive(&env, "chat", flagged).await;
    archive(&env, "folder", outer).await;
    let shown = tree(&env).await;

    env.session = hidden;
    env.add("reminder", "Send it", -1, "once", None).await;
    brought_back(&env, "reminder").await;
    assert_eq!(place(&env, hidden).await, (false, None));
    assert_eq!(place(&env, flagged).await, (true, Some(inner)));

    env.session = flagged;
    env.add("prompt", "Write it", -1, "once", None).await;
    brought_back(&env, "scheduled").await;
    assert_eq!(place(&env, flagged).await, (false, None));

    assert_eq!(place(&env, sibling).await, (false, Some(inner)));
    let now = tree(&env).await;
    assert_eq!(now["folders"], shown["folders"], "still archived");
    assert_eq!(item(&now, "folders", outer)["archived"], true);
    assert_eq!(now["order"], shown["order"]);
    env.finish().await;
}

/// A schedule runs in a hidden chat, also in an archived folder, without
/// bringing it back. Hidden and archived exclude each other, and shown again
/// the chat leaves the archived folder, or it would still be out of sight.
#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_in_a_hidden_chat_leaves_it_hidden_until_it_is_shown() {
    let mut env = Env::start().await;
    let folder = folder_in(&env, "Bots", None).await;
    env.session = chat_in(&env, "Watch", &[], Some(folder)).await;
    let chat = env.session;
    let marks = async || -> (bool, bool, Option<i64>) {
        let tree = tree(&env).await;
        let chat = item(&tree, "chats", chat);
        (
            chat["hidden"] == true,
            chat["archived"] == true,
            chat["folder_id"].as_i64(),
        )
    };
    let hide = |hidden: bool| json!({"op": "hide", "id": chat, "hidden": hidden});
    archive(&env, "chat", chat).await;
    change(&env, hide(true)).await;
    assert_eq!(marks().await, (true, false, Some(folder)));
    archive(&env, "folder", folder).await;

    env.add("prompt", "Check the build", -1, "once", None).await;
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    assert_eq!(kinds(&env.after(before).await)[0], "scheduled");
    assert!(changes(&env, before).await.is_empty());
    assert_eq!(marks().await, (true, false, Some(folder)));

    // The Inbox leaves that run out, but tells of a reminder, also with a
    // later quiet run in the same chat.
    let told = async || -> Vec<Value> {
        let bearer = format!("Authorization: Bearer {}", env.key);
        let response = request(env.addr(), "GET", "/api/inbox", &[&bearer]).await;
        assert_eq!(response.status, 200, "{response:?}");
        let mut feed: Value = serde_json::from_str(&response.body).expect("JSON");
        feed["items"].as_array_mut().expect("items").split_off(0)
    };
    assert!(told().await.is_empty());
    let (reminder, _) = env.add("reminder", "Stand up", -1, "once", None).await;
    env.waking(reminder, None).await;
    assert_eq!(env.pass().await, 1);
    env.add("prompt", "Check again", -1, "once", None).await;
    assert_eq!(env.pass().await, 1);
    let items = told().await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(
        (&items[0]["kind"], &items[0]["count"]),
        (&json!("scheduled"), &json!(1))
    );
    assert_eq!(marks().await, (true, false, Some(folder)));

    change(&env, hide(false)).await;
    assert_eq!(marks().await, (false, false, None));
    change(&env, hide(true)).await;
    archive(&env, "chat", chat).await;
    assert_eq!(marks().await, (false, true, None));
    env.finish().await;
}

/// A schedule that is not due, cancelled, waiting for a busy chat, without
/// a bot to answer it, or without its approving device brings nothing back.
/// Neither does one in a chat that only holds a channel's conversation,
/// which is in no list.
#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_that_does_not_run_leaves_the_chat_archived() {
    let mut env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let start = env.latest().await;
    let user = env.send("deploy the release");
    env.wait_for(start, "ai_started").await;
    archive(&env, "chat", env.session).await;
    let before = env.latest().await;

    let (waiting, _) = env.add("prompt", "Busy", -1, "once", None).await;
    env.add("reminder", "Not yet", 3600, "once", None).await;
    let (cancelled, _) = env.add("reminder", "Cancelled", -1, "daily", None).await;
    let cancel = json!({"session_id": env.session, "op": "cancel", "id": cancelled});
    assert_eq!(env.post("/api/schedules", &cancel).await.status, 200);
    assert_eq!(env.pass().await, 0);
    assert!(changes(&env, before).await.is_empty());
    assert_eq!(place(&env, env.session).await, (true, None));

    // Its turn is over, but the prompt's approving device is gone.
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.fakes.open_gate();
    assert_eq!(joined(user).await, Ok(()));
    Auth::new(env.pool.clone())
        .revoke(env.other)
        .await
        .expect("revoke sponsor");
    assert_eq!(env.due(waiting).await, None);
    env.other = env.device;
    assert_eq!(env.pass().await, 0);
    assert_eq!(place(&env, env.session).await, (true, None));

    // Approved without a turn, a group's prompt has no bot to answer it.
    let (scout, _) = add_bot(&env, "Scout").await;
    env.session = chat_in(&env, "Team", &[env.bot, scout], None).await;
    archive(&env, "chat", env.session).await;
    env.add("prompt", "Nobody", -1, "once", None).await;
    let before = env.latest().await;
    assert_eq!(env.pass().await, 0);
    assert!(changes(&env, before).await.is_empty());
    assert_eq!(place(&env, env.session).await, (true, None));

    env.session = chat_in(&env, "Channel", &[], None).await;
    sqlx::query("UPDATE croffle.sessions SET archived = true, channel_only = true WHERE id = $1")
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("make channel-only");
    env.add("reminder", "Standup", -1, "once", None).await;
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    assert_eq!(kinds(&env.after(before).await), ["reminder"]);
    assert!(changes(&env, before).await.is_empty());
    assert_eq!(place(&env, env.session).await, (true, None));
    env.finish().await;
}

/// Archiving the chat or its folder while a reminder is delivered ends as
/// the event log tells: hidden if the archive came last, else visible.
/// Cancelling meanwhile either stops the reminder, and the chat stays
/// archived, or comes too late.
#[tokio::test(flavor = "multi_thread")]
async fn archiving_or_cancelling_meanwhile_ends_in_one_order() {
    let mut env = Env::start().await;
    let channels = Channels::default();
    for round in 0..12 {
        let folder = folder_in(&env, &format!("Folder {round}"), None).await;
        env.session = chat_in(&env, "Race", &[], Some(folder)).await;
        env.add("reminder", "Now", -1, "once", None).await;
        let before = env.latest().await;
        let (kind, id) = if round % 2 == 0 {
            ("chat", env.session)
        } else {
            ("folder", folder)
        };
        let (passed, ()) = tokio::join!(
            schedule::pass(&env.chat, &channels),
            archive(&env, kind, id)
        );
        assert_eq!(passed, Ok(1));
        let reminded = env.after(before).await[0].cursor;
        let changed = changes(&env, before).await;
        let archived = changed
            .iter()
            .find(|(_, actor)| *actor == env.device)
            .expect("archive event")
            .0;
        let folders = tree(&env).await;
        let (flag, now_in) = place(&env, env.session).await;
        let hidden = flag
            || now_in.is_some_and(|id| item(&folders, "folders", id)["archived"] == json!(true));
        assert_eq!(hidden, archived > reminded, "round {round}: {changed:?}");
        assert_eq!(changed.len(), if hidden { 1 } else { 2 }, "round {round}");
    }

    for round in 0..12 {
        env.session = chat_in(&env, "Cancel", &[], None).await;
        archive(&env, "chat", env.session).await;
        let (id, _) = env.add("reminder", "Now", -1, "daily", None).await;
        let cancel = json!({"session_id": env.session, "op": "cancel", "id": id});
        let (passed, cancelled) = tokio::join!(
            schedule::pass(&env.chat, &channels),
            env.post("/api/schedules", &cancel)
        );
        assert_eq!(cancelled.status, 200, "{cancelled:?}");
        let archived = passed == Ok(0);
        assert!(archived || passed == Ok(1), "round {round}: {passed:?}");
        assert_eq!(place(&env, env.session).await, (archived, None));
        assert_eq!(env.due(id).await, None);
    }
    env.finish().await;
}
