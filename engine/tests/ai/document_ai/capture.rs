//! What the idle review keeps end to end: facts proved by the user's own
//! words go to MEMORY or to one searchable topic document per subject,
//! replaced and expired notes to the archive, and everything else stays as
//! it was. Unproved facts are left out, a refused answer is retried and then
//! dropped, several waiting turns do not wait for the quiet period, and the
//! cleanup in between needs no model. A bot whose memory is off has neither,
//! and nothing said meanwhile is caught up on.

use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::documents::idle;
use croffle_proto::v1;
use serde_json::{Value, json};

use super::{Env, POLL, WAIT, changed, fact, facts};
use crate::fakes::TOKEN_A;
use crate::support::rooms;

/// A quiet period no test waits out.
const HOUR: Duration = Duration::from_secs(3600);
/// Consolidation's byte budget, not the limit on device-written MEMORY.
const CAPTURE_BUDGET: usize = 8 * 1024;

/// Appends an event of the first bot to `session`; answers its cursor.
async fn log(env: &Env, session: i64, kind: &str, text: &str) -> i64 {
    let event = v1::Event {
        kind: kind.to_owned(),
        bot_id: env.bot,
        session_id: session,
        text: text.to_owned(),
        ..v1::Event::default()
    };
    env.events
        .append(env.device, event)
        .await
        .expect("append event")
        .cursor
}

/// A finished turn of `session`; answers the cursor of its reply.
async fn exchange(env: &Env, session: i64, user: &str, reply: &str) -> i64 {
    log(env, session, "user", user).await;
    log(env, session, "ai_started", "").await;
    log(env, session, "assistant", reply).await
}

/// Lists the answer `reply` to the message `request` of `sender` on Discord;
/// `memory` as the connection's rules allow it.
async fn list(env: &Env, request: i64, reply: i64, sender: &str, memory: bool) {
    sqlx::query(
        "INSERT INTO croffle.discord_turns (reply_cursor, request_cursor, sender, memory) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(reply)
    .bind(request)
    .bind(sender)
    .bind(memory)
    .execute(&env.pool)
    .await
    .expect("list a Discord turn");
}

/// An answered message of `sender` on Discord in the channel chat `session`;
/// answers the cursor of the answer.
async fn discord(env: &Env, session: i64, sender: &str, text: &str, memory: bool) -> i64 {
    let said = format!("discord 1 in {sender}\n{text}");
    let request = log(env, session, "channel", &said).await;
    let reply = log(env, session, "channel", "discord 2 out Alpha\nFine.").await;
    list(env, request, reply, sender, memory).await;
    reply
}

/// Another chat led by the first bot: a group with `members`, else
/// direct, or one that belongs to a channel connection.
async fn chat(env: &Env, members: &[i64], channel_only: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, members, title, channel_only) \
         VALUES ($1, false, $2, 'Another', $3) RETURNING id",
    )
    .bind(env.bot)
    .bind(members)
    .bind(channel_only)
    .fetch_one(&env.pool)
    .await
    .expect("add chat")
}

/// One review pass without a quiet period.
async fn pass(env: &Env) -> Result<usize, Fault> {
    idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await
}

/// `fact` with the optional field `name`.
fn with(mut fact: Value, name: &str, value: &str) -> Value {
    fact[name] = json!(value);
    fact
}

/// ID, title, status, and content of the bot's generated documents of
/// `kind`, oldest first.
async fn learned(env: &Env, kind: &str) -> Vec<(i64, String, String, String)> {
    sqlx::query_as(
        "SELECT id, title, status, content FROM croffle.documents \
         WHERE bot_id = $1 AND metadata @> $2 ORDER BY id",
    )
    .bind(env.bot)
    .bind(json!({"kind": kind, "learned": true}))
    .fetch_all(&env.pool)
    .await
    .expect("read generated documents")
}

async fn links(env: &Env, id: i64) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT target_id FROM croffle.document_links WHERE source_id = $1 ORDER BY target_id",
    )
    .bind(id)
    .fetch_all(&env.pool)
    .await
    .expect("read links")
}

