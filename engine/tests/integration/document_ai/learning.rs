//! Skill learning end to end with the fake vendor CLIs: enough successful
//! tool steps of a direct chat start one isolated run that sees step names
//! only, and what it proposes becomes a disabled draft; drafts nobody
//! touched change in place, any other skill keeps its text and gets a
//! separate draft, and failures are bounded.

use croffle_engine::documents::idle::learning;

use super::*;

/// The step count the tests ask for.
const STEPS: i64 = 3;

/// One pass without a quiet period; answers the finished reviews.
async fn learn(env: &Env) -> usize {
    learning::pass(&env.pool, &env.events, &env.ai, STEPS, Duration::ZERO)
        .await
        .expect("skill learning pass")
}

/// Turns skill learning on or off, as an engine start does.
async fn switch(env: &Env, on: bool) {
    learning::switch(&env.pool, on)
        .await
        .expect("switch skill learning");
}

/// Logs a finished turn of the default session that `cause` started, with
/// the tool `events` (kind and text); answers its `assistant` cursor.
async fn turn(env: &Env, cause: &str, request: &str, events: &[(&str, &str)]) -> i64 {
    let asked = env.log(env.device, cause, request).await;
    let named = if cause == "user" {
        String::new()
    } else {
        asked.to_string()
    };
    env.log(env.device, "ai_started", &named).await;
    for (kind, text) in events {
        env.log(env.device, kind, text).await;
    }
    env.log(env.device, "assistant", &format!("done: {request}"))
        .await
}

/// A turn of [`STEPS`] successful steps.
async fn work(env: &Env, request: &str) -> i64 {
    let step = [("ai_tool", "/shell tests"), ("result", "Command succeeded")];
    turn(env, "user", request, &step.repeat(3)).await
}

fn proposal(title: &str, content: &str, source: i64) -> Value {
    json!({
        "title": title,
        "summary": "When a release goes out",
        "content": content,
        "sources": [source],
    })
}

/// ID, version, title, and content of the bot's skills, oldest first.
async fn skills(env: &Env) -> Vec<(i64, i64, String, String)> {
    sqlx::query_as(
        "SELECT id, version, title, content FROM croffle.documents \
         WHERE metadata->>'kind' = 'skill' ORDER BY id",
    )
    .fetch_all(&env.pool)
    .await
    .expect("read skills")
}

/// Lets a deferred review run again now.
async fn skip_delay(env: &Env) {
    sqlx::query("UPDATE croffle.skill_reviews SET retry_at = now()")
        .execute(&env.pool)
        .await
        .expect("end the retry delay");
}

#[tokio::test(flavor = "multi_thread")]
async fn enough_tool_steps_draft_one_disabled_skill() {
    let env = Env::start("codex").await;
    // Chat from before skill learning was turned on is never sent.
    work(&env, "before-marker").await;
    assert_eq!(learn(&env).await, 0, "off");
    switch(&env, true).await;
    assert_eq!(learn(&env).await, 0);

    // Two steps succeed; a failed one and the bot's own notes do not count.
    let first = turn(
        &env,
        "user",
        "Ship the release",
        &[
            ("ai_tool", "/shell build"),
            ("result", "Command succeeded"),
            ("ai_tool", "/shell tests"),
            ("result", "Command failed"),
            ("ai_tool", "/doc search"),
            ("ai_tool", "/skill list"),
            ("result", "ok"),
            ("ai_tool", "/read /srv/path-marker.txt"),
            ("result", "output-marker"),
        ],
    )
    .await;
    assert_eq!(learn(&env).await, 0);
    assert!(env.reviews("codex").is_empty());

    // The approved command makes three.
    let second = turn(
        &env,
        "user",
        "Now tag it",
        &[
            ("approval_requested", "/run git tag command-marker"),
            ("approval_approved", "/run git tag command-marker"),
            ("result", "output-marker\n[exit status 0]"),
        ],
    )
    .await;
    let quiet = Duration::from_secs(3600);
    assert_eq!(
        learning::pass(&env.pool, &env.events, &env.ai, STEPS, quiet).await,
        Ok(0),
        "the chat is not quiet yet"
    );
    assert!(env.reviews("codex").is_empty());

    let content = "1. Build.\n2. Run the tests.\n3. Tag.";
    env.fakes
        .review(&proposal("Release", content, second).to_string());
    let before = env.latest().await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    let turns: Vec<Value> = reviews[0]
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value.get("source").is_some())
        .collect();
    assert_eq!(
        turns,
        [
            json!({
                "source": first,
                "request": "Ship the release",
                "steps": ["/shell build", "/shell tests failed", "/read"],
                "reply": "done: Ship the release",
            }),
            json!({
                "source": second,
                "request": "Now tag it",
                "steps": ["/run"],
                "reply": "done: Now tag it",
            }),
        ]
    );
    for private in [
        "before-marker",
        "path-marker",
        "command-marker",
        "output-marker",
    ] {
        assert!(!reviews[0].contains(private), "{private}: {}", reviews[0]);
    }

    let drafts = skills(&env).await;
    let [(id, 1, title, stored)] = drafts.as_slice() else {
        panic!("one new draft: {drafts:?}");
    };
    assert_eq!((title.as_str(), stored.as_str()), ("Release", content));
    assert_eq!(env.sources(*id).await, [second]);
    assert_eq!(
        changed(&env.after(before).await, env.bot),
        [id.to_string()],
        "one document event"
    );
    assert_eq!(env.count("croffle.skill_activations").await, 0);
    env.say(env.session, "anything new?").await;
    assert_eq!(
        env.prompt("codex"),
        "anything new?",
        "a draft is not listed for the bot"
    );

    // Reviewed turns are never sent again.
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}

