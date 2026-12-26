//! Dream compares independent conversations once per bot and local day. Only
//! cited work reaches MEMORY; ideas are temporary and for paired devices.

use super::*;
use crate::support::request;

const DREAMS: &str = "/api/ai/dreams";
const FIRST: &str = "Use a checklist for Harbor releases.";
const SECOND: &str = "Use a checklist for Lighthouse releases.";
const PATTERN: &str = "Releases use a checklist.";
const IDEA: &str = "A shared release template could help.";
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;

async fn configure(env: &Env, memory: bool, dream: bool) {
    // Keep assertions about the same day away from midnight during the test.
    let hour = crate::support::database_millis(&env.pool).await / HOUR_MS % 24;
    let zone = if (2..22).contains(&hour) {
        "UTC"
    } else {
        "Asia/Seoul"
    };
    configure_zone(env, memory, dream, zone).await;
}

async fn configure_zone(env: &Env, memory: bool, dream: bool, zone: &str) {
    env.post(
        "/api/ai/learning",
        &json!({"bot_id": env.bot, "learning": {
            "memory": memory, "dream": dream, "dream_hour": 0, "dream_zone": zone,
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

/// Insert the whole exchange at its original time: events are append-only.
async fn exchange(env: &Env, session: i64, text: &str, at: i64) -> i64 {
    sqlx::query_scalar(
        "WITH added AS (INSERT INTO croffle.events \
         (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) VALUES \
         ($1, 'user', $2, $3, 0, $4, $5), \
         ($1, 'ai_started', $2, $3, 0, '', $5), \
         ($1, 'assistant', $2, $3, 0, 'Noted.', $5) RETURNING kind, cursor) \
         SELECT cursor FROM added WHERE kind = 'assistant'",
    )
    .bind(env.device)
    .bind(env.bot)
    .bind(session)
    .bind(text)
    .bind(at)
    .fetch_one(&env.pool)
    .await
    .expect("dated exchange")
}

async fn next_day(env: &Env) {
    sqlx::query("UPDATE croffle.dream_reviews SET last_day = last_day - 1 WHERE bot_id = $1")
        .bind(env.bot)
        .execute(&env.pool)
        .await
        .expect("allow the next day's review");
}

fn turns(prompt: &str) -> Vec<Value> {
    let mut data: Value =
        serde_json::from_str(prompt.lines().last().expect("prompt data")).expect("Dream JSON");
    let Value::Array(turns) = data["turns"].take() else {
        panic!("missing Dream turns");
    };
    turns
}

fn fresh(prompt: &str) -> Vec<i64> {
    let mut sources: Vec<_> = turns(prompt)
        .iter()
        .filter(|turn| turn["fresh"] == true)
        .map(|turn| turn["source"].as_i64().expect("source"))
        .collect();
    sources.sort_unstable();
    sources
}

async fn archive(env: &Env) -> String {
    sqlx::query_scalar(
        "SELECT content FROM croffle.documents WHERE bot_id = $1 AND status = 'archived' \
         AND metadata->>'kind' = 'archive'",
    )
    .bind(env.bot)
    .fetch_one(&env.pool)
    .await
    .expect("archive")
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
    // Exactly a day apart. Avoid the hour before midnight in the chosen pair.
    let hour = crate::support::database_millis(&env.pool).await / HOUR_MS % 24;
    let (west, east) = if hour == 9 {
        ("Pacific/Pago_Pago", "Pacific/Tongatapu")
    } else {
        ("Pacific/Honolulu", "Pacific/Kiritimati")
    };
    configure_zone(&env, true, true, west).await;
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
    let now = crate::support::database_millis(&env.pool).await;
    exchange(&env, second, "Last month's schedule.", now - 8 * DAY_MS).await;
    let change = "Harbor now deploys on Fridays instead of Mondays.";
    let schedule = exchange(&env, env.session, change, now).await;
    let first = exchange(&env, env.session, FIRST, now).await;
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
    assert!(archive(&env).await.lines().any(|line| line == old));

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

    let notes = say(&env, env.session, "Next release notes.").await;
    let date = say(&env, second, "Next release date.").await;
    assert_eq!(pass(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1, "already ran today");
    configure_zone(&env, true, true, east).await;
    assert_eq!(
        pass(&env).await,
        0,
        "moving the clock ahead must not buy another review"
    );
    assert_eq!(env.reviews("codex").len(), 1);
    next_day(&env).await;
    env.fakes.review("NO_CHANGE");
    assert_eq!(pass(&env).await, 1);
    let next = &env.reviews("codex")[1];
    assert!(next.contains("Next release notes.") && next.contains("Next release date."));
    assert_eq!(fresh(next), [notes, date]);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_chat_needs_a_local_date_change_or_six_hours_of_quiet() {
    let env = Env::start("codex").await;
    configure_zone(&env, true, true, "Asia/Seoul").await;
    let now = crate::support::database_millis(&env.pool).await;
    // 15:00 UTC; both sides of this midnight have the same UTC date.
    let midnight = (now / DAY_MS - 3) * DAY_MS + 15 * HOUR_MS;
    let first = exchange(&env, env.session, FIRST, midnight - 120_000).await;
    let followup = exchange(&env, env.session, SECOND, midnight - 60_000).await;
    assert_eq!(pass(&env).await, 0);
    assert!(env.reviews("codex").is_empty());

    let later = exchange(&env, env.session, SECOND, midnight).await;
    let after_gap = exchange(&env, env.session, FIRST, midnight + 6 * HOUR_MS).await;
    let mut answer = proposal(first, later);
    answer["ideas"] = json!([
        {"text":"Both from the same conversation.", "evidence":[
            {"source":first,"quote":FIRST}, {"source":followup,"quote":SECOND}]},
        {"text":IDEA,"evidence":[
            {"source":later,"quote":SECOND}, {"source":after_gap,"quote":FIRST}]}
    ]);
    env.fakes.review(&answer.to_string());
    assert_eq!(pass(&env).await, 1);
    let (_, memory) = env.context(env.bot).await;
    assert!(env.document(memory).await.3.contains(PATTERN));
    assert_eq!(env.sources(memory).await, [first, later]);
    assert_eq!(ideas(&env).await["bots"][0]["ideas"], json!([IDEA]));
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reviewed_turn_can_witness_a_later_pattern_but_is_not_fresh_again() {
    let env = Env::start("codex").await;
    configure(&env, true, true).await;
    let now = crate::support::database_millis(&env.pool).await;
    let earlier = now - 4 * DAY_MS;
    let first = exchange(&env, env.session, FIRST, earlier).await;
    let other = chat(&env, false).await;
    let past = exchange(&env, other, "Harbor checklists.", earlier).await;
    env.fakes.review(idle::NO_CHANGE);
    assert_eq!(pass(&env).await, 1);
    next_day(&env).await;

    let later = exchange(&env, env.session, SECOND, now).await;
    let mut answer = proposal(first, later);
    answer["ideas"] = json!([{"text":IDEA, "evidence":[
        {"source":first,"quote":FIRST}, {"source":past,"quote":"Harbor checklists."}]}]);
    env.fakes.review(&answer.to_string());
    assert_eq!(pass(&env).await, 1);
    let prompt = &env.reviews("codex")[1];
    assert_eq!(fresh(prompt), [later]);
    assert!(
        turns(prompt)
            .iter()
            .any(|t| t["source"] == first && t["fresh"] == false)
    );
    let (_, memory) = env.context(env.bot).await;
    assert!(env.document(memory).await.3.contains(PATTERN));
    assert_eq!(env.sources(memory).await, [first, later]);
    assert_eq!(ideas(&env).await, json!({"bots":[]}));
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn overflow_keeps_the_oldest_unreviewed_turns_for_the_next_day() {
    let env = Env::start("codex").await;
    configure(&env, true, true).await;
    let now = crate::support::database_millis(&env.pool).await;
    let mut replies = Vec::new();
    for _ in 0..22 {
        let session = chat(&env, false).await;
        replies.push(exchange(&env, session, FIRST, now).await);
    }
    env.fakes.review(idle::NO_CHANGE);
    assert_eq!(pass(&env).await, 1);
    assert_eq!(fresh(&env.reviews("codex")[0]), replies[..20]);
    next_day(&env).await;
    assert_eq!(pass(&env).await, 1, "no new reply needed to drain overflow");
    assert_eq!(fresh(&env.reviews("codex")[1]), replies[20..]);
    next_day(&env).await;
    assert_eq!(pass(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 2);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_reviews_back_off_twice_then_keep_the_turns_for_tomorrow() {
    let env = Env::start("codex").await;
    configure(&env, true, true).await;
    let first = say(&env, env.session, FIRST).await;
    let second = say(&env, chat(&env, false).await, SECOND).await;
    env.fakes.review("not JSON");
    for delay in [Some(900), Some(1800), None] {
        assert_eq!(pass(&env).await, 0);
        let (cursor, seconds): (i64, Option<i32>) = sqlx::query_as(
            "SELECT cursor, extract(epoch FROM retry_at - now())::int \
             FROM croffle.dream_reviews WHERE bot_id = $1 AND claim IS NULL",
        )
        .bind(env.bot)
        .fetch_one(&env.pool)
        .await
        .expect("failure released its lease");
        assert!(cursor < first);
        match delay {
            Some(expected) => {
                assert!((expected - 60..=expected).contains(&seconds.expect("retry")))
            }
            None => assert_eq!(seconds, None),
        }
        let calls = env.reviews("codex").len();
        assert_eq!(pass(&env).await, 0);
        assert_eq!(env.reviews("codex").len(), calls, "not yet eligible");
        if delay.is_some() {
            sqlx::query(
                "UPDATE croffle.dream_reviews SET retry_at = now() - interval '1 second' \
                         WHERE bot_id = $1",
            )
            .bind(env.bot)
            .execute(&env.pool)
            .await
            .expect("end retry delay");
        }
    }
    assert_eq!(env.reviews("codex").len(), 3);
    next_day(&env).await;
    env.fakes.review(&proposal(first, second).to_string());
    assert_eq!(pass(&env).await, 1);
    let (_, memory) = env.context(env.bot).await;
    assert_eq!(env.sources(memory).await, [first, second]);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dream_merges_citations_and_archives_only_weak_unused_or_superseded_notes() {
    let env = Env::start("codex").await;
    configure(&env, true, true).await;
    let (_, memory) = env.context(env.bot).await;
    let manual = "- Releases need a final review.";
    env.api(
        env.bot,
        json!({"op":"edit","id":memory,"version":1,"content":manual}),
    )
    .await;
    let other = chat(&env, false).await;
    let photos = "Include screenshots.";
    let first = say(&env, env.session, &format!("{FIRST} {photos}")).await;
    let second = say(&env, other, &format!("{SECOND} {photos}")).await;
    let mut answer = proposal(first, second);
    let weak = "Releases include screenshots.";
    answer["learned"][0]["importance"] = json!(0.9);
    answer["learned"]
        .as_array_mut()
        .expect("patterns")
        .push(json!({
            "text":weak, "confidence":0.75, "importance":0.1,
            "evidence":[{"source":first,"quote":photos}, {"source":second,"quote":photos}]
        }));
    env.fakes.review(&answer.to_string());
    assert_eq!(pass(&env).await, 1);
    let content = env.document(memory).await.3;
    let old = content
        .lines()
        .find(|line| line.contains(PATTERN))
        .expect("checklist");
    let unused = content
        .lines()
        .find(|line| line.contains(weak))
        .expect("screenshots");

    // The ordinary MEMORY context in a chat is not use of either note.
    say(&env, env.session, "What did we decide?").await;
    let metrics = async || {
        sqlx::query_as::<_, (i32, bool)>(
            "SELECT reinforcements, last_recalled_at IS NOT NULL \
             FROM croffle.dream_strength WHERE bot_id = $1 AND document_id = $2 AND confidence IS NOT NULL \
             ORDER BY importance DESC",
        )
        .bind(env.bot)
        .bind(memory)
        .fetch_all(&env.pool)
        .await
        .expect("memory strengths")
    };
    assert_eq!(metrics().await, [(0, false), (0, false)]);
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes
        .actions(&[doc(json!({"op":"search","q":"checklist","mode":"keyword"}))]);
    say(&env, env.session, "Look up our checklist.").await;
    assert_eq!(metrics().await, [(0, true), (0, false)]);
    env.fakes.plan("codex", TOKEN_A, "reply");
    sqlx::query(
        "UPDATE croffle.dream_strength SET last_confirmed_at = now() - interval '91 days' \
                 WHERE bot_id = $1",
    )
    .bind(env.bot)
    .execute(&env.pool)
    .await
    .expect("age the notes");

    next_day(&env).await;
    let third = say(&env, env.session, FIRST).await;
    let fourth = say(&env, other, SECOND).await;
    let revised = "Harbor and Lighthouse releases use checklists.";
    let mut update = proposal(third, fourth);
    update["learned"][0]["text"] = json!(revised);
    update["learned"][0]["merge"] = json!([old]);
    update["learned"].as_array_mut().expect("patterns").push(json!({
        "text":"Release review uses checklists.", "confidence":0.9,
        "merge":[manual], "evidence":[{"source":third,"quote":FIRST},{"source":fourth,"quote":SECOND}]
    }));
    env.fakes.review(&update.to_string());
    assert_eq!(pass(&env).await, 1);
    let active = env.document(memory).await.3;
    assert!(active.lines().any(|line| line == manual), "{active}");
    assert!(
        !active.contains(PATTERN) && !active.contains(weak),
        "{active}"
    );
    let merged = active
        .lines()
        .find(|line| line.contains(revised))
        .expect("merged note");
    for source in [first, second, third, fourth] {
        assert!(merged.contains(&format!("#{source}")), "{merged}");
    }
    assert_eq!(env.sources(memory).await, [first, second, third, fourth]);
    assert!(metrics().await.iter().any(|&(count, _)| count == 1));
    let archived = archive(&env).await;
    for line in [old, unused] {
        assert!(archived.lines().any(|item| item == line), "{archived}");
    }
    assert!(!archived.contains(manual));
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