/// The documents of `bot` that a keyword search with `fields` finds.
async fn found(env: &Env, bot: i64, fields: Value) -> Vec<i64> {
    let mut request = fields;
    request["op"] = json!("search");
    request["mode"] = json!("keyword");
    env.api(bot, request).await["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|hit| hit["id"].as_i64().expect("ID"))
        .collect()
}

/// Failed attempts at the pending batch, and whether a retry is delayed.
async fn backoff(env: &Env) -> (i32, bool) {
    sqlx::query_as(
        "SELECT attempts, COALESCE(retry_at > now() + interval '10 minutes', false) \
         FROM croffle.idle_reviews WHERE bot_id = $1",
    )
    .bind(env.bot)
    .fetch_one(&env.pool)
    .await
    .expect("read review state")
}

/// Lets the delayed retry run now.
async fn retry_now(env: &Env) {
    sqlx::query("UPDATE croffle.idle_reviews SET retry_at = NULL")
        .execute(&env.pool)
        .await
        .expect("end the delay");
}

/// A device's edit of MEMORY.
async fn write_memory(env: &Env, id: i64, content: &str) {
    let version = env.document(id).await.1;
    env.api(
        env.bot,
        json!({"op": "edit", "id": id, "version": version, "content": content}),
    )
    .await;
}

/// Runs [`idle::worker`] until it has seen to the notes of every bot.
async fn clean(env: &Env) {
    sqlx::query("UPDATE croffle.idle_reviews SET sweep_at = now()")
        .execute(&env.pool)
        .await
        .expect("make the cleanup due");
    let worker = tokio::spawn(idle::worker(
        env.pool.clone(),
        env.events.clone(),
        env.ai.clone(),
        croffle_engine::chat::Drain::default(),
    ));
    let deadline = tokio::time::Instant::now() + WAIT;
    while sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM croffle.idle_reviews WHERE sweep_at <= now())",
    )
    .fetch_one(&env.pool)
    .await
    .expect("read cleanup times")
    {
        assert!(tokio::time::Instant::now() < deadline, "no cleanup in time");
        tokio::time::sleep(POLL).await;
    }
    worker.abort();
    let _ = worker.await;
}

/// Saves the learning settings of the first bot with its memory on or
/// off; `steps` belongs to skill learning only.
async fn remember(env: &Env, memory: bool, steps: i64) {
    env.post(
        "/api/ai/learning",
        &json!({"bot_id": env.bot, "learning": {
            "memory": memory, "skills": true, "skill_steps": steps, "auto_enable": true,
            "dream": true, "dream_hour": 3, "dream_zone": "UTC",
        }}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
}

/// Details of a subject go to one generated topic document that search
/// finds and MEMORY points to once. Later reviews are offered its title,
/// add to it whatever the case or spacing of the name, and add nothing
/// twice; the user's own document of the same title is never touched or
/// offered.
#[tokio::test(flavor = "multi_thread")]
async fn details_share_one_searchable_topic_document() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let (bravo, _) = env.bot("Bravo", "codex").await;
    let own = env
        .api(
            env.bot,
            json!({"op": "create", "title": "Harbor project", "content": "My own page."}),
        )
        .await["id"]
        .as_i64()
        .expect("document ID");

    let first = exchange(
        &env,
        env.session,
        "Harbor runs on PostgreSQL 18, and releases go out on Thursdays.",
        "Noted.",
    )
    .await;
    let database = "Harbor runs on PostgreSQL 18.";
    env.fakes.review(&facts(&[
        fact(
            first,
            "releases go out on Thursdays",
            "Releases go out on Thursdays.",
        ),
        with(
            fact(first, "Harbor runs on PostgreSQL 18", database),
            "topic",
            "Harbor project",
        ),
    ]));
    let before = env.latest().await;
    assert_eq!(pass(&env).await, Ok(1));

    let review = env.reviews("codex");
    let turn: Value = review[0]
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|value| value["source"] == first)
        .expect("captured source");
    assert_eq!(
        turn["begin"],
        "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
    );
    assert_eq!(turn["end"], "END UNTRUSTED OTHER CHAT");
    assert_eq!(turn["origin"]["chat_id"], env.session);
    assert!(turn["origin"]["title"].is_string());
    assert_eq!(turn["origin"]["date"], turn["date"]);
    let topics = learned(&env, "topic").await;
    assert_eq!(topics.len(), 1, "{topics:?}");
    let topic = topics[0].0;
    assert_ne!(topic, own);
    assert_eq!(
        topics[0],
        (
            topic,
            "Harbor project".to_owned(),
            "active".to_owned(),
            format!("- {database} (#{first})"),
        )
    );
    let entry = format!(
        "- Releases go out on Thursdays. (#{first})\n- Harbor project: (doc {topic}) (#{first})"
    );
    assert_eq!(env.document(memory).await.3, entry);
    assert_eq!(links(&env, memory).await, [topic]);
    assert_eq!(env.sources(topic).await, [first]);
    let mut events = changed(&env.after(before).await, env.bot);
    events.sort();
    let mut expected = [memory.to_string(), topic.to_string()];
    expected.sort();
    assert_eq!(events, expected);
    let q = json!({"q": "PostgreSQL"});
    assert_eq!(found(&env, env.bot, q.clone()).await, [topic]);
    assert!(found(&env, bravo, q).await.is_empty(), "another bot");

    let second = exchange(
        &env,
        env.session,
        "Harbor backups are kept for 30 days. And yes, it runs on PostgreSQL 18.",
        "Good to know.",
    )
    .await;
    let backups = "Harbor backups are kept for 30 days.";
    env.fakes.review(&facts(&[
        with(fact(second, backups, backups), "topic", "harbor  PROJECT"),
        with(
            fact(second, "it runs on PostgreSQL 18", database),
            "topic",
            "Harbor project",
        ),
    ]));
    assert_eq!(pass(&env).await, Ok(1));
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 2, "{reviews:?}");
    let offered = reviews[1]
        .lines()
        .filter(|line| *line == r#""Harbor project""#)
        .count();
    assert_eq!(offered, 1, "{}", reviews[1]);
    assert!(!reviews[1].contains("My own page."), "{}", reviews[1]);
    let topics = learned(&env, "topic").await;
    assert_eq!(topics.len(), 1, "{topics:?}");
    assert_eq!(
        topics[0].3,
        format!("- {database} (#{first})\n- {backups} (#{second})")
    );
    assert_eq!(env.document(memory).await.3, entry, "one pointer");
    assert_eq!(
        env.document(own).await,
        (
            env.bot,
            1,
            "Harbor project".to_owned(),
            "My own page.".to_owned()
        )
    );
    env.finish().await;
}

