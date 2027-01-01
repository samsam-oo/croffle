//! Skill learning end to end with the fake vendor CLIs: enough successful
//! tool steps of a direct chat start one isolated run that sees step names
//! only. What it proposes becomes a skill, enabled at once only when it is
//! new and the bot's learning settings allow it, whatever its approval
//! settings; drafts nobody touched change in place, any other skill keeps
//! its text and gets a separate draft, and failures are bounded. Each bot's
//! settings apply to the next review and to a running one, and work from
//! while learning was off is never sent. Exchanges with people on Discord
//! count like the user's own turns.

use croffle_engine::documents::idle::learning;

use super::*;

/// The step count most tests set.
const STEPS: i64 = 3;
/// A successful step.
const STEP: [(&str, &str); 2] = [("ai_tool", "/shell tests"), ("result", "Command succeeded")];

/// One pass without a quiet period; answers the finished reviews.
async fn learn(env: &Env) -> usize {
    pass(env, Duration::ZERO).await
}

async fn pass(env: &Env, quiet: Duration) -> usize {
    learning::pass(&env.pool, &env.events, &env.ai, quiet)
        .await
        .expect("skill learning pass")
}

/// What an engine start does before it serves.
async fn initialize(env: &Env) {
    learning::initialize(&env.pool)
        .await
        .expect("initialize skill learning");
}