/// A chat made after the opt-in, whose first turn ends before any pass saw
/// the chat, is reviewed from that turn on; turning skill learning off
/// forgets what was counted and what is said meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn turns_count_from_the_opt_in_on_and_only_while_it_lasts() {
    let env = Env::start("codex").await;
    work(&env, "before-marker").await;
    switch(&env, true).await;
    assert_eq!(learn(&env).await, 0);
    let (bravo, session) = env.bot("Bravo", "codex").await;
    let step = [("ai_tool", "/shell tests"), ("result", "Command succeeded")];
    let mut log = vec![("user", "first-turn-marker"), ("ai_started", "")];
    log.extend(step.repeat(3));
    log.push(("assistant", "done"));
    for (kind, text) in log {
        let event = v1::Event {
            kind: kind.to_owned(),
            bot_id: bravo,
            session_id: session,
            text: text.to_owned(),
            ..v1::Event::default()
        };
        env.events
            .append(env.device, event)
            .await
            .expect("append event");
    }
    // Another start with it on keeps the position.
    switch(&env, true).await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("first-turn-marker"), "{}", reviews[0]);
    assert!(!reviews[0].contains("before-marker"), "{}", reviews[0]);

    // Two steps are counted, then it is turned off and on again.
    turn(&env, "user", "counted-marker", &step.repeat(2)).await;
    assert_eq!(learn(&env).await, 0);
    switch(&env, false).await;
    work(&env, "off-marker").await;
    assert_eq!(learn(&env).await, 0);
    switch(&env, true).await;
    turn(&env, "user", "on-marker", &step.repeat(2)).await;
    assert_eq!(learn(&env).await, 0, "earlier steps do not count");
    turn(&env, "user", "last-marker", &step).await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 2, "{reviews:?}");
    for sent in ["on-marker", "last-marker"] {
        assert!(reviews[1].contains(sent), "{sent}: {}", reviews[1]);
    }
    for left in ["before-marker", "counted-marker", "off-marker"] {
        assert!(!reviews[1].contains(left), "{left}: {}", reviews[1]);
    }
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_untouched_drafts_change_in_place() {
    let env = Env::start("codex").await;
    switch(&env, true).await;
    let source = work(&env, "Release it").await;
    env.fakes
        .review(&proposal("Release", "first text", source).to_string());
    assert_eq!(learn(&env).await, 1);
    let id = skills(&env).await[0].0;

    // The engine's own draft takes the new text.
    let source = work(&env, "Release again").await;
    let mut improved = proposal("Release", "second text", source);
    improved["improves"] = json!(id);
    env.fakes.review(&improved.to_string());
    assert_eq!(learn(&env).await, 1);
    let own = (id, 2, "Release".to_owned(), "second text".to_owned());
    assert_eq!(skills(&env).await, std::slice::from_ref(&own));

    // Once enabled, its text stays and the change is a separate draft.
    enable(&env, "codex", id, 2).await;
    let source = work(&env, "Release once more").await;
    improved = proposal("Release", "third text", source);
    improved["improves"] = json!(id);
    env.fakes.review(&improved.to_string());
    assert_eq!(learn(&env).await, 1);
    let stored = skills(&env).await;
    let update = stored.last().expect("a second skill").0;
    let title = "Release (proposed update)".to_owned();
    assert_eq!(
        stored,
        [
            own.clone(),
            (update, 1, title.clone(), "third text".to_owned())
        ]
    );
    let draft = env.api(env.bot, json!({"op": "read", "id": update})).await;
    assert_eq!(draft["links"], json!([id]));
    let active: Vec<(i64, i64)> =
        sqlx::query_as("SELECT document_id, version FROM croffle.skill_activations")
            .fetch_all(&env.pool)
            .await
            .expect("read activations");
    assert_eq!(active, [(id, 2)], "the enabled version is still enabled");

    // A draft the user edited is the user's: it is not overwritten.
    env.api(
        env.bot,
        json!({"op": "edit", "id": update, "version": 1, "content": "the user's text"}),
    )
    .await;
    let source = work(&env, "Release a last time").await;
    improved = proposal("Release", "fourth text", source);
    improved["improves"] = json!(id);
    env.fakes.review(&improved.to_string());
    assert_eq!(learn(&env).await, 1);
    assert_eq!(
        skills(&env).await,
        [own, (update, 2, title, "the user's text".to_owned())]
    );
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_users_own_direct_work_is_reviewed() {
    let env = Env::start("codex").await;
    switch(&env, true).await;
    let step = [("ai_tool", "/shell tests"), ("result", "Command succeeded")].repeat(3);
    // Started by a schedule, not by a message.
    turn(&env, "scheduled", "scheduled-marker", &step).await;
    // Its reply may repeat what others wrote in a channel.
    let mut channel = step.clone();
    channel.push(("ai_tool", "/recent slack"));
    turn(&env, "user", "channel-marker", &channel).await;
    assert_eq!(learn(&env).await, 0);

    // Neither goes along when the chat is due.
    work(&env, "direct-marker").await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("direct-marker"), "{}", reviews[0]);
    for left in ["scheduled-marker", "channel-marker"] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }
    assert!(skills(&env).await.is_empty(), "NO_CHANGE writes nothing");

    // A chat that had notes of its own is left out from then on, also with
    // steps already counted.
    work(&env, "notes-marker").await;
    let quiet = Duration::from_secs(3600);
    assert_eq!(
        learning::pass(&env.pool, &env.events, &env.ai, STEPS, quiet).await,
        Ok(0)
    );
    sqlx::query("UPDATE croffle.sessions SET notes_version = 2 WHERE id = $1")
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("mark the chat");
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_review_is_retried_later_and_then_dropped() {
    let env = Env::start("codex").await;
    switch(&env, true).await;
    let source = work(&env, "Release it").await;
    // A turn the review did not send.
    env.fakes
        .review(&proposal("Release", "text", source + 1000).to_string());
    for attempt in 1..=3 {
        assert_eq!(learn(&env).await, usize::from(attempt == 3));
        assert_eq!(env.reviews("codex").len(), attempt);
        // Not again before the delay has passed, or once dropped.
        assert_eq!(learn(&env).await, 0);
        assert_eq!(env.reviews("codex").len(), attempt);
        if attempt < 3 {
            skip_delay(&env).await;
        }
    }
    assert!(skills(&env).await.is_empty());

    // Attempts cut off by restarts count too: the batch is dropped without
    // another run.
    let source = work(&env, "Release again").await;
    env.fakes
        .review(&proposal("Release", "text", source).to_string());
    sqlx::query("UPDATE croffle.skill_reviews SET attempts = 3")
        .execute(&env.pool)
        .await
        .expect("record the attempts");
    assert_eq!(learn(&env).await, 1);
    assert_eq!(env.reviews("codex").len(), 3);
    assert!(skills(&env).await.is_empty());

    // Later work is reviewed as usual.
    let source = work(&env, "Release once more").await;
    env.fakes
        .review(&proposal("Release", "text", source).to_string());
    assert_eq!(learn(&env).await, 1);
    assert_eq!(skills(&env).await.len(), 1);
    env.finish().await;
}