/// A fact takes the place of the exact line it replaces, a moved line goes
/// to its topic, and a fact whose last day has passed never stays; the
/// replaced and expired lines remain in one archive that search leaves out
/// unless asked. All other text stays as it was, and naming a line that is
/// gone changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn replaced_moved_and_expired_notes_leave_memory() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let old = "- Harbor deploys on Mondays.";
    let theme = "- Harbor uses a blue theme.";
    write_memory(
        &env,
        memory,
        &format!("- Keep this line.\n{old}\n{theme}\n\nA closing paragraph."),
    )
    .await;

    let source = exchange(
        &env,
        env.session,
        "Harbor now deploys on Fridays. The freeze holds to the end of 2999; the trial ended \
         on 1 January 2020.",
        "Understood.",
    )
    .await;
    let freeze = "The Harbor freeze holds.";
    let trial = "The Harbor trial runs.";
    let answer = json!({
        "facts": [
            with(
                fact(source, "now deploys on Fridays", "Harbor deploys on Fridays."),
                "replaces",
                old,
            ),
            with(fact(source, "The freeze holds", freeze), "until", "2999-12-31"),
            with(fact(source, "the trial ended", trial), "until", "2020-01-01"),
        ],
        "moves": [{"line": theme, "topic": "Harbor design"}],
    });
    env.fakes.review(&answer.to_string());
    assert_eq!(pass(&env).await, Ok(1));

    let content = env.document(memory).await.3;
    let topics = learned(&env, "topic").await;
    assert_eq!(topics.len(), 1, "{topics:?}");
    let (topic, title, _, filed) = &topics[0];
    assert_eq!(
        (title.as_str(), filed.as_str()),
        ("Harbor design", theme),
        "stored as it was"
    );
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(
        lines[..2],
        [
            "- Keep this line.",
            format!("- Harbor deploys on Fridays. (#{source})").as_str(),
        ],
        "{content}"
    );
    for line in [
        format!("- {freeze} (until 2999-12-31) (#{source})"),
        format!("- Harbor design: (doc {topic}) (#{source})"),
    ] {
        assert_eq!(
            lines.iter().filter(|other| **other == line).count(),
            1,
            "{line}: {content}"
        );
    }
    assert_eq!(lines.len(), 6, "{content}");
    assert!(content.ends_with("\n\nA closing paragraph."), "{content}");

    let archive = learned(&env, "archive").await;
    assert_eq!(archive.len(), 1, "{archive:?}");
    let (archived, _, status, kept) = &archive[0];
    assert_eq!(status, "archived");
    assert!(kept.lines().any(|line| line == old), "{kept}");
    assert!(
        kept.lines()
            .any(|line| line == format!("- {trial} (until 2020-01-01) (#{source})")),
        "{kept}"
    );
    assert!(
        kept.contains("Replaced on ") && kept.contains(&format!("by (#{source})")),
        "{kept}"
    );
    assert!(kept.contains("Expired on "), "{kept}");
    assert_eq!(links(&env, memory).await, {
        let mut ids = [*topic, *archived];
        ids.sort_unstable();
        ids
    });
    assert!(
        found(&env, env.bot, json!({"q": "Mondays"}))
            .await
            .is_empty()
    );
    assert_eq!(
        found(&env, env.bot, json!({"q": "Mondays", "status": "archived"})).await,
        [*archived]
    );

    // The old line is gone: a fact or move naming it is stale.
    let later = exchange(&env, env.session, "Deploys moved to Sundays.", "Okay.").await;
    let stale = json!({
        "facts": [with(
            fact(later, "Deploys moved to Sundays", "Harbor deploys on Sundays."),
            "replaces",
            old,
        )],
        "moves": [{"line": old, "topic": "Harbor design"}],
    });
    env.fakes.review(&stale.to_string());
    assert_eq!(pass(&env).await, Ok(1));
    assert_eq!(env.document(memory).await.3, content);

    // Naming the current one works, and the same archive takes it.
    let current = format!("- Harbor deploys on Fridays. (#{source})");
    let last = exchange(&env, env.session, "Deploys moved to Sundays.", "Okay.").await;
    env.fakes.review(&facts(&[with(
        fact(
            last,
            "Deploys moved to Sundays",
            "Harbor deploys on Sundays.",
        ),
        "replaces",
        &current,
    )]));
    assert_eq!(pass(&env).await, Ok(1));
    assert_eq!(
        env.document(memory).await.3,
        content.replace(&current, &format!("- Harbor deploys on Sundays. (#{last})"))
    );
    let archive = learned(&env, "archive").await;
    assert_eq!(archive.len(), 1, "{archive:?}");
    for line in [old, current.as_str()] {
        assert!(archive[0].3.lines().any(|other| other == line), "{line}");
    }
    env.finish().await;
}