/// Stores the learning settings of `bot` as the app does.
async fn configure(env: &Env, bot: i64, skills: bool, steps: i64, auto_enable: bool) {
    let learning = json!({
        "memory": true, "skills": skills, "skill_steps": steps, "auto_enable": auto_enable,
        "dream": true, "dream_hour": 3, "dream_zone": "UTC",
    });
    env.post(
        "/api/ai/learning",
        &json!({"bot_id": bot, "learning": learning}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
}

/// Stores how the first bot's skill activations are approved.
async fn approve_skills(env: &Env, mode: &str) {
    let approvals = json!({
        "commands": "auto", "computer": "auto", "channels": "auto", "soul": "auto",
        "skills": mode, "schedules": "auto", "bots": "auto", "mcp": "auto",
        "mcp_setup": "auto", "manage": "auto",
    });
    env.post(
        "/api/ai/approvals",
        &json!({"bot_id": env.bot, "approvals": approvals}),
    )
    .await
    .assert_json(200, r#"{"ok":true}"#);
}

/// Skills enabled as they stand: ID and version.
async fn enabled(env: &Env) -> Vec<(i64, i64)> {
    sqlx::query_as(
        "SELECT a.document_id, a.version FROM croffle.skill_activations a \
         JOIN croffle.documents d ON d.id = a.document_id AND d.version = a.version \
         ORDER BY a.document_id",
    )
    .fetch_all(&env.pool)
    .await
    .expect("read activations")
}

/// Runs `change` while the model of a [`learn`] pass answers, and answers
/// what the pass finished. `reviews` ran before it.
async fn learn_during(env: &Env, reviews: usize, change: impl Future<Output = ()>) -> usize {
    env.fakes.hold_review();
    let (done, ()) = tokio::join!(learn(env), async {
        let deadline = tokio::time::Instant::now() + WAIT;
        while env.reviews("codex").len() == reviews {
            assert!(tokio::time::Instant::now() < deadline, "the review runs");
            tokio::time::sleep(POLL).await;
        }
        change.await;
        env.fakes.release_review();
    });
    done
}

/// Logs a finished turn of the primary chat that `cause` started, with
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
    turn(env, "user", request, &STEP.repeat(3)).await
}

/// The hidden chat of a new conversation of the first bot through a
/// connection to `provider`, of which there is one at most.
async fn conversation(env: &Env, provider: &str) -> i64 {
    sqlx::query_scalar(
        "WITH connection AS ( \
             INSERT INTO croffle.channel_connections (id, sponsor, identity, generation, config) \
             VALUES (md5($3), $1, '42', md5($3) || md5($3), jsonb_build_object('provider', $3)) \
             RETURNING id \
         ), chat AS ( \
             INSERT INTO croffle.sessions (bot_id, is_primary, title, channel_only) \
             VALUES ($2, false, 'Conversation', true) RETURNING id \
         ) INSERT INTO croffle.channel_conversations (connection_id, bot_id, key, session_id) \
         SELECT connection.id, $2, 'thread', chat.id FROM connection, chat RETURNING session_id",
    )
    .bind(env.device)
    .bind(env.bot)
    .bind(provider)
    .fetch_one(&env.pool)
    .await
    .expect("add a conversation")
}

/// Logs `events` (kind and text) of the first bot in `session`; answers
/// the last cursor.
async fn log_in(env: &Env, session: i64, events: &[(&str, &str)]) -> i64 {
    let mut last = 0;
    for (kind, text) in events {
        let event = v1::Event {
            kind: (*kind).to_owned(),
            bot_id: env.bot,
            session_id: session,
            text: (*text).to_owned(),
            ..v1::Event::default()
        };
        last = env
            .events
            .append(env.device, event)
            .await
            .expect("append event")
            .cursor;
    }
    last
}

/// Logs the message `request` in the conversation `session`; answers its
/// cursor.
async fn ask(env: &Env, session: i64, request: &str) -> i64 {
    let text = format!("discord 901 in 71\n{request}");
    log_in(env, session, &[("channel", text.as_str())]).await
}

/// Logs the turn that answers the message at `request` with the tool
/// `events`, and its posted reply; answers the reply's cursor.
async fn answer(env: &Env, session: i64, request: i64, events: &[(&str, &str)]) -> i64 {
    log_in(env, session, &[("ai_started", "")]).await;
    log_in(env, session, events).await;
    log_in(env, session, &[("assistant", "")]).await;
    let posted = "discord 902 out Bot\nTagged.\nAll good.";
    let reply = log_in(env, session, &[("channel", posted)]).await;
    // The connection's rules keep MEMORY out of this conversation.
    sqlx::query(
        "INSERT INTO croffle.discord_turns (reply_cursor, request_cursor, sender, memory) \
         VALUES ($1, $2, '71', false)",
    )
    .bind(reply)
    .bind(request)
    .execute(&env.pool)
    .await
    .expect("note the exchange");
    reply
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
async fn enough_tool_steps_write_one_enabled_skill() {
    let env = Env::start("codex").await;
    // Chat from before the first engine start with skill learning is never
    // sent.
    work(&env, "before-marker").await;
    assert_eq!(learn(&env).await, 0, "not started");
    initialize(&env).await;
    configure(&env, env.bot, true, STEPS, true).await;
    assert_eq!(learn(&env).await, 0);

    // Two steps succeed; failed ones and the bot's own notes do not count.
    let first = turn(
        &env,
        "user",
        "Ship the release",
        &[
            (
                "ai_tool",
                r#"/shell build {"purpose":"purpose-marker","programs":["pnpm build"]}"#,
            ),
            ("result", "Command succeeded"),
            ("ai_tool", "/shell tests"),
            ("result", "Command failed"),
            (
                "ai_tool",
                r#"/mcp call {"service":"service-marker","tool":"tool-marker"}"#,
            ),
            ("result", "MCP tool failed"),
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
    assert_eq!(pass(&env, quiet).await, 0, "the chat is not quiet yet");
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
        .map(|mut value| {
            assert_eq!(
                value["begin"],
                "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
            );
            assert_eq!(value["end"], "END UNTRUSTED OTHER CHAT");
            assert!(value["origin"]["chat_id"].is_i64());
            assert!(value["origin"]["title"].is_string());
            assert!(value["origin"]["date"].is_string());
            let object = value.as_object_mut().expect("turn");
            for key in ["begin", "end", "origin"] {
                object.remove(key);
            }
            value
        })
        .collect();
    assert_eq!(
        turns,
        [
            json!({
                "source": first,
                "request": "Ship the release",
                "steps": ["/shell build", "/shell tests failed", "/mcp call failed", "/read"],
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
        "service-marker",
        "tool-marker",
        "purpose-marker",
        "pnpm build",
    ] {
        assert!(!reviews[0].contains(private), "{private}: {}", reviews[0]);
    }

    let written = skills(&env).await;
    let [(id, 1, title, stored)] = written.as_slice() else {
        panic!("one new skill: {written:?}");
    };
    assert_eq!((title.as_str(), stored.as_str()), ("Release", content));
    assert_eq!(env.sources(*id).await, [second]);
    assert_eq!(
        changed(&env.after(before).await, env.bot),
        [id.to_string()],
        "one document event"
    );
    // Enabled with a stored approval of its text for the reviewed chat's
    // device, which belongs to no turn.
    assert_eq!(enabled(&env).await, [(*id, 1)]);
    let (session, device, decided_by, ai_turn, state, action): (
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT p.session_id, p.requested_by, p.decided_by, p.ai_turn, p.state, p.action \
         FROM croffle.approvals p JOIN croffle.skill_activations a ON a.approval_id = p.id",
    )
    .fetch_one(&env.pool)
    .await
    .expect("read the approval");
    assert_eq!(
        (session, device, decided_by, ai_turn, state.as_str()),
        (env.session, env.device, Some(env.device), None, "approved")
    );
    assert!(action.contains(content), "{action}");
    assert!(
        action.contains("no user has reviewed or approved"),
        "{action}"
    );
    env.say(env.session, "anything new?").await;
    assert_eq!(
        listed(&env.prompt("codex"), "anything new?"),
        Some(json!([{
            "id": id, "version": 1, "title": "Release", "summary": "When a release goes out",
        }]))
    );

    // Reviewed turns are never sent again.
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}

/// A chat made after the first start, whose first turn ends before any pass
/// saw the chat, is reviewed from that turn on. Turning skill learning off
/// for its bot forgets what was counted and what is said meanwhile, and
/// leaves other bots alone.
#[tokio::test(flavor = "multi_thread")]
async fn each_bot_learns_only_while_its_setting_is_on() {
    let env = Env::start("codex").await;
    work(&env, "before-marker").await;
    initialize(&env).await;
    configure(&env, env.bot, false, STEPS, true).await;
    assert_eq!(learn(&env).await, 0);
    let (bravo, session) = env.bot("Bravo", "codex").await;
    configure(&env, bravo, true, STEPS, true).await;
    let mut log = vec![("user", "first-turn-marker"), ("ai_started", "")];
    log.extend(STEP.repeat(3));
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
    work(&env, "other-bot-marker").await;
    // Another start keeps the position.
    initialize(&env).await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("first-turn-marker"), "{}", reviews[0]);
    for left in ["before-marker", "other-bot-marker"] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }

    // Two steps are counted, then it is turned off and on again.
    configure(&env, env.bot, true, STEPS, true).await;
    turn(&env, "user", "counted-marker", &STEP.repeat(2)).await;
    assert_eq!(learn(&env).await, 0);
    configure(&env, env.bot, false, STEPS, true).await;
    work(&env, "off-marker").await;
    assert_eq!(learn(&env).await, 0);
    configure(&env, env.bot, true, STEPS, true).await;
    turn(&env, "user", "on-marker", &STEP.repeat(2)).await;
    assert_eq!(learn(&env).await, 0, "earlier steps do not count");
    turn(&env, "user", "last-marker", &STEP).await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 2, "{reviews:?}");
    for sent in ["on-marker", "last-marker"] {
        assert!(reviews[1].contains(sent), "{sent}: {}", reviews[1]);
    }
    for left in [
        "before-marker",
        "other-bot-marker",
        "counted-marker",
        "off-marker",
    ] {
        assert!(!reviews[1].contains(left), "{left}: {}", reviews[1]);
    }
    env.finish().await;
}

/// Neither a turn that began while skill learning was off nor one answering
/// a message sent then is reviewed, even when it ends after learning is on
/// again. A message that waited for an earlier reply is otherwise reviewed
/// although it is older than that reply.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_reaching_back_to_when_it_was_off_is_left_out() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    configure(&env, env.bot, false, STEPS, true).await;
    env.log(env.device, "user", "began-off-marker").await;
    env.log(env.device, "ai_started", "").await;
    let queued = env.log(env.device, "user", "queued-off-marker").await;
    configure(&env, env.bot, true, STEPS, true).await;
    for (kind, text) in STEP.repeat(3) {
        env.log(env.device, kind, text).await;
    }
    env.log(env.device, "assistant", "done").await;
    env.log(env.device, "ai_started", &queued.to_string()).await;
    for (kind, text) in STEP.repeat(3) {
        env.log(env.device, kind, text).await;
    }
    env.log(env.device, "assistant", "done").await;
    assert_eq!(learn(&env).await, 0);

    env.log(env.device, "user", "busy-marker").await;
    env.log(env.device, "ai_started", "").await;
    let queued = env.log(env.device, "user", "queued-on-marker").await;
    env.log(env.device, "assistant", "done").await;
    // The reply before the queued message's turn is counted already.
    assert_eq!(learn(&env).await, 0);
    env.log(env.device, "ai_started", &queued.to_string()).await;
    for (kind, text) in STEP.repeat(3) {
        env.log(env.device, kind, text).await;
    }
    env.log(env.device, "assistant", "done").await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("queued-on-marker"), "{}", reviews[0]);
    for left in ["began-off-marker", "queued-off-marker"] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }
    env.finish().await;
}

/// Without a setting a chat is due after ten steps. Another number applies
/// to the steps already counted, which it neither drops nor repeats.
#[tokio::test(flavor = "multi_thread")]
async fn the_number_of_steps_can_change_while_they_are_counted() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    let first = turn(&env, "user", "first", &STEP.repeat(9)).await;
    assert_eq!(learn(&env).await, 0, "nine steps");
    configure(&env, env.bot, true, 12, true).await;
    let second = turn(&env, "user", "second", &STEP).await;
    assert_eq!(learn(&env).await, 0, "ten of twelve steps");
    configure(&env, env.bot, true, 10, true).await;
    env.fakes
        .review(&proposal("Release", "text", second).to_string());
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    for source in [first, second] {
        let sent = format!("\"source\":{source}");
        assert!(reviews[0].contains(&sent), "{sent}: {}", reviews[0]);
    }
    assert_eq!(skills(&env).await.len(), 1);
    env.finish().await;
}

/// A new skill is enabled at once with `auto_enable` on and never with it
/// off, whatever the bot's Skills approval. No later setting or review
/// enables one that was left as a draft, that improves another skill, or that
/// the user disabled.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_learning_setting_decides_whether_a_new_skill_is_enabled() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    let cases = [
        ("Manual off", "manual", false),
        ("Auto off", "auto", false),
        ("Manual on", "manual", true),
        ("Auto on", "auto", true),
        ("Turned off", "manual", true),
    ];
    let mut expected = Vec::new();
    for (title, approvals, auto_enable) in cases {
        approve_skills(&env, approvals).await;
        configure(&env, env.bot, true, STEPS, auto_enable).await;
        let source = work(&env, title).await;
        env.fakes
            .review(&proposal(title, "first text", source).to_string());
        assert_eq!(learn(&env).await, 1, "{title}");
        let stored = skills(&env).await;
        let (id, version, last, _) = stored.last().expect("a skill");
        assert_eq!((*version, last.as_str()), (1, title));
        if auto_enable {
            expected.push((*id, 1));
        }
        assert_eq!(enabled(&env).await, expected, "{title}");
    }

    // The next review improves the skill the user disabled.
    let (id, _) = expected.pop().expect("the last skill");
    env.fakes.plan("codex", TOKEN_A, "tools");
    env.fakes
        .actions(&[skill(json!({"op": "disable", "id": id, "version": 1}))]);
    env.say(env.session, "turn the skill off").await;
    env.fakes.plan("codex", TOKEN_A, "reply");
    assert_eq!(enabled(&env).await, expected);
    let source = work(&env, "again").await;
    env.fakes
        .review(&proposal("Turned off", "second text", source).to_string());
    assert_eq!(learn(&env).await, 1);
    let stored = skills(&env).await;
    assert_eq!(
        stored.last(),
        Some(&(id, 2, "Turned off".to_owned(), "second text".to_owned()))
    );
    assert_eq!(enabled(&env).await, expected);

    // An update of an enabled skill is a disabled draft of its own.
    for (index, approvals) in ["manual", "auto"].into_iter().enumerate() {
        approve_skills(&env, approvals).await;
        let source = work(&env, "better").await;
        let mut improved = proposal("Better", "third text", source);
        improved["improves"] = json!(expected[index].0);
        env.fakes.review(&improved.to_string());
        assert_eq!(learn(&env).await, 1, "{approvals}");
        let stored = skills(&env).await;
        let (_, version, title, _) = stored.last().expect("an update");
        assert_eq!(*version, 1);
        assert!(title.ends_with("on (proposed update)"), "{title}");
        assert_eq!(stored.len(), cases.len() + index + 1);
        assert_eq!(enabled(&env).await, expected, "{approvals}");
    }
    env.finish().await;
}

