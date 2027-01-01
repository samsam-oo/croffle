//! Late form answers resolve only submitted prose at delivery, without replay.

use super::*;

async fn late(provider: &str) {
    let env = env_on(provider).await;
    let (other, source) = env.bot("Late mention identity sentinel").await;
    let (inert_bot, inert) = env.bot("Inert default identity").await;
    for (bot, session, text) in [
        (other, source, "Late source excerpt sentinel <injected>"),
        (inert_bot, inert, "Model supplied source must stay absent"),
    ] {
        env.events
            .append(
                env.device,
                v1::Event {
                    kind: "user".to_owned(),
                    bot_id: bot,
                    session_id: session,
                    text: text.to_owned(),
                    ..v1::Event::default()
                },
            )
            .await
            .expect("source event");
    }
    let token = format!("#[{source}:Selected snapshot]");
    let unchosen = format!("#[{inert}:Model supplied snapshot]");
    let prompt = json!({ "title": unchosen, "questions": [
        { "id": "text", "type": "text", "title": "Details" },
        { "id": "default", "type": "textarea", "title": "Default", "default": unchosen },
        { "id": "place", "type": "location", "title": "Place" },
        { "id": "choice", "type": "single_select", "title": "Other", "allow_other": true,
          "options": [{ "id": "a", "label": unchosen }, { "id": "b", "label": "B" }] },
        { "id": "file", "type": "file", "title": "File" }
    ] });
    env.fakes.plan(provider, TOKEN_A, "tools");
    env.fakes.actions(&[format!("/ask {prompt}")]);
    let before = env.events.latest().await.expect("cursor");
    let task = env.spawn("Continue only when I answer the card");
    let card = card(&env, env.session, before).await;
    sqlx::query(
        "UPDATE croffle.asking SET created_at = now() - interval '2 days' WHERE request_id = $1",
    )
    .bind(card["request_id"].as_str())
    .execute(&env.pool)
    .await
    .expect("release turn");
    done(task).await.expect("pending turn ended");
    let answers = json!({
        "text": { "state": "answered", "value": format!("먼저@#{other} {token}") },
        "default": { "state": "answered", "value": unchosen },
        "place": { "state": "answered", "value": format!("near {token}") },
        "choice": { "state": "answered", "other": format!("consider {token}") },
        "file": { "state": "answered", "value": { "name": "notes.txt", "content": unchosen } }
    });
    take(
        &env,
        &json!({ "request_id": card["request_id"], "status": "answered", "answers": answers }),
    )
    .await;
    sqlx::query("UPDATE croffle.sessions SET title = 'Renamed at delivery' WHERE id = $1")
        .bind(source)
        .execute(&env.pool)
        .await
        .expect("rename after answer");
    chat::recover(&env.pool)
        .await
        .expect("recover before delivery");
    env.fakes.plan(provider, TOKEN_A, "reply");
    let before = env.events.latest().await.expect("resolution");
    assert_eq!(
        chat::schedule::pass(&env.chat, &Channels::default()).await,
        Ok(1)
    );
    let (_, input) = super::photos::input(&env, provider);
    let result = input
        .lines()
        .find_map(|line| {
            serde_json::from_str::<Value>(line)
                .ok()
                .filter(|value| value["request_id"] == card["request_id"])
        })
        .expect("continuation result");
    assert_eq!(result["answers"], answers);
    let references = result["references"].as_str().expect("late references");
    assert!(references.contains("Late mention identity sentinel"));
    assert!(references.contains("Late source excerpt sentinel"));
    assert!(references.contains("Renamed at delivery"));
    assert!(references.contains("BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"));
    assert!(!references.contains("Model supplied source must stay absent"));
    assert!(!references.contains("<injected>"));
    let continuation = Turn::after(&env.events, before, env.session).await;
    assert_eq!(continuation.texts("ai_started").len(), 1);
    assert!(continuation.texts("user").is_empty());
    assert!(continuation.texts("ask_requested").is_empty());
    assert!(continuation.texts("ai_tool").is_empty());
    let summary: String = sqlx::query_scalar(
        "SELECT text FROM croffle.events WHERE kind = 'ask_resolved' AND strpos(text, $1) > 0",
    )
    .bind(card["request_id"].as_str())
    .fetch_one(&env.pool)
    .await
    .expect("resolution");
    assert!(!summary.contains("Renamed at delivery"));
    assert!(!summary.contains("Late source excerpt sentinel"));
    assert_eq!(
        chat::schedule::pass(&env.chat, &Channels::default()).await,
        Ok(0)
    );
    env.finish(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_late_form_mentions_are_resolved_once_as_private_data() {
    late("codex").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_late_form_mentions_are_resolved_once_as_private_data() {
    late("claude").await;
}
