//! `/slack` requests of an answer that name a channel: they run as in the app,
//! under the grants of the bot, while those without one stay with the place of
//! the question.

use super::super::history::{page, said};
use super::*;

const ELSEWHERE: &str = "C0TESTELSE";
const BLOCKED: &str = "C0TESTBLOCK";
const DIRECT: &str = "D0TESTDIRECT";
const ROOT: &str = "1699990000.000100";
const HISTORY: &str = "conversations.history";
const REPLIES: &str = "conversations.replies";

/// A Slack connection to all rooms but [`BLOCKED`], whose bot may read older
/// messages if `history`.
async fn connected(history: bool) -> Live {
    let mut live = Live::with(
        "Done.",
        "slack",
        json!({
            "receive_only": false, "reply": "thread", "typing": false, "app_tools": true,
            "platform_history": true,
        }),
    )
    .await;
    let grants = json!([{ "bot": live.c.config.owner, "history": history, "send": true }]);
    configure(&mut live, |config| {
        config.all_rooms = true;
        config.blocked_rooms = vec![BLOCKED.to_owned()];
        config.grants = serde_json::from_value(grants).expect("grants");
    })
    .await;
    for method in [HISTORY, REPLIES] {
        let mut old = said(ROOT, USER, "checkout is down");
        old["thread_ts"] = ROOT.into();
        live.recall(method, Duration::ZERO, page(&[old]));
    }
    live
}

/// The channels of the reads since the last look.
fn places(live: &Live) -> Vec<String> {
    let reads = live.reads().into_iter();
    reads
        .map(|(_, asked)| asked["channel"].as_str().expect("a channel").to_owned())
        .collect()
}

fn forbidden() -> Result<String, String> {
    Err("forbidden".to_owned())
}