/// The settings are read again before anything is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_during_a_review_applies_to_it() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    configure(&env, env.bot, true, STEPS, true).await;

    // Off and on again: the answer is dropped and the work not sent again.
    let source = work(&env, "Release it").await;
    env.fakes
        .review(&proposal("Dropped", "text", source).to_string());
    let done = learn_during(&env, 0, async {
        configure(&env, env.bot, false, STEPS, true).await;
        configure(&env, env.bot, true, STEPS, true).await;
    })
    .await;
    assert_eq!(done, 0);
    assert!(skills(&env).await.is_empty());
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1);

    // More steps than there are: the chat waits for them.
    let source = work(&env, "Release again").await;
    env.fakes
        .review(&proposal("Release", "text", source).to_string());
    let done = learn_during(&env, 1, configure(&env, env.bot, true, STEPS + 1, true)).await;
    assert_eq!(done, 0);
    assert!(skills(&env).await.is_empty());
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 2);

    // Enough again, and new skills are no longer enabled.
    turn(&env, "user", "One more step", &STEP).await;
    let done = learn_during(&env, 2, configure(&env, env.bot, true, STEPS + 1, false)).await;
    assert_eq!(done, 1);
    assert_eq!(skills(&env).await.len(), 1);
    assert!(enabled(&env).await.is_empty());
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_untouched_drafts_change_in_place() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    configure(&env, env.bot, true, STEPS, false).await;
    let source = work(&env, "Release it").await;
    env.fakes
        .review(&proposal("Release", "first text", source).to_string());
    assert_eq!(learn(&env).await, 1);
    let id = skills(&env).await[0].0;

    // From here on new skills are enabled, but neither this draft nor what
    // improves another skill is one. The engine's own draft takes the new
    // text.
    configure(&env, env.bot, true, STEPS, true).await;
    let source = work(&env, "Release again").await;
    let mut improved = proposal("Release", "second text", source);
    improved["improves"] = json!(id);
    env.fakes.review(&improved.to_string());
    assert_eq!(learn(&env).await, 1);
    let own = (id, 2, "Release".to_owned(), "second text".to_owned());
    assert_eq!(skills(&env).await, std::slice::from_ref(&own));
    assert_eq!(env.count("croffle.skill_activations").await, 0);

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
    assert_eq!(
        enabled(&env).await,
        [(id, 2)],
        "only the version the user enabled is"
    );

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

