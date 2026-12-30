//! The names of a bot's services in its chat turns end to end: each new
//! provider session, of direct and group chats and of a turn another bot
//! started, and each resumed one after a change, gets the names of the MCP
//! servers and connected apps assigned to the answering bot at that moment,
//! without the servers of
//! a node it may not use, and nothing else about them. No server is
//! contacted, and the idle review gets none.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use croffle_engine::auth::{Auth, Kind};
use croffle_engine::channels::Channels;
use croffle_engine::chat::schedule;
use croffle_engine::documents::idle;
use serde_json::{Value, json};

use super::{Env, ending, replayed};
use crate::fakes::TOKEN_A;
use crate::support::mcp::{add, add_on, assign, id_of};

/// The names `prompt` lists, null for a notice that none are listed; `None`
/// without a block.
fn named(prompt: &str) -> Option<Value> {
    let (_, rest) = prompt.split_once("<croffle-services>\n")?;
    let (block, _) = rest
        .split_once("\n</croffle-services>\n\n")
        .expect("closed block");
    assert!(!block.contains('<'), "escaped: {block}");
    let line = block.rsplit('\n').next().expect("names line");
    Some(if line.starts_with('[') {
        serde_json::from_str(line).expect("names JSON")
    } else {
        Value::Null
    })
}

/// Sends `text` to `session`; answers what the CLI got.
async fn said(env: &Env, provider: &str, session: i64, text: &str) -> String {
    assert_eq!(ending(&env.say(session, text).await), "assistant");
    let prompt = env.prompt(provider);
    assert!(prompt.ends_with(text), "{prompt}");
    prompt
}

/// Applies `change` to the MCP registry; answers the registry.
async fn change(env: &Env, change: &Value) -> Value {
    let response = env.post("/api/mcp", change).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("JSON registry")
}

/// Adds a connected account of `app`, the `nth`, for `bot`.
async fn connect(env: &Env, nth: u8, app: &str, status: &str, bot: i64) {
    sqlx::query(
        "INSERT INTO croffle.integration_accounts \
             (id, profile_id, app, label, identity, status, bot_ids, generation, connection_id) \
         VALUES ('app_' || $1::text, $2, $3, 'Label-7c1e ' || $1, 'dana@home.example', $4, $5, $6, $1)",
    )
    .bind(format!("{nth:032x}"))
    .bind("a".repeat(32))
    .bind(app)
    .bind(status)
    .bind([bot])
    .bind(format!("{nth:064x}"))
    .execute(&env.pool)
    .await
    .expect("add account");
}