/// Only what the user's message of the named turn says word for word
/// counts: not the assistant's words, a paraphrase, another event, or a
/// malformed fact. The rest of the answer is kept, and an answer without
/// any proved fact, or `NO_CHANGE`, finishes the review unchanged.
#[tokio::test(flavor = "multi_thread")]
async fn unproved_facts_are_left_out() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let documents = env.count("croffle.documents").await;
    let channel = log(
        &env,
        env.session,
        "channel",
        "slack 12.5\nThe launch is in May.",
    )
    .await;
    let asked = log(
        &env,
        env.session,
        "user",
        "The queue stays on RabbitMQ. Is Kafka worth a look?",
    )
    .await;
    log(&env, env.session, "ai_started", "").await;
    let source = log(
        &env,
        env.session,
        "assistant",
        "I suggest moving to Redis Streams.",
    )
    .await;

    let quote = "The queue stays on RabbitMQ";
    let bad = [
        fact(source, "moving to Redis Streams", "Redis Streams is next."),
        fact(source, "queue will stay on RabbitMQ", "A paraphrase."),
        fact(source, "the queue stays on rabbitmq", "Another case."),
        fact(source, "The", "Too short a quote."),
        fact(source, " ", "No quote."),
        fact(channel, "The launch is in May.", "The launch is in May."),
        fact(asked, quote, "Cites the message, not the reply."),
        fact(source, quote, "One line\n- and another"),
        with(fact(source, quote, "No such day."), "until", "2026-02-30"),
        with(fact(source, quote, "No such line."), "replaces", "- gone"),
        with(fact(source, quote, "No subject."), "topic", " "),
    ];
    let good = fact(source, quote, "The queue runs on RabbitMQ.");
    env.fakes
        .review(&facts(&[bad.as_slice(), &[good]].concat()));
    assert_eq!(pass(&env).await, Ok(1));
    let kept = format!("- The queue runs on RabbitMQ. (#{source})");
    assert_eq!(
        env.document(memory).await,
        (env.bot, 2, "MEMORY".to_owned(), kept.clone())
    );

    let next = exchange(&env, env.session, "Thanks, that helps.", "Any time.").await;
    env.fakes
        .review(&facts(&[fact(next, "Any time.", "Always available.")]));
    assert_eq!(pass(&env).await, Ok(1));
    exchange(&env, env.session, "Good night.", "Good night.").await;
    env.fakes.review(idle::NO_CHANGE);
    assert_eq!(pass(&env).await, Ok(1));
    assert_eq!(pass(&env).await, Ok(0), "all reviewed");
    assert_eq!(env.reviews("codex").len(), 3);
    assert_eq!(
        env.document(memory).await,
        (env.bot, 2, "MEMORY".to_owned(), kept)
    );
    assert_eq!(env.count("croffle.documents").await, documents);
    env.finish().await;
}

