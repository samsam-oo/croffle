//! Dream reviews several chats together, once per bot and UTC day. Only
//! cited work reaches MEMORY; ideas are temporary and for paired devices.

use super::*;
use crate::support::request;

const DREAMS: &str = "/api/ai/dreams";
const FIRST: &str = "Use a checklist for Harbor releases.";
const SECOND: &str = "Use a checklist for Lighthouse releases.";
const PATTERN: &str = "Releases use a checklist.";
const IDEA: &str = "A shared release template could help.";

async fn configure(env: &Env, memory: bool, dream: bool) {
    env.post(
        "/api/ai/learning",
        &json!({"bot_id": env.bot, "learning": {
            "memory": memory, "dream": dream, "dream_hour": 0,
            "skills": true, "skill_steps": 10, "auto_enable": true,
        }}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
}

async fn ideas(env: &Env) -> Value {
    let auth = format!("Authorization: Bearer {}", env.key);
    let response = request(env.addr(), "GET", DREAMS, &[&auth]).await;
    assert_eq!(response.status, 200, "{response:?}");
    serde_json::from_str(&response.body).expect("ideas")
}

async fn chat(env: &Env, channel: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
         VALUES ($1, false, 'Another', $2) RETURNING id",
    )
    .bind(env.bot)
    .bind(channel)
    .fetch_one(&env.pool)
    .await
    .expect("add chat")
}

async fn say(env: &Env, session: i64, text: &str) -> i64 {
    env.say(session, text)
        .await
        .into_iter()
        .find(|event| event.kind == "assistant")
        .expect("successful reply")
        .cursor
}

async fn pass(env: &Env) -> usize {
    idle::dream::pass(&env.pool, &env.events, &env.ai)
        .await
        .expect("Dream pass")
}

fn proposal(first: i64, second: i64) -> Value {
    let evidence = json!([{"source": first, "quote": FIRST}, {"source": second, "quote": SECOND}]);
    json!({
        "learned": [{"text": PATTERN, "confidence": 0.93, "evidence": evidence}],
        "ideas": [{"text": IDEA, "evidence": evidence}],
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn patterns_keep_both_sources_and_only_paired_devices_see_fresh_ideas() {
    let env = Env::start("codex").await;
    configure(&env, true, true).await;
    let second = chat(&env, false).await;
    let (soul, memory) = env.context(env.bot).await;
    let (user, _, _) = env.user().await;
    let old = "- Harbor deploys on Mondays.";
    for (id, content) in [
        (user, "profile-marker"),
        (soul, "identity-marker"),
        (memory, old),
    ] {
        env.api(
            env.bot,
            json!({"op":"edit", "id":id, "version":1, "content":content}),
        )
        .await;
    }
    let profile = env.user().await;
    let identity = env.document(soul).await;
    let stale = crate::support::database_millis(&env.pool).await - 8 * 86_400_000;
    sqlx::query(
        "INSERT INTO croffle.events \
         (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) VALUES \
         ($1, 'user', $2, $3, 0, 'Last month''s schedule.', $4), \
         ($1, 'ai_started', $2, $3, 0, '', $4), \
         ($1, 'assistant', $2, $3, 0, 'Noted.', $4)",
    )
    .bind(env.device)
    .bind(env.bot)
    .bind(second)
    .bind(stale)
    .execute(&env.pool)
    .await
    .expect("older than the initial week");
    let change = "Harbor now deploys on Fridays instead of Mondays.";
    let schedule = say(&env, env.session, change).await;
    let first = say(&env, env.session, FIRST).await;
    assert_eq!(pass(&env).await, 0, "two turns but only one recent chat");
    assert!(env.reviews("codex").is_empty());

    let later = say(&env, second, SECOND).await;
    let mut answer = proposal(first, later);
    answer["outdated"] = json!([{"replaces":old, "text":"Harbor deploys on Fridays.",
        "evidence":[{"source":schedule, "quote":change}]}]);
    env.fakes.review(&answer.to_string());
    assert_eq!(pass(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1);
    for included in [FIRST, SECOND, old, change] {
        assert!(reviews[0].contains(included), "{included}");
    }
    for excluded in [
        "profile-marker",
        "identity-marker",
        "Last month's schedule.",
    ] {
        assert!(!reviews[0].contains(excluded), "{excluded}");
    }
    assert_eq!(env.user().await, profile);
    assert_eq!(env.document(soul).await, identity);
    let content = env.document(memory).await.3;
    assert!(content.contains("Harbor deploys on Fridays."), "{content}");
    let pattern = content
        .lines()
        .find(|line| line.contains(PATTERN))
        .expect("learned pattern");
    for source in [first, later] {
        assert!(pattern.contains(&format!("#{source}")), "{pattern}");
    }
    assert!(!content.contains(old) && !content.contains(IDEA));
    assert_eq!(env.sources(memory).await, [schedule, first, later]);
    let archive: String = sqlx::query_scalar(
        "SELECT content FROM croffle.documents WHERE bot_id = $1 AND status = 'archived' \
         AND metadata->>'kind' = 'archive'",
    )
    .bind(env.bot)
    .fetch_one(&env.pool)
    .await
    .expect("archive");
    assert!(archive.lines().any(|line| line == old));

    request(env.addr(), "GET", DREAMS, &[])
        .await
        .assert_json(401, r#"{"error":"unauthorized"}"#);
    let listing = ideas(&env).await;
    let expiry = listing["bots"][0]["expires_at_ms"]
        .as_i64()
        .expect("expiry");
    let now = crate::support::database_millis(&env.pool).await;
    assert!((86_340_000..=86_400_000).contains(&(expiry - now)));
    assert_eq!(
        listing,
        json!({"bots":[{"bot_id":env.bot, "ideas":[IDEA], "expires_at_ms":expiry}]})
    );
    sqlx::query("UPDATE croffle.dream_reviews SET ideas_until = now() - interval '1 second'")
        .execute(&env.pool)
        .await
        .expect("expire the ideas");
    assert_eq!(ideas(&env).await, json!({"bots":[]}));

    say(&env, env.session, "Next release notes.").await;
    say(&env, second, "Next release date.").await;
    assert_eq!(pass(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1, "already ran today");
    sqlx::query("UPDATE croffle.dream_reviews SET last_day = last_day - 1")
        .execute(&env.pool)
        .await
        .expect("allow the next day's review");
    env.fakes.review("NO_CHANGE");
    assert_eq!(pass(&env).await, 1);
    let next = &env.reviews("codex")[1];
    assert!(next.contains("Next release notes.") && next.contains("Next release date."));
    assert!(!next.contains(FIRST) && !next.contains(SECOND));
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn toggling_learning_excludes_skipped_turns_and_cancels_an_inflight_dream() {
    let env = Env::start("codex").await;
    let second = chat(&env, false).await;
    let (_, memory) = env.context(env.bot).await;
    for (memory_on, dream_on) in [(false, true), (true, false)] {
        configure(&env, memory_on, dream_on).await;
        say(&env, env.session, "Skipped Harbor turn.").await;
        say(&env, second, "Skipped Lighthouse turn.").await;
        assert_eq!(pass(&env).await, 0);
        configure(&env, true, true).await;
        assert_eq!(pass(&env).await, 0);
    }
    assert!(env.reviews("codex").is_empty());
    let first = say(&env, env.session, FIRST).await;
    let later = say(&env, second, SECOND).await;
    env.fakes.review(&proposal(first, later).to_string());
    env.fakes.hold_review();
    let (done, ()) = tokio::join!(pass(&env), async {
        let deadline = tokio::time::Instant::now() + WAIT;
        while env.reviews("codex").is_empty() {
            assert!(tokio::time::Instant::now() < deadline, "the review runs");
            tokio::time::sleep(POLL).await;
        }
        configure(&env, true, false).await;
        configure(&env, true, true).await;
        env.fakes.release_review();
    });
    assert_eq!(done, 0);
    assert!(!env.reviews("codex")[0].contains("Skipped"));
    assert!(env.document(memory).await.3.is_empty());
    assert_eq!(ideas(&env).await, json!({"bots":[]}));
    say(&env, env.session, "New Harbor turn.").await;
    say(&env, second, "New Lighthouse turn.").await;
    assert_eq!(pass(&env).await, 0);
    assert_eq!(
        env.reviews("codex").len(),
        1,
        "toggling does not buy another call"
    );
    env.finish().await;
}

/// An answered Discord message as listed when the reply was posted.
async fn discord(env: &Env, session: i64, sender: &str, text: &str, memory: bool) -> i64 {
    let append = |text| {
        env.events.append(
            env.device,
            v1::Event {
                kind: "channel".to_owned(),
                bot_id: env.bot,
                session_id: session,
                text,
                ..v1::Event::default()
            },
        )
    };
    let message = append(format!("discord 1 in {sender}\n{text}"))
        .await
        .expect("message");
    let reply = append("discord 2 out Alpha\nNoted.".to_owned())
        .await
        .expect("reply");
    sqlx::query(
        "INSERT INTO croffle.discord_turns (request_cursor, reply_cursor, sender, memory) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(message.cursor)
    .bind(reply.cursor)
    .bind(sender)
    .bind(memory)
    .execute(&env.pool)
    .await
    .expect("list the exchange");
    reply.cursor
}

#[tokio::test(flavor = "multi_thread")]
async fn discord_requires_two_chats_of_one_speaker_with_memory_allowed() {
    let env = Env::start("codex").await;
    configure(&env, true, true).await;
    let first_chat = chat(&env, true).await;
    let second_chat = chat(&env, true).await;
    let first = discord(&env, first_chat, "7", FIRST, true).await;
    discord(&env, second_chat, "71", SECOND, true).await;
    discord(&env, second_chat, "7", "Excluded exchange.", false).await;
    say(&env, env.session, SECOND).await;
    assert_eq!(pass(&env).await, 0);
    assert!(env.reviews("codex").is_empty());

    let second = discord(&env, second_chat, "7", SECOND, true).await;
    env.fakes.review(&proposal(first, second).to_string());
    assert_eq!(pass(&env).await, 1);
    assert!(!env.reviews("codex")[0].contains("Excluded exchange."));
    let (_, memory) = env.context(env.bot).await;
    let content = env.document(memory).await.3;
    assert!(
        content.contains(&format!("Discord user 7: {PATTERN}")),
        "{content}"
    );
    assert_eq!(env.sources(memory).await, [first, second]);
    assert_eq!(ideas(&env).await["bots"][0]["bot_id"], env.bot);
    configure(&env, false, true).await;
    configure(&env, true, true).await;
    assert_eq!(ideas(&env).await, json!({"bots":[]}));
    assert_eq!(env.document(memory).await.3, content);
    env.finish().await;
}
