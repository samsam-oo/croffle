//! Bot work in hidden chats (docs/adr/0360), end to end like the delegation
//! tests: one hidden chat for each two bots instead of the target's primary
//! one, out of the Inbox but for its failures, until the user writes there.
//! Without a choice of the bot, work of a hidden chat is hidden too, and any
//! other follows the user's default. Nested in `handoffs.rs` for its helpers.

use croffle_engine::config::ApprovalMode;
use serde_json::{Value, json};

use super::super::{Env, joined};
use super::delegation::{asked, pass, receipt, replies, texts, works};
use super::{SCOUT_BRIEF, SCRIBE_BRIEF, SOURCE, answers_of, bots, crew, ok_json, send_in};
use crate::fakes::{TOKEN_A, TOKEN_B};
use crate::support::request;

/// A `delegate` to `target`, with `hidden` if it says so.
fn delegate(target: i64, brief: &str, hidden: Option<bool>) -> String {
    let mut request = json!({"op": "delegate", "jobs": [{"target": target, "text": brief}]});
    if let Some(hidden) = hidden {
        request["hidden"] = hidden.into();
    }
    bots(&request)
}

/// The chat of the only job of handoff `id`.
async fn chat_of(env: &Env, id: i64) -> i64 {
    sqlx::query_scalar("SELECT session_id FROM croffle.handoff_jobs WHERE handoff_id = $1")
        .bind(id)
        .fetch_one(&env.pool)
        .await
        .expect("read job")
}

/// What `route` answers the first device.
async fn read(env: &Env, route: &str) -> Value {
    let bearer = format!("Authorization: Bearer {}", env.key);
    let response = request(env.addr(), "GET", route, &[&bearer]).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON")
}

/// Title and `hidden` of `chat` in the chat list.
async fn listed(env: &Env, chat: i64) -> (String, bool) {
    let tree = read(env, "/api/chat/tree").await;
    let chats = tree["chats"].as_array().expect("chats");
    let chat = chats.iter().find(|item| item["id"] == chat).expect("chat");
    (
        chat["title"].as_str().expect("title").to_owned(),
        chat["hidden"].as_bool().expect("hidden"),
    )
}

/// Kind and `pending` of what the Inbox has of `chat`.
async fn inbox(env: &Env, chat: i64) -> Vec<(String, bool)> {
    let feed = read(env, "/api/inbox").await;
    feed["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["session"] == json!(chat.to_string()))
        .map(|item| {
            let kind = item["kind"].as_str().expect("kind").to_owned();
            (kind, item["pending"] == json!(true))
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_work_shares_one_chat_and_only_its_failure_reaches_the_user() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, primary), _) = crew(&env).await;
    let work = [delegate(scout, SCOUT_BRIEF, Some(true))];
    let handoff = receipt(&asked(&env, &work).await[0]);
    let chat = chat_of(&env, handoff).await;
    assert_ne!(chat, primary);
    assert_eq!(listed(&env, chat).await, (format!("Bot · {SOURCE}"), true));
    let reread = bots(&json!({"op":"read","id":handoff,"target":scout,"kind":"brief"}));
    let answers = works(&env, TOKEN_B, std::slice::from_ref(&reread)).await;
    assert_eq!(ok_json(&answers[0])["text"], SCOUT_BRIEF);
    env.fakes.plan("codex", TOKEN_B, "tools");
    env.fakes.actions(&[reread]);
    assert_eq!(
        joined(send_in(&env, primary, "Read that brief.")).await,
        Ok(())
    );
    assert_eq!(answers_of(&env, "bravo"), [(false, "invalid".to_owned())]);
    assert_eq!(texts(&env, chat, "assignment").await.len(), 1);
    assert!(texts(&env, primary, "assignment").await.is_empty());
    assert!(inbox(&env, chat).await.is_empty());
    replies(&env, TOKEN_A).await;
    assert_eq!(texts(&env, env.session, "report").await.len(), 1);

    // The next one goes on there. Nobody looks, so its failure is told.
    assert_eq!(
        chat_of(&env, receipt(&asked(&env, &work).await[0])).await,
        chat
    );
    env.fakes.plan("codex", TOKEN_B, "broken");
    assert_eq!(pass(&env).await, 1);
    assert_eq!(inbox(&env, chat).await, [("failure".to_owned(), true)]);
    replies(&env, TOKEN_A).await;

    // Whoever writes there wants to see it: listed again, also for more work.
    env.fakes.plan("codex", TOKEN_B, "reply");
    assert_eq!(joined(send_in(&env, chat, "What happened?")).await, Ok(()));
    assert!(!listed(&env, chat).await.1);
    assert_eq!(inbox(&env, chat).await[0].0, "reply");
    assert_eq!(
        chat_of(&env, receipt(&asked(&env, &work).await[0])).await,
        chat
    );
    assert!(!listed(&env, chat).await.1);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn work_is_hidden_by_default_only_where_the_user_or_its_chat_is() {
    let env = Env::start_in(ApprovalMode::Auto).await;
    let ((scout, scout_primary), (scribe, scribe_primary)) = crew(&env).await;
    let plain = [delegate(scout, SCOUT_BRIEF, None)];
    assert_eq!(
        chat_of(&env, receipt(&asked(&env, &plain).await[0])).await,
        scout_primary
    );
    replies(&env, TOKEN_B).await;
    replies(&env, TOKEN_A).await;

    // What a hidden chat hands on stays out of sight too.
    let hidden = [delegate(scout, SCOUT_BRIEF, Some(true))];
    receipt(&asked(&env, &hidden).await[0]);
    let part = [delegate(scribe, SCRIBE_BRIEF, None)];
    let chat = chat_of(&env, receipt(&works(&env, TOKEN_B, &part).await[0])).await;
    assert_ne!(chat, scribe_primary);
    assert!(listed(&env, chat).await.1);

    // Only the user sets the default, and a bot may still show its work.
    let route = "/api/chat/hidden";
    assert_eq!(read(&env, route).await, json!({"by_default": false}));
    env.post(route, &json!({"by_default": true}))
        .await
        .assert_json(200, r#"{"by_default":true}"#);
    env.post(route, &json!({"by_default": "yes"}))
        .await
        .assert_json(400, r#"{"error":"invalid"}"#);
    assert_eq!(read(&env, route).await, json!({"by_default": true}));
    let answers = asked(
        &env,
        &[
            delegate(scribe, SCRIBE_BRIEF, None),
            delegate(scribe, SCRIBE_BRIEF, Some(false)),
        ],
    )
    .await;
    let chat = chat_of(&env, receipt(&answers[0])).await;
    assert!(listed(&env, chat).await.1);
    assert_eq!(chat_of(&env, receipt(&answers[1])).await, scribe_primary);
    env.finish().await;
}