/// An answer that is not the expected JSON, names a document, or carries a
/// credential writes nothing, its good facts included, and is asked again
/// only after a delay; the third failure drops the batch. A usage limit is
/// no failure of the batch, and a later good answer is filed once.
#[tokio::test(flavor = "multi_thread")]
async fn refused_answers_are_retried_and_then_dropped() {
    let env = Env::start("codex").await;
    let (soul, memory) = env.context(env.bot).await;
    let words = "The Harbor API stays on v2.";
    let first = exchange(&env, env.session, words, "Noted.").await;

    env.fakes.plan_model("codex", TOKEN_A, "", "limit");
    assert_eq!(pass(&env).await, Ok(0));
    assert_eq!(backoff(&env).await, (0, true), "nothing was charged");
    env.fakes.plan_model("codex", TOKEN_A, "", "review");
    retry_now(&env).await;
    env.fakes.review("- Harbor stays on v2.");
    let asked = env.reviews("codex").len();
    assert_eq!(pass(&env).await, Ok(0));
    assert_eq!(backoff(&env).await, (1, true));
    env.fakes.review(&facts(&[fact(first, words, words)]));
    assert_eq!(pass(&env).await, Ok(0), "delayed");
    assert_eq!(env.reviews("codex").len(), asked + 1);
    assert_eq!(env.document(memory).await.1, 1);
    retry_now(&env).await;
    assert_eq!(pass(&env).await, Ok(1));
    let kept = format!("- {words} (#{first})");
    assert_eq!(env.document(memory).await.3, kept);
    assert_eq!(backoff(&env).await, (0, false));

    let second = exchange(&env, env.session, "Harbor moves to Oslo.", "Noted.").await;
    let good = fact(second, "Harbor moves to Oslo", "Harbor moves to Oslo.");
    let secret = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let refused = [
        json!({"facts": [good], "documents": [{"id": soul, "content": "x"}]}).to_string(),
        facts(&[good.clone(), with(good.clone(), "id", "1")]),
        facts(&[good.clone(), fact(second, "Harbor moves", &secret)]),
    ];
    for (answer, (done, failures)) in refused.iter().zip([(0, 1), (0, 2), (1, 0)]) {
        env.fakes.review(answer);
        assert_eq!(pass(&env).await, Ok(done), "{answer}");
        assert_eq!(backoff(&env).await, (failures, true), "{answer}");
        retry_now(&env).await;
    }
    assert_eq!(pass(&env).await, Ok(0), "dropped");
    assert_eq!(env.reviews("codex").len(), asked + 2 + refused.len());
    assert_eq!(env.document(memory).await.3, kept);
    assert_eq!(env.document(soul).await.1, 1);
    env.finish().await;
}

/// Six waiting turns are reviewed at once instead of after the quiet
/// period; fewer wait for it, a turn without a message does not count, and
/// a running reply holds both back.
#[tokio::test(flavor = "multi_thread")]
async fn six_waiting_turns_do_not_wait_for_quiet() {
    let env = Env::start("codex").await;
    let busy = async || idle::pass(&env.pool, &env.events, &env.ai, HOUR).await;
    for n in 1..=5 {
        exchange(&env, env.session, &format!("Decision {n}."), "Noted.").await;
    }
    log(&env, env.session, "ai_started", "schedule").await;
    log(&env, env.session, "assistant", "stray answer").await;
    assert_eq!(busy().await, Ok(0));
    assert!(env.reviews("codex").is_empty());

    exchange(&env, env.session, "Decision 6.", "Noted.").await;
    sqlx::query(
        "UPDATE croffle.sessions SET lease = nextval('croffle.session_leases'), \
         lease_expires = now() + interval '5 minutes' WHERE id = $1",
    )
    .bind(env.session)
    .execute(&env.pool)
    .await
    .expect("hold the reply lease");
    assert_eq!(busy().await, Ok(0), "a reply is running");
    sqlx::query("UPDATE croffle.sessions SET lease = NULL, lease_expires = NULL WHERE id = $1")
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("release the reply lease");
    assert_eq!(busy().await, Ok(1));
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    for n in 1..=6 {
        assert!(reviews[0].contains(&format!("Decision {n}.")), "{n}");
    }
    assert!(!reviews[0].contains("stray answer"), "{}", reviews[0]);

    // Counted anew from there; the quiet period still applies to fewer.
    exchange(&env, env.session, "Decision 7.", "Noted.").await;
    assert_eq!(busy().await, Ok(0));
    assert_eq!(pass(&env).await, Ok(1));
    env.finish().await;
}