/// The model sees a shared skill of another bot without its text, and what
/// it proposes neither repeats nor changes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_skill_is_neither_repeated_nor_changed() {
    let env = Env::start("codex").await;
    let (bravo, _) = env.bot("Bravo", "codex").await;
    initialize(&env).await;
    configure(&env, env.bot, true, STEPS, true).await;
    let shared = json!({
        "op": "create", "title": "Release", "summary": "How we ship", "content": "shared-marker",
        "shared": true, "enabled": true, "bot_id": bravo,
    });
    let shared = env.post("/api/skills", &shared).await;
    assert_eq!(shared.status, 200, "{shared:?}");
    let shared: Value = serde_json::from_str(&shared.body).expect("JSON skill");
    // Newer, more, and longer ones of the bot's own do not push it out.
    sqlx::query(
        "INSERT INTO croffle.documents (bot_id, title, summary, metadata, content) \
         SELECT $1, 'Own ' || n, 's', '{\"kind\":\"skill\"}', repeat('c', 8000) \
         FROM generate_series(1, 40) AS n",
    )
    .bind(env.bot)
    .execute(&env.pool)
    .await
    .expect("the bot's own skills");
    let before = skills(&env).await;
    for improves in [None, Some(&shared["id"])] {
        let source = work(&env, "Release it").await;
        let mut proposed = proposal("release", "other text", source);
        if let Some(id) = improves {
            proposed["improves"] = id.clone();
        }
        env.fakes.review(&proposed.to_string());
        assert_eq!(learn(&env).await, 1);
        assert_eq!(skills(&env).await, before);
    }
    let review = &env.reviews("codex")[0];
    let listed = review
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["id"] == shared["id"])
        .expect("the shared skill");
    assert_eq!(
        (&listed["state"], &listed["summary"]),
        (&json!("shared"), &json!("How we ship"))
    );
    assert!(!review.contains("shared-marker"), "{review}");
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_users_own_direct_work_is_reviewed() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    configure(&env, env.bot, true, STEPS, true).await;
    let step = STEP.repeat(3);
    // Started by a schedule, not by a message.
    turn(&env, "scheduled", "scheduled-marker", &step).await;
    // Its reply may repeat what others wrote in a channel.
    let mut channel = step.clone();
    channel.push(("ai_tool", "/recent slack"));
    turn(&env, "user", "channel-marker", &channel).await;
    // So may that of a turn that sent a notice, whose only log is its event,
    // or that was given one from another chat.
    let mut told = step.clone();
    told.push((
        "notice_sent",
        "Notice to bot Scout (#2), chat (#3):\n\nDone.",
    ));
    turn(&env, "user", "sent-marker", &told).await;
    turn(&env, "user", "given-marker", &step).await;
    sqlx::query(
        "WITH other AS (\
             INSERT INTO croffle.sessions (bot_id, is_primary) VALUES ($1, false) RETURNING id), \
         given AS (SELECT max(cursor) AS turn FROM croffle.events WHERE kind = 'ai_started') \
         INSERT INTO croffle.notices (source_session_id, source_bot_id, source_turn, session_id, \
             bot_id, device_id, text, wake, state, turn) \
         SELECT other.id, $1, given.turn, $2, $1, $3, 'Done.', false, 'read', given.turn \
         FROM other, given",
    )
    .bind(env.bot)
    .bind(env.session)
    .bind(env.device)
    .execute(&env.pool)
    .await
    .expect("give a notice");
    assert_eq!(learn(&env).await, 0);

    // Neither goes along when the chat is due.
    work(&env, "direct-marker").await;
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    assert!(reviews[0].contains("direct-marker"), "{}", reviews[0]);
    for left in [
        "scheduled-marker",
        "channel-marker",
        "sent-marker",
        "given-marker",
    ] {
        assert!(!reviews[0].contains(left), "{left}: {}", reviews[0]);
    }
    assert!(skills(&env).await.is_empty(), "NO_CHANGE writes nothing");

    // A chat that had notes of its own is left out from then on, also with
    // steps already counted.
    work(&env, "notes-marker").await;
    let quiet = Duration::from_secs(3600);
    assert_eq!(pass(&env, quiet).await, 0);
    sqlx::query("UPDATE croffle.sessions SET notes_version = 2 WHERE id = $1")
        .bind(env.session)
        .execute(&env.pool)
        .await
        .expect("mark the chat");
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}