async fn service_names_follow_the_answering_bot(provider: &str) {
    let env = Env::start(provider).await;
    let (bravo, bravo_session) = env.bot("Bravo", provider).await;
    assert_eq!(said(&env, provider, env.session, "before").await, "before");

    for (name, bots) in [
        ("Issue  <Tracker>", json!([env.bot])),
        ("dana@work.example", json!([env.bot])),
        ("mcp.example.com", json!([env.bot])),
        ("192.0.2.10", json!([env.bot])),
        ("Bravo desk", json!([bravo])),
        ("Nobody's", json!([])),
        ("gmail", Value::Null),
    ] {
        change(&env, &add(name, "https://mcp.example.com/mcp-9d2f", bots)).await;
    }
    sqlx::query(
        "INSERT INTO croffle.integration_profiles (id, name, provider, generation, user_id) \
         VALUES ($1, 'Profile-4b8a', 'composio', $2, 'user-3e5d')",
    )
    .bind("a".repeat(32))
    .bind("b".repeat(64))
    .execute(&env.pool)
    .await
    .expect("add profile");
    connect(&env, 1, "gmail", "connected", env.bot).await;
    connect(&env, 2, "googlecalendar", "reconnect", env.bot).await;
    connect(&env, 3, "googlecalendar", "connected", env.bot).await;
    connect(&env, 4, "notion", "connected", bravo).await;

    // A resumed session, and one that starts over.
    let own = json!(["Issue <Tracker>", "gmail", "Google Calendar"]);
    for (plan, text) in [("reply", "what is new?"), ("lost", "start over")] {
        env.fakes.plan(provider, TOKEN_A, plan);
        env.forget_runs(provider);
        let prompt = said(&env, provider, env.session, text).await;
        assert_eq!(named(&prompt), Some(own.clone()), "{prompt}");
        if plan == "lost" {
            let tail = replayed(&prompt, text, &["before", "what is new?"]);
            assert!(
                !tail.contains("Tracker"),
                "service names are live context only: {tail}"
            );
        }
        for hidden in [
            "example",
            "192.0.2.10",
            "mcp-9d2f",
            "Label-7c1e",
            "Profile-4b8a",
            "user-3e5d",
            "app_",
        ] {
            assert!(!prompt.contains(hidden), "{hidden}: {prompt}");
        }
        let argv = env.fakes.record(&format!("argv-{provider}-alpha"));
        assert!(!argv.contains("Issue "), "{argv}");
    }
    env.fakes.plan(provider, TOKEN_A, "reply");
    let prompt = said(&env, provider, env.session, "same as before").await;
    assert_eq!(prompt, "same as before", "the session has them already");

    // Another bot has its own, also as a member of the first one's group.
    let others = json!(["Bravo desk", "gmail", "Notion"]);
    let prompt = said(&env, provider, bravo_session, "hi bravo").await;
    assert_eq!(named(&prompt), Some(others.clone()), "{prompt}");
    let room: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members, title) \
         VALUES ($1, false, $2, 'Room') RETURNING id",
    )
    .bind(env.bot)
    .bind([env.bot, bravo])
    .fetch_one(&env.pool)
    .await
    .expect("add group chat");
    let prompt = said(&env, provider, room, "@Bravo and here?").await;
    assert!(prompt.starts_with("<croffle-group>\n"), "{prompt}");
    assert_eq!(named(&prompt), Some(others), "{prompt}");

    // A withdrawn assignment is gone from the very next turn, here one
    // another bot started: it has the names of the bot that runs it.
    let registry = change(
        &env,
        &add("Docs", "https://mcp.example.com/docs", json!([])),
    )
    .await;
    change(
        &env,
        &assign(&id_of(&registry, "Issue  <Tracker>"), json!([bravo])),
    )
    .await;
    env.fakes.plan(provider, TOKEN_A, "tools");
    let send = json!({"op": "send", "target": env.bot, "text": "Brief-6a0c"});
    env.fakes.actions(&[format!("/bots {send}")]);
    env.say(bravo_session, "ask croffle").await;
    let answers = env.answers(provider);
    assert!(answers[0].0, "{answers:?}");
    env.fakes.plan(provider, TOKEN_A, "reply");
    assert_eq!(schedule::pass(&env.chat, &Channels::default()).await, Ok(1));
    let prompt = env.prompt(provider);
    assert!(prompt.contains("Brief-6a0c"), "{prompt}");
    assert_eq!(
        named(&prompt),
        Some(json!(["gmail", "Google Calendar"])),
        "{prompt}"
    );
    let prompt = said(&env, provider, env.session, "and now?").await;
    assert_eq!(prompt, "and now?");

    // The isolated idle review gets none.
    idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO)
        .await
        .expect("idle review");
    let reviews = env.reviews(provider);
    assert!(!reviews.is_empty());
    assert!(
        reviews.iter().all(|review| named(review).is_none()),
        "{reviews:?}"
    );

    // A server on a node is named only while the node is for the bot too.
    let auth = Auth::new(env.pool.clone());
    let token = auth.issue(Kind::Node).await.expect("issue a token");
    let node = auth
        .redeem(&token, Kind::Node, IpAddr::from(Ipv4Addr::LOCALHOST))
        .await
        .expect("pair a node")
        .id;
    let own = json!(["gmail", "Google Calendar"]);
    let more = json!(["gmail", "Desk files", "Google Calendar"]);
    for (bots, names) in [(json!([env.bot]), more), (json!([bravo]), own)] {
        let grant = json!({ "scopes": 16, "bot_ids": bots });
        let response = env.post(&format!("/api/nodes/{node}/scopes"), &grant).await;
        assert_eq!(response.status, 200, "{response:?}");
        if names[1] == "Desk files" {
            let server = add_on(node, "Desk files", "stdio://files", Value::Null);
            change(&env, &server).await;
        }
        let prompt = said(&env, provider, env.session, "and on the node?").await;
        assert_eq!(named(&prompt), Some(names), "{prompt}");
    }

    // A registry that cannot be read costs the hint, not the reply, and only
    // the next message says so.
    sqlx::query("UPDATE croffle.settings SET value = '{\"servers\": 1}' WHERE key = 'mcp'")
        .execute(&env.pool)
        .await
        .expect("damage the registry");
    let prompt = said(&env, provider, env.session, "still there?").await;
    assert_eq!(named(&prompt), Some(Value::Null), "{prompt}");
    assert_eq!(said(&env, provider, env.session, "bye").await, "bye");
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn service_names_reach_every_codex_session() {
    service_names_follow_the_answering_bot("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn service_names_reach_every_claude_session() {
    service_names_follow_the_answering_bot("claude").await;
}