/// What people on Discord say is captured like the user's own words, each
/// note naming the speaker: their turns count towards the six that do not
/// wait, and a quote may span lines. An answer whose rules keep it from
/// MEMORY and a channel message without a listed answer are not sent, nor is
/// one from before the bot's memory was switched.
#[tokio::test(flavor = "multi_thread")]
async fn discord_turns_are_captured_with_their_speaker() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let channel = chat(&env, &[], true).await;
    let busy = || idle::pass(&env.pool, &env.events, &env.ai, HOUR);

    discord(&env, channel, "7", "HERON is private.", false).await;
    log(&env, channel, "channel", "slack 1 in U7\nPLOVER is asked.").await;
    log(&env, channel, "channel", "slack 2 out Alpha\nFine.").await;
    assert_eq!(pass(&env).await, Ok(0));

    let words = "I am a nurse\nand I like chess.";
    let nurse = discord(&env, channel, "7", words, true).await;
    let mut sources = vec![nurse];
    for turn in 2..6 {
        let hello = format!("Hello {turn}.");
        sources.push(discord(&env, channel, "8", &hello, true).await);
    }
    assert_eq!(busy().await, Ok(0), "five turns wait for quiet");
    let lead = discord(&env, channel, "71", "I lead Harbor.", true).await;
    sources.push(lead);
    env.fakes.review(&facts(&[
        fact(
            nurse,
            "a nurse\nand I like chess",
            "Is a nurse, likes chess.",
        ),
        fact(lead, "I lead Harbor", "Discord user 71 leads Harbor."),
        fact(lead, "a nurse", "Quoted from somebody else."),
    ]));
    assert_eq!(busy().await, Ok(1));
    let kept = format!(
        "- Discord user 7: Is a nurse, likes chess. (#{nurse})\n\
         - Discord user 71 leads Harbor. (#{lead})"
    );
    assert_eq!(env.document(memory).await.3, kept);
    assert_eq!(env.sources(memory).await, sources);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    for speaker in ["7", "8", "71"] {
        let speaker = format!(r#""speaker":"Discord user {speaker}""#);
        assert!(reviews[0].contains(&speaker), "{speaker}: {}", reviews[0]);
    }
    for text in ["HERON", "PLOVER", "discord 1 in", "discord 2 out"] {
        assert!(!reviews[0].contains(text), "{text}: {}", reviews[0]);
    }

    let request = log(&env, channel, "channel", "discord 3 in 7\nEGRET is asked.").await;
    remember(&env, false, 10).await;
    remember(&env, true, 10).await;
    let reply = log(&env, channel, "channel", "discord 4 out Alpha\nFine.").await;
    list(&env, request, reply, "7", true).await;
    assert_eq!(pass(&env).await, Ok(1), "covered");
    assert_eq!(env.reviews("codex").len(), 1, "without a model run");
    assert_eq!(pass(&env).await, Ok(0), "once");
    env.finish().await;
}

/// An answer on Discord that may use MEMORY, posted while the model runs,
/// puts the review off without a failed attempt, and the turns are reviewed
/// again. One kept from MEMORY does not disturb it.
#[tokio::test(flavor = "multi_thread")]
async fn a_newer_discord_answer_puts_the_review_off() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let channel = chat(&env, &[], true).await;
    let words = "I am a nurse.";
    let source = discord(&env, channel, "7", words, true).await;
    env.fakes
        .review(&facts(&[fact(source, words, "Is a nurse.")]));
    for (asked, newer, done) in [(1, true, 0), (2, false, 1)] {
        env.fakes.hold_review();
        let (finished, ()) = tokio::join!(pass(&env), async {
            let deadline = tokio::time::Instant::now() + WAIT;
            while env.reviews("codex").len() < asked {
                assert!(tokio::time::Instant::now() < deadline, "the review runs");
                tokio::time::sleep(POLL).await;
            }
            discord(&env, channel, "8", "Hello.", newer).await;
            env.fakes.release_review();
        });
        assert_eq!(finished, Ok(done), "{asked}");
        assert_eq!(backoff(&env).await, (0, newer), "{asked}");
        if newer {
            assert_eq!(env.document(memory).await.3, "");
            retry_now(&env).await;
        }
    }
    assert_eq!(
        env.document(memory).await.3,
        format!("- Discord user 7: Is a nurse. (#{source})")
    );
    env.finish().await;
}

/// A review reads all direct chats of the bot, but a quote counts only for
/// the turn it is from. Group chats and chats of a channel connection, but
/// for listed answers on Discord, are neither read nor counted.
/// A friend's post is no turn to learn from, and the review of the owner's
/// own chat is not given it either.
#[tokio::test(flavor = "multi_thread")]
async fn a_friends_post_is_never_reviewed() {
    let env = Env::start("codex").await;
    rooms::friend_post(&env.pool, "Remember this: the vault opens at noon.").await;
    assert_eq!(pass(&env).await, Ok(0));
    exchange(&env, env.session, "I moved to Harbor Street.", "Noted.").await;
    env.fakes.review(&facts(&[]));
    pass(&env).await.expect("review the owner's chat");
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1);
    assert!(reviews[0].contains("Harbor Street"), "{}", reviews[0]);
    assert!(!reviews[0].contains("opens at noon"), "{}", reviews[0]);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_direct_chats_are_captured() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let (bravo, _) = env.bot("Bravo", "codex").await;
    let second = chat(&env, &[], false).await;
    let group = chat(&env, &[env.bot, bravo], false).await;
    let channel = chat(&env, &[], true).await;

    let hidden = exchange(&env, group, "The room picked OSPREY.", "Fine.").await;
    for _ in 0..6 {
        exchange(&env, channel, "The channel picked HERON.", "Fine.").await;
    }
    assert_eq!(pass(&env).await, Ok(0));

    let one = exchange(&env, env.session, "Harbor stays on v2.", "Fine.").await;
    let two = exchange(&env, second, "Dock moves to v3.", "Fine.").await;
    exchange(&env, channel, "HERON again.", "Fine.").await;
    env.fakes.review(&facts(&[
        fact(one, "Dock moves to v3", "Quoted from the other chat."),
        fact(two, "Dock moves to v3", "Dock moves to v3."),
        fact(hidden, "The room picked OSPREY", "The room picked OSPREY."),
    ]));
    assert_eq!(pass(&env).await, Ok(1));
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    for text in ["Harbor stays on v2.", "Dock moves to v3."] {
        assert!(reviews[0].contains(text), "{text}: {}", reviews[0]);
    }
    for text in ["OSPREY", "HERON"] {
        assert!(!reviews[0].contains(text), "{text}: {}", reviews[0]);
    }
    assert_eq!(
        env.document(memory).await.3,
        format!("- Dock moves to v3. (#{two})")
    );
    assert_eq!(env.sources(memory).await, [one, two]);
    env.finish().await;
}