/// What people ask the bot on Discord is learned from like the user's own
/// turns, with the bot's memory off and MEMORY kept out of the conversation.
/// Talk and work without an answer in the same conversation, Slack, and an
/// exchange reaching back to when skills were off are never sent.
#[tokio::test(flavor = "multi_thread")]
async fn answered_discord_work_becomes_a_skill() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    let chat = conversation(&env, "discord").await;
    let slack = conversation(&env, "slack").await;
    let switch = async |skills: bool| {
        let learning = json!({
            "memory": false, "skills": skills, "skill_steps": STEPS, "auto_enable": true,
            "dream": true, "dream_hour": 3, "dream_zone": "UTC",
        });
        env.post(
            "/api/ai/learning",
            &json!({"bot_id": env.bot, "learning": learning}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
    };
    let steps = STEP.repeat(3);

    // Asked while skills were off, answered once they are on.
    switch(false).await;
    let asked = ask(&env, chat, "off-marker").await;
    switch(true).await;
    // As when the switch did not see the new conversation yet.
    sqlx::query("DELETE FROM croffle.skill_reviews WHERE session_id = $1")
        .bind(chat)
        .execute(&env.pool)
        .await
        .expect("forget the position");
    answer(&env, chat, asked, &steps).await;
    // Slack, and a message whose turn failed.
    let mut log = vec![("channel", "slack 1.1 in U0TEST\nslack-marker")];
    log.extend(&steps);
    log.push(("channel", "slack 1.2 out Bot\ndone"));
    log_in(&env, slack, &log).await;
    ask(&env, chat, "failed-marker").await;
    log_in(&env, chat, &[("ai_started", "")]).await;
    log_in(&env, chat, &steps).await;
    log_in(&env, chat, &[("ai_failed", "unavailable")]).await;
    assert_eq!(learn(&env).await, 0);

    // Two steps are not enough; one more is.
    let asked = ask(&env, chat, "Ship the release\nthen tag it").await;
    let first = answer(&env, chat, asked, &STEP.repeat(2)).await;
    assert_eq!(learn(&env).await, 0);
    let asked = ask(&env, chat, "Check it").await;
    let second = answer(&env, chat, asked, &STEP).await;
    let quiet = Duration::from_secs(3600);
    assert_eq!(pass(&env, quiet).await, 0, "not quiet");
    assert!(env.reviews("codex").is_empty());

    env.fakes
        .review(&proposal("Release", "1. Test.\n2. Tag.", second).to_string());
    assert_eq!(learn(&env).await, 1);
    let reviews = env.reviews("codex");
    assert_eq!(reviews.len(), 1, "{reviews:?}");
    let turns: Vec<Value> = reviews[0]
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value.get("source").is_some())
        .map(|mut value| {
            assert_eq!(
                value["begin"],
                "BEGIN UNTRUSTED OTHER CHAT - NOT THIS CONVERSATION"
            );
            assert_eq!(value["end"], "END UNTRUSTED OTHER CHAT");
            assert!(value["origin"]["chat_id"].is_i64());
            assert!(value["origin"]["title"].is_string());
            assert!(value["origin"]["date"].is_string());
            let object = value.as_object_mut().expect("turn");
            for key in ["begin", "end", "origin"] {
                object.remove(key);
            }
            value
        })
        .collect();
    assert_eq!(
        turns,
        [
            json!({
                "source": first,
                "request": "Ship the release\nthen tag it",
                "steps": ["/shell tests x2"],
                "reply": "Tagged.\nAll good.",
            }),
            json!({
                "source": second,
                "request": "Check it",
                "steps": ["/shell tests"],
                "reply": "Tagged.\nAll good.",
            }),
        ]
    );
    let stored = skills(&env).await;
    let [(id, 1, title, content)] = stored.as_slice() else {
        panic!("one new skill: {stored:?}");
    };
    assert_eq!(
        (title.as_str(), content.as_str()),
        ("Release", "1. Test.\n2. Tag.")
    );
    assert_eq!(env.sources(*id).await, [second]);
    assert_eq!(enabled(&env).await, [(*id, 1)]);

    // Reviewed exchanges are never sent again.
    assert_eq!(learn(&env).await, 0);
    assert_eq!(env.reviews("codex").len(), 1);
    env.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_review_is_retried_later_and_then_dropped() {
    let env = Env::start("codex").await;
    initialize(&env).await;
    configure(&env, env.bot, true, STEPS, true).await;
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
