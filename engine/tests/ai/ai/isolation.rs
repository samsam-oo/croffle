//! Independent chats of the same bot and AI account must never resume one
//! another, including after a runtime restart or a lost provider session.

use croffle_engine::ai::Ai;
use croffle_engine::chat::Chat;
use croffle_engine::nodes::Hub;
use serde_json::{Value, json};

use super::{Env, IDLE, MAX, last_line};
use crate::fakes::{CLAUDE_ALPHA, CLAUDE_BRAVO, CODEX_ALPHA, CODEX_BRAVO, TOKEN_A};

async fn ask(env: &Env, provider: &str, session: i64, text: &str) -> String {
    env.say_in(session, text)
        .await
        .assert_reply(if provider == "codex" {
            "Hello from alpha\n\nBye."
        } else {
            "Hello from alpha"
        });
    let request: Value = serde_json::from_str(&env.fakes.record(&format!("turn-{provider}-alpha")))
        .expect("CLI request");
    if provider == "codex" {
        request["params"]["input"][0]["text"].as_str()
    } else {
        request["message"]["content"].as_str()
    }
    .expect("prompt text")
    .to_owned()
}

async fn independent_chats(provider: &str, first_remote: &str, second_remote: &str) {
    let mut env = Env::start().await;
    let (account, _) = env.signed_in(provider, "Shared account", TOKEN_A).await;
    env.choose(env.bot, &[(provider, account, "")]).await;
    // Disable intentional recall and speculative work: this test isolates
    // stored provider sessions and local recovery, not cross-chat retrieval.
    env.post(
        "/api/chat/context/settings",
        &json!({"session_id":env.session,"auto_compact":false,"keep_warm":false,"recall":false}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
    let created = env
        .post(
            "/api/chat/tree",
            &json!({"op":"chat","bot_id":env.bot,"members":[],"title":"Independent chat","folder_id":null}),
        )
        .await;
    assert_eq!(created.status, 200, "{created:?}");
    let second = serde_json::from_str::<Value>(&created.body).expect("chat JSON")["id"]
        .as_i64()
        .expect("second chat ID");
    let first = env.session;
    let first_detail = "첫 번째 독립 대화 전용: 종이학 접는 순서";
    let second_detail = "두 번째 독립 대화 전용: 달맞이 화분 물주기";

    // The fakes normally reuse one fixture UUID per account. Give each new
    // chat a distinct UUID so resuming the wrong chat cannot pass unnoticed.
    env.fakes.session(provider, TOKEN_A, first_remote);
    let text = ask(&env, provider, first, first_detail).await;
    assert!(text.ends_with(first_detail) && !text.contains(second_detail));
    env.fakes.session(provider, TOKEN_A, second_remote);
    let text = ask(&env, provider, second, second_detail).await;
    assert!(text.ends_with(second_detail) && !text.contains(first_detail));
    assert_eq!(
        env.fakes.lines(&format!("threads-{provider}")),
        [
            format!("alpha start {first_remote} -"),
            format!("alpha start {second_remote} -"),
        ]
    );
    assert_eq!(
        env.remotes().await,
        [
            (first, account, first_remote.to_owned()),
            (second, account, second_remote.to_owned()),
        ]
    );

    // Recreate the runtime with the same profiles and database, but no
    // process-local session, catalog or warm cache surviving the restart.
    env.ai = Ai::new(env.fakes.home())
        .with_bins(env.fakes.codex(), env.fakes.claude())
        .with_limits(IDLE, MAX);
    env.chat = Chat::new(
        env.pool.clone(),
        env.events.clone(),
        env.ai.clone(),
        Hub::default(),
    );
    for (session, remote, current, other_detail) in [
        (first, first_remote, "첫 대화를 이어서", second_detail),
        (second, second_remote, "둘째 대화를 이어서", first_detail),
        (
            first,
            first_remote,
            "첫 대화로 다시 돌아와서",
            second_detail,
        ),
    ] {
        let text = ask(&env, provider, session, current).await;
        assert_eq!(
            last_line(&env, &format!("threads-{provider}")),
            format!("alpha resume {remote} -")
        );
        assert!(text.ends_with(current) && !text.contains(other_detail));
        assert!(!text.contains("<croffle-continuation>"));
    }

    // Losing one provider session recovers only that chat's exchanges and
    // replaces only its persisted remote. The other chat still resumes its
    // own untouched session afterwards.
    let recovered_remote = "34b75b4d-0000-4000-8000-0000000000c3";
    env.fakes.session(provider, TOKEN_A, recovered_remote);
    env.fakes.plan(provider, TOKEN_A, "lost");
    let text = ask(&env, provider, first, "첫 대화만 복구해 줘").await;
    assert!(text.contains("<croffle-continuation>"));
    assert!(text.contains(first_detail) && !text.contains(second_detail));
    let threads = env.fakes.lines(&format!("threads-{provider}"));
    assert_eq!(
        &threads[threads.len() - 2..],
        [
            format!("alpha lost {first_remote}"),
            format!("alpha start {recovered_remote} -"),
        ]
    );
    assert_eq!(
        env.remotes().await,
        [
            (first, account, recovered_remote.to_owned()),
            (second, account, second_remote.to_owned()),
        ]
    );
    env.fakes.plan(provider, TOKEN_A, "reply");
    let text = ask(&env, provider, second, "둘째 대화는 그대로 이어서").await;
    assert_eq!(
        last_line(&env, &format!("threads-{provider}")),
        format!("alpha resume {second_remote} -")
    );
    assert!(!text.contains(first_detail) && !text.contains("<croffle-continuation>"));
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn independent_same_bot_codex_chats_resume_and_recover_only_their_own_session() {
    independent_chats("codex", CODEX_ALPHA, CODEX_BRAVO).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn independent_same_bot_claude_chats_resume_and_recover_only_their_own_session() {
    independent_chats("claude", CLAUDE_ALPHA, CLAUDE_BRAVO).await;
}