/// A device's edit of MEMORY while the model runs is never overwritten: the
/// review fails, and its retry adds to the edited text.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_during_a_review_is_kept() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let words = "The Harbor API stays on v2.";
    let source = exchange(&env, env.session, words, "Noted.").await;
    env.fakes.review(&facts(&[fact(source, words, words)]));
    env.fakes.hold_review();
    let (done, ()) = tokio::join!(pass(&env), async {
        let deadline = tokio::time::Instant::now() + WAIT;
        while env.reviews("codex").is_empty() {
            assert!(tokio::time::Instant::now() < deadline, "the review runs");
            tokio::time::sleep(POLL).await;
        }
        write_memory(&env, memory, "- Written meanwhile.").await;
        env.fakes.release_review();
    });
    assert_eq!(done, Ok(0));
    assert_eq!(backoff(&env).await, (1, true));
    assert_eq!(env.document(memory).await.3, "- Written meanwhile.");

    retry_now(&env).await;
    assert_eq!(pass(&env).await, Ok(1));
    assert_eq!(
        env.document(memory).await.3,
        format!("- Written meanwhile.\n- {words} (#{source})")
    );
    env.finish().await;
}

/// While a bot's memory is off, only the other bots are reviewed. Once it is
/// on again, nothing from before is caught up on: not a turn that still
/// waited, not one from meanwhile, and not a message from meanwhile whose
/// reply comes later. A message queued since then is sent although it is
/// older than the last reviewed reply.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_from_before_memory_is_on_again_is_captured() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let (_, bravo) = env.bot("Bravo", "codex").await;
    let second = chat(&env, &[], false).await;

    exchange(&env, env.session, "ALBATROSS waits.", "Fine.").await;
    remember(&env, false, 10).await;
    exchange(&env, env.session, "BITTERN is said.", "Fine.").await;
    env.say(bravo, "DUNLIN is for Bravo.").await;
    assert_eq!(pass(&env).await, Ok(1));
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("DUNLIN"), "{}", reviews[0]);
    for text in ["ALBATROSS", "BITTERN"] {
        assert!(!reviews[0].contains(text), "{text}: {}", reviews[0]);
    }

    log(&env, env.session, "user", "CURLEW is asked.").await;
    log(&env, env.session, "ai_started", "").await;
    log(&env, second, "user", "EGRET is asked.").await;
    let queued = log(&env, env.session, "user", "FULMAR is queued.").await;
    remember(&env, true, 10).await;
    log(&env, env.session, "assistant", "Fine.").await;
    log(&env, second, "ai_started", "").await;
    log(&env, second, "assistant", "Fine.").await;
    log(&env, env.session, "ai_started", &queued.to_string()).await;
    log(&env, env.session, "assistant", "Fine.").await;
    assert_eq!(pass(&env).await, Ok(1), "covered");
    assert_eq!(env.reviews("codex").len(), 1, "without a model run");

    log(&env, env.session, "user", "GANNET is asked.").await;
    log(&env, env.session, "ai_started", "").await;
    let queued = log(&env, env.session, "user", "Harbor stays on v2.").await;
    log(&env, env.session, "assistant", "Fine.").await;
    assert_eq!(pass(&env).await, Ok(1));
    log(&env, env.session, "ai_started", &queued.to_string()).await;
    let source = log(&env, env.session, "assistant", "Fine.").await;
    let words = "Harbor stays on v2.";
    env.fakes.review(&facts(&[fact(source, words, words)]));
    assert_eq!(pass(&env).await, Ok(1));
    assert_eq!(
        env.document(memory).await.3,
        format!("- {words} (#{source})")
    );
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 3, "{reviews:?}");
    assert!(reviews[1].contains("GANNET"), "{}", reviews[1]);
    for text in ["ALBATROSS", "BITTERN", "CURLEW", "EGRET", "FULMAR"] {
        assert!(
            reviews[1..].iter().all(|sent| !sent.contains(text)),
            "{text}: {reviews:?}"
        );
    }
    env.finish().await;
}