#[tokio::test]
async fn a_named_channel_is_read_under_the_grant_and_without_the_limit() {
    let live = connected(true).await;
    // Reaches the same channel, so that only the default tells them apart.
    let config = json!({
        "name": "Second", "provider": "slack", "owner": live.c.config.owner, "enabled": true,
        "rooms": [ELSEWHERE], "users": [USER],
        "grants": [{ "bot": live.c.config.owner, "history": true }],
    });
    let secrets = Secrets {
        token: "xoxb-fake".to_owned(),
        app_token: "xapp-fake".to_owned(),
    };
    let config = serde_json::from_value(config).expect("config");
    let second = registry::insert(
        &live.db.pool,
        live.c.sponsor,
        config,
        secrets,
        "U0TESTSECOND",
    )
    .await
    .expect("add another connection");

    let history = format!(r#"/slack {{"op":"history","channel":"{ELSEWHERE}"}}"#);
    let thread = format!(r#"/slack {{"op":"thread","channel":"{ELSEWHERE}","thread":"{ROOT}"}}"#);
    let through = json!({ "op": "history", "channel": ELSEWHERE, "connection_id": second.id });
    let through = format!("/slack {through}");
    let named = [&history, &thread, &history, &history, &history, &through];
    live.look_up(&named.map(String::as_str));
    live.process(&live.state, &asked_as("1700000001.000100"))
        .await
        .expect("answer");
    let replies = live.replies();
    assert_eq!(replies.len(), named.len());
    for reply in &replies {
        let found: Value = serde_json::from_str(reply.as_ref().expect("messages")).expect("JSON");
        assert_eq!(texts(&found["messages"]), ["checkout is down"]);
    }
    assert_eq!(places(&live), [ELSEWHERE; 6]);
    let data = live.asked().remove(0);
    assert_eq!(data["connection_id"], live.c.id);
    assert_eq!(data["message"]["channel"], LIVE_ROOM);
    assert_eq!(data["message"]["id"], "1700000001.000100");

    // What names no channel stays here and is counted, whatever else is read.
    let here = r#"/slack {"op":"history"}"#;
    live.look_up(&[&history, here, here, here, here, here, &history]);
    live.process(&live.state, &asked_as("1700000002.000100"))
        .await
        .expect("answer");
    let replies = live.replies().split_off(named.len());
    let limited = Err("limited".to_owned());
    assert_eq!(replies.iter().position(|reply| *reply == limited), Some(5));
    assert_eq!(replies.iter().filter(|reply| reply.is_ok()).count(), 6);
    let mut expected = [LIVE_ROOM; 6];
    expected[0] = ELSEWHERE;
    expected[5] = ELSEWHERE;
    assert_eq!(places(&live), expected);
    live.db.drop().await;
}

#[tokio::test]
async fn a_named_channel_needs_the_grant_and_is_never_blocked_or_direct() {
    let live = connected(false).await;
    let read = |channel: &str| format!(r#"/slack {{"op":"history","channel":"{channel}"}}"#);
    let files = |op: &str, channel: &str| {
        let mut request = json!({ "op": op, "channel": channel, "message": ROOT });
        if op == "read_file" {
            request["payload"] = "F0FAKEFILE".into();
        }
        format!("/slack {request}")
    };
    live.look_up(&[&read(ELSEWHERE), &read(LIVE_ROOM)]);
    live.process(&live.state, &asked_as("1700000001.000100"))
        .await
        .expect("a refused read does not fail the answer");
    assert_eq!(live.replies(), vec![forbidden(); 2]);
    assert!(places(&live).is_empty());
    live.db.drop().await;

    let live = connected(true).await;
    let refused = [
        read(BLOCKED),
        read(DIRECT),
        files("attachments", BLOCKED),
        files("attachments", DIRECT),
        files("read_file", BLOCKED),
        files("read_file", DIRECT),
    ];
    live.look_up(&refused.each_ref().map(String::as_str));
    live.process(&live.state, &asked_as("1700000001.000100"))
        .await
        .expect("a refused read does not fail the answer");
    assert_eq!(live.replies(), vec![forbidden(); refused.len()]);
    assert!(places(&live).is_empty());
    live.db.drop().await;
}

/// Without a channel only the message being answered has readable files.
#[tokio::test]
async fn a_named_message_has_its_file_read_and_lists_and_the_api_run_as_in_the_app() {
    let mut live = connected(true).await;
    configure(&mut live, |config| {
        config.blocked_rooms.clear();
        config.rules.platform_history = false;
    })
    .await;
    let file = live.api.join("/upload/brief").expect("URL");
    let message = json!({ "ts": ROOT, "files": [{
        "id": "F0FAKEFILE", "name": "brief.txt", "size": 12, "url_private_download": file.as_str(),
    }] });
    live.recall(HISTORY, Duration::ZERO, page(&[message]));
    let read = json!({ "op": "read_file", "message": ROOT, "payload": "F0FAKEFILE" });
    let mut named = read.clone();
    named["channel"] = ELSEWHERE.into();
    let api = json!({ "op": "api", "payload": { "method": "auth.test", "body": {} } });
    let mut other = api.clone();
    other["connection_id"] = "0".repeat(32).into();
    let actions = [
        read,
        named,
        json!({ "op": "connections" }),
        json!({ "op": "permissions" }),
        api,
        other,
    ]
    .map(|request| format!("/slack {request}"));
    live.look_up(&actions.each_ref().map(String::as_str));
    live.process(&live.state, &asked_as("1700000001.000100"))
        .await
        .expect("answer");
    let replies = live.replies();
    assert_eq!(replies[0], forbidden());
    let answers: Vec<Value> = replies[1..5]
        .iter()
        .map(|reply| serde_json::from_str(reply.as_ref().expect("an answer")).expect("JSON"))
        .collect();
    assert_eq!(answers[0]["name"], "brief.txt");
    assert_eq!(answers[1]["connections"][0]["id"], live.c.id);
    assert_eq!(answers[2]["connections"][0]["connection_id"], live.c.id);
    assert_eq!(answers[3]["ok"], true);
    // It names another connection, so it does not go to this one.
    assert_eq!(replies[5], forbidden());
    live.db.drop().await;
}