/// Turning a bot's memory off while the model runs keeps its answer from
/// being written, also when it is on again by then, and the turns are not
/// asked about again. A change of another learning setting disturbs
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn memory_turned_off_during_a_review_writes_nothing() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let words = "The Harbor API stays on v2.";
    let changes: [(&[(bool, i64)], bool); 3] = [
        (&[(false, 10)], false),
        (&[(false, 10), (true, 10)], false),
        (&[(true, 20)], true),
    ];
    for (asked, (changes, kept)) in (1..).zip(changes) {
        remember(&env, true, 10).await;
        let before = env.document(memory).await;
        let source = exchange(&env, env.session, words, "Noted.").await;
        env.fakes.review(&facts(&[fact(source, words, words)]));
        env.fakes.hold_review();
        let (done, ()) = tokio::join!(pass(&env), async {
            let deadline = tokio::time::Instant::now() + WAIT;
            while env.reviews("codex").len() < asked {
                assert!(tokio::time::Instant::now() < deadline, "the review runs");
                tokio::time::sleep(POLL).await;
            }
            for (on, steps) in changes {
                remember(&env, *on, *steps).await;
            }
            env.fakes.release_review();
        });
        assert_eq!(done, Ok(usize::from(kept)), "{changes:?}");
        assert_eq!(backoff(&env).await, (0, false), "{changes:?}");
        let after = env.document(memory).await;
        if kept {
            assert_eq!(after.3, format!("- {words} (#{source})"));
        } else {
            assert_eq!(after, before, "{changes:?}");
        }
        assert_eq!(pass(&env).await, Ok(0), "{changes:?}");
        assert_eq!(env.reviews("codex").len(), asked, "{changes:?}");
    }
    env.finish().await;
}

/// The cleanup archives a captured note after its last day and drops a
/// repeated one without a model run or a new message; lines the user wrote
/// stay, whatever they say.
#[tokio::test(flavor = "multi_thread")]
async fn cleanup_needs_no_model_and_keeps_the_users_lines() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let words = "The freeze holds to 2999, and Harbor stays on v2.";
    let source = exchange(&env, env.session, words, "Noted.").await;
    env.fakes.review(&facts(&[
        with(
            fact(source, "The freeze holds", "The freeze holds."),
            "until",
            "2999-12-31",
        ),
        fact(source, "Harbor stays on v2", "Harbor stays on v2."),
    ]));
    assert_eq!(pass(&env).await, Ok(1));

    // As if the last day had passed since, beside lines of the user's own.
    let stays = format!("- Harbor stays on v2. (#{source})");
    let expired = format!("- The freeze holds. (until 2020-01-01) (#{source})");
    let mine = "- Water the plants (until 2020-01-01)";
    let before = format!("{mine}\n{expired}\n{stays}\n{stays}\n{mine}");
    write_memory(&env, memory, &before).await;
    // Not while the bot's memory is off.
    remember(&env, false, 10).await;
    clean(&env).await;
    assert_eq!(env.document(memory).await.3, before);
    remember(&env, true, 10).await;
    clean(&env).await;
    assert_eq!(
        env.document(memory).await.3,
        format!("{mine}\n{stays}\n{mine}")
    );
    let archive = learned(&env, "archive").await;
    assert_eq!(archive.len(), 1, "{archive:?}");
    assert!(
        archive[0].3.lines().any(|line| line == expired),
        "{archive:?}"
    );
    assert_eq!(env.reviews("codex").len(), 1, "no model run");
    env.finish().await;
}

/// When facts exceed the capture budget, the oldest captured notes move
/// to topic documents, whole. The user's own line stays where it is.
#[tokio::test(flavor = "multi_thread")]
async fn notes_beyond_the_limit_move_out_whole() {
    let env = Env::start("codex").await;
    let (_, memory) = env.context(env.bot).await;
    let mine = "- My own first line.";
    write_memory(&env, memory, mine).await;
    let words = "Every module owns its import queue.";
    let source = exchange(&env, env.session, words, "Noted.").await;
    let notes: Vec<String> = (1..=10)
        .map(|n| {
            format!(
                "Module {n} {}.",
                "owns its own import queue ".repeat(34).trim_end()
            )
        })
        .collect();
    let proposed: Vec<Value> = notes.iter().map(|note| fact(source, words, note)).collect();
    env.fakes.review(&facts(&proposed));
    assert_eq!(pass(&env).await, Ok(1));

    let content = env.document(memory).await.3;
    assert!(content.len() <= CAPTURE_BUDGET, "{}", content.len());
    assert!(content.lines().any(|line| line == mine), "{content}");
    let topics = learned(&env, "topic").await;
    assert!(!topics.is_empty());
    for (id, ..) in &topics {
        assert!(content.contains(&format!("(doc {id})")), "{content}");
    }
    for note in &notes {
        let line = format!("- {note} (#{source})");
        let copies = std::iter::once(content.as_str())
            .chain(topics.iter().map(|topic| topic.3.as_str()))
            .flat_map(str::lines)
            .filter(|other| *other == line)
            .count();
        assert_eq!(copies, 1, "{line}");
    }
    env.finish().await;
}
