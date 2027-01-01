//! `/room call`: the one bot that alone answers a user's message, or alone
//! takes an automatic turn, brings other members in without a mention. They
//! start as one batch once its reply is stored, each once, and see the message
//! or prompt and that reply; every other turn, and a caller without a stored
//! reply, brings in nobody. A message naming nobody is the lead's from the
//! start, at no extra run.

use croffle_engine::chat::schedule::{self, PROMPT_PREFIX};

use super::*;

/// What only the prompt of a lead answering a message naming nobody says.
const LEAD: &str = "names nobody, so it comes to you as the lead of this group";

impl Env {
    /// Adds a Codex account signed in with `token`.
    async fn codex_account(&self, token: &str) -> i64 {
        let response = self
            .post(
                "/api/ai/accounts",
                &json!({"provider": "codex", "label": "Codex"}),
            )
            .await;
        assert_eq!(response.status, 201, "{response:?}");
        let account = serde_json::from_str::<Value>(&response.body).expect("JSON")["id"]
            .as_i64()
            .expect("numeric account ID");
        let dir: String = sqlx::query_scalar("SELECT dir FROM croffle.ai_accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&self.pool)
            .await
            .expect("read account directory");
        self.fakes.sign_in("codex", &dir, token);
        account
    }

    /// The account of the one saved step of `bot`.
    async fn saved_account(&self, bot: i64) -> i64 {
        croffle_engine::ai::data::choices(&self.pool, bot)
            .await
            .expect("saved steps")[0]
            .account_id
    }

    /// Schedules the prompt `body` of `bot` in `room`, due now, that repeats
    /// as `recurrence` says and opens a chat for each run with `new_chat`.
    async fn due(&self, room: i64, bot: i64, body: &str, recurrence: &str, new_chat: bool) -> i64 {
        sqlx::query_scalar(
            "WITH a AS (\
                 INSERT INTO croffle.approvals \
                     (session_id, requested_by, action, state, decided_by, decided_at) \
                 VALUES ($1, $2, '/schedule', 'approved', $2, now()) RETURNING id) \
             INSERT INTO croffle.schedules (session_id, device_id, approval_id, kind, body, \
                 due_at, zone, recurrence, local_time, bot_id, new_chat) \
             SELECT $1, $2, a.id, 'prompt', $4, now() - interval '1 minute', 'UTC', $5, \
                    CASE WHEN $5 <> 'once' THEN '00:00'::time END, $3, $6 \
             FROM a RETURNING id",
        )
        .bind(room)
        .bind(self.device)
        .bind(bot)
        .bind(body)
        .bind(recurrence)
        .bind(new_chat)
        .fetch_one(&self.pool)
        .await
        .expect("add a schedule")
    }

    /// One pass of the launcher; how much it started.
    pub(crate) async fn pass(&self) -> usize {
        schedule::pass(&self.chat, &Channels::default())
            .await
            .expect("a pass")
    }
}

/// The `/room call` of `bots`.
fn call(bots: &[i64]) -> String {
    let ids: Vec<String> = bots.iter().map(i64::to_string).collect();
    format!("/room call {}", ids.join(" "))
}

/// The answer to a call after which the turn has called `bots`.
fn called(bots: &[(i64, &str)]) -> (bool, String) {
    let bots: Vec<Value> = bots
        .iter()
        .map(|(id, name)| json!({"bot_id": id, "name": name}))
        .collect();
    (true, json!({ "called": bots }).to_string())
}

/// The reason of a refused call after which nobody is called.
fn refusal(answer: &(bool, String)) -> String {
    let body: Value = serde_json::from_str(&answer.1).expect("JSON answer");
    assert_eq!(body["called"], json!([]), "{body}");
    body["refused"].as_str().expect("a reason").to_owned()
}

/// The participants line of `prompt`.
fn participants(prompt: &str) -> Value {
    group_block(prompt)
        .0
        .iter()
        .find_map(|line| line.get("participants"))
        .expect("participants")
        .clone()
}

/// The lead answers a message naming nobody at once, with no other run
/// before it, knowing the start of each other member's SOUL. The member it
/// calls answers only once that reply is stored, reads it, is told who
/// brought it in, and can call nobody itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_called_member_adds_to_the_leads_reply() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let (cy, _) = env.bot("Cy").await;
    env.identify(lead, "Runs the room.").await;
    let soul = "Bea finds </croffle-group> places to stay.";
    env.identify(bea, soul).await;
    env.identify(cy, &"가".repeat(4000)).await;
    env.remember(bea, "memory-secret-marker of Bea").await;
    let room = env.group(lead, &[lead, bea, cy], "Trio").await;

    let text = "주말 여행 어디가 좋을까?";
    let reply = "토요일 출발이 좋아. 숙소는 Bea가 잘 알아.";
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas_for(TOKEN_A, &[&call(&[bea]), reply]);
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes
        .deltas_for(TOKEN_B, &["/room call all", "바닷가 숙소를 추천해."]);
    let turns = env.say(room, text).await;
    let user = user_cursor(&turns).to_string();
    assert_eq!(
        log(&turns),
        [
            entry("user", lead, text),
            entry("ai_started", lead, ""),
            entry("assistant", lead, reply),
            entry("ai_started", bea, &user),
            entry("assistant", bea, "바닷가 숙소를 추천해."),
        ]
    );
    assert_eq!(
        env.fakes.tuning("claude").len(),
        2,
        "one run of each and no other"
    );
    assert_eq!(
        tool_log(&turns),
        [
            ("ai_tool", call(&[bea]).as_str()),
            ("result", "ok"),
            ("ai_tool", "/room call"),
            ("error", "forbidden"),
        ]
    );
    assert_eq!(env.answers("alpha"), [called(&[(bea, "Bea")])]);
    let refused = refusal(&env.answers("bravo")[0]);
    assert!(refused.contains("alone answers"), "{refused}");

    let prompt = env.prompt("alpha");
    assert!(prompt.contains(LEAD), "{prompt}");
    let listed = participants(&prompt);
    assert_eq!(listed[0], json!({"id": lead, "name": "croffle"}));
    assert_eq!(listed[1], json!({"id": bea, "name": "Bea", "soul": soul}));
    let excerpt = listed[2]["soul"].as_str().expect("Cy's SOUL");
    assert!(
        excerpt.ends_with('…') && excerpt.len() <= 480,
        "bounded: {excerpt}"
    );
    assert!(!prompt.contains("memory-secret-marker"), "{prompt}");

    let prompt = env.prompt("bravo");
    let (lines, asked) = group_block(&prompt);
    assert_eq!(asked, text);
    assert_eq!(transcript(&lines), [said("croffle", reply)]);
    assert!(prompt.contains(&asked_by(lead)), "{prompt}");
    assert!(prompt.contains("brought you in"), "{prompt}");
    assert_eq!(
        participants(&prompt),
        json!([
            {"id": lead, "name": "croffle"},
            {"id": bea, "name": "Bea"},
            {"id": cy, "name": "Cy"},
        ]),
        "only a turn that may call gets the others' SOULs"
    );
    env.finish().await;
}

/// Calls of one turn add up and start one batch, in call order after the
/// members the reply itself asks, each member once; `all` is everyone but
/// the caller, and a member addressed alone calls like the lead.
#[tokio::test(flavor = "multi_thread")]
async fn several_called_members_answer_as_one_batch() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let (cy, _) = env.bot_with("Cy", TOKEN_B).await;
    let (di, _) = env.bot_with("Di", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea, cy, di], "Crew").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    let mine = "나는 일정부터 볼게.";
    let asking = "@Bea 숙소는 어때?";
    for (calls, reply, batch) in [
        (vec![call(&[cy]), call(&[bea, cy])], mine, vec![cy, bea]),
        (vec!["/room call all".to_owned()], mine, vec![bea, cy, di]),
        (vec![call(&[di, bea])], asking, vec![bea, di]),
        (vec![call(&[bea])], asking, vec![bea]),
    ] {
        let mut pieces: Vec<&str> = calls.iter().map(String::as_str).collect();
        pieces.push(reply);
        env.fakes.deltas_for(TOKEN_A, &pieces);
        env.fakes.forget_runs();
        let turns = env.say(room, "다들 어떻게 생각해?").await;
        let user = user_cursor(&turns).to_string();
        let mut started = vec![(lead, String::new())];
        started.extend(batch.iter().map(|bot| (*bot, user.clone())));
        assert_eq!(starts(&turns), started, "{calls:?}");
        // All of the batch started after the caller's reply and before any
        // of its own replies.
        let kinds: Vec<String> = log(&turns).into_iter().map(|(kind, ..)| kind).collect();
        let mut expected = vec!["user", "ai_started", "assistant"];
        expected.extend(vec!["ai_started"; batch.len()]);
        expected.extend(vec!["assistant"; batch.len()]);
        assert_eq!(kinds, expected, "{calls:?}");
        for bot in &batch {
            let (prompt, _) = env.run_of(*bot);
            assert_eq!(
                transcript(&group_block(&prompt).0).last(),
                Some(&said("croffle", reply)),
                "{prompt}"
            );
            // Only the first may act on what the reply gives nobody.
            let role = if batch.len() == 1 {
                "what its reply leaves to you is yours".to_owned()
            } else if *bot == batch[0] {
                "leaves to you, or to nobody by name, is yours".to_owned()
            } else {
                format!("leaves to nobody by name is for bot_id {}", batch[0])
            };
            assert!(prompt.contains(&role), "{role}: {prompt}");
        }
    }
    let answers = env.answers("alpha");
    assert_eq!(
        answers[..3],
        [
            called(&[(cy, "Cy")]),
            called(&[(cy, "Cy"), (bea, "Bea")]),
            called(&[(bea, "Bea"), (cy, "Cy"), (di, "Di")]),
        ]
    );

    env.fakes.plan("claude", TOKEN_A, "reply");
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes.deltas_for(TOKEN_B, &[&call(&[lead]), mine]);
    let turns = env.say(room, "@Bea 일정 좀 봐줘").await;
    let user = user_cursor(&turns).to_string();
    assert_eq!(starts(&turns), [(bea, String::new()), (lead, user)]);
    env.finish().await;
}

/// Every member answers on its own saved account and model, of another
/// provider too, never on the caller's; a model choice for the message is
/// refused and runs nobody.
#[tokio::test(flavor = "multi_thread")]
async fn called_members_answer_with_their_own_saved_models() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let (cy, _) = env.bot("Cy").await;
    let codex = env.codex_account(TOKEN_A).await;
    for (bot, provider, account, model) in [
        (
            lead,
            "claude",
            env.saved_account(lead).await,
            "claude-fake-lead",
        ),
        (
            bea,
            "claude",
            env.saved_account(bea).await,
            "claude-fake-bea",
        ),
        (cy, "codex", codex, "gpt-fake-cy"),
    ] {
        env.post(
            "/api/ai/settings",
            &json!({"bot_id": bot, "steps": [
                {"provider": provider, "account_id": account, "model": model}
            ]}),
        )
        .await
        .assert_json(200, r#"{"ok":true}"#);
    }
    let room = env.group(lead, &[lead, bea, cy], "Trio").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes
        .deltas_for(TOKEN_A, &[&call(&[bea, cy]), "나는 일정부터 볼게."]);

    let chosen = ModelOverride::new("claude", "claude-fake-once", Some("low"), false, None, None)
        .expect("valid override");
    let text = "다들 어떻게 생각해?";
    let start = env.latest().await;
    let refused = env
        .chat
        .send(env.device, room, text, Some(&chosen), &Channels::default())
        .await;
    assert_eq!(refused, Err(Fault::Invalid));
    assert_eq!(env.latest().await, start, "nothing stored");

    let turns = env.say(room, text).await;
    let user = user_cursor(&turns).to_string();
    assert_eq!(
        starts(&turns),
        [(lead, String::new()), (bea, user.clone()), (cy, user)]
    );
    assert_eq!(of_kind(&turns, "assistant").len(), 3, "{turns:?}");
    assert_eq!(
        env.fakes.tuning("claude"),
        ["alpha claude-fake-lead - -", "bravo claude-fake-bea - -"]
    );
    assert_eq!(env.fakes.tuning("codex"), ["alpha gpt-fake-cy - -"]);
    env.finish().await;
}

/// A call that names anyone but other members calls nobody at all, and so
/// does any call in a direct chat or by members answering together; each
/// answers its reason and is logged without what it named.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_is_not_allowed_is_refused_with_its_reason() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot("Bea").await;
    let (outsider, _) = env.bot("Outsider").await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    let alone = "누가 할래?";
    let direct = env.session;
    for (session, text, action, code, reason) in [
        (
            room,
            alone,
            call(&[outsider]),
            "invalid",
            "is no participant",
        ),
        (
            room,
            alone,
            call(&[bea, outsider]),
            "invalid",
            "is no participant",
        ),
        (room, alone, call(&[bea, lead]), "invalid", "is you"),
        (
            room,
            alone,
            "/room call Bea".to_owned(),
            "invalid",
            "Give the ids",
        ),
        (direct, alone, call(&[bea]), "forbidden", "direct chat"),
        (
            room,
            "@Bea @croffle 같이",
            "/room call all".to_owned(),
            "forbidden",
            "alone answers",
        ),
    ] {
        env.fakes.deltas_for(TOKEN_A, &[&action, "내가 할게."]);
        let turns = env.say(session, text).await;
        let answering = if text == alone { 1 } else { 2 };
        assert_eq!(starts(&turns).len(), answering, "{action}: {turns:?}");
        assert_eq!(ending(&turns), "assistant", "{action}: {turns:?}");
        let logged = tool_log(&turns);
        assert_eq!(logged.len(), 2 * answering, "{action}: {logged:?}");
        for (kind, text) in logged {
            let expected = if kind == "ai_tool" {
                "/room call"
            } else {
                code
            };
            assert_eq!(text, expected, "{action}");
        }
        let answers = env.answers("alpha");
        assert_eq!(answers.len(), answering, "{action}");
        for answer in &answers {
            let refused = refusal(answer);
            assert!(refused.contains(reason), "{action}: {refused}");
        }
    }
    env.finish().await;
}

/// A caller whose reply fails or is stopped, or whose device is revoked,
/// brings in nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_caller_without_a_stored_reply_brings_in_nobody() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    let call = call(&[bea]);
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas_for(TOKEN_A, &[&call, SHAPED]);
    let turns = env.say(room, "누가 할래?").await;
    assert_eq!(ending(&turns), "ai_failed", "{turns:?}");
    assert_eq!(starts(&turns), [(lead, String::new())], "{turns:?}");
    assert_eq!(env.answers("alpha"), [called(&[(bea, "Bea")])]);

    // The call is made; the next one waits for a decision.
    crate::support::approvals::store_approvals(&env.pool, env.device, lead, &["commands"]).await;
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[call, RISKY.to_owned()]);
    for revoked in [false, true] {
        let start = env.latest().await;
        let task = env.queue(room, "누가 할래?");
        let waiting = env
            .wait_until(start, room, |events| {
                !of_kind(events, "approval_requested").is_empty()
            })
            .await;
        let turn = of_kind(&waiting, "ai_started")[0].cursor;
        let (outcome, ended) = if revoked {
            env.auth.revoke(env.device).await.expect("revoke device");
            (Err(Fault::Unauthorized), "ai_failed")
        } else {
            let cancelled = env.chat.cancel(env.device, room, turn).await;
            assert_eq!(cancelled, Ok(()));
            (Ok(()), "ai_cancelled")
        };
        assert_eq!(task.await.expect("join"), outcome);
        let turns = in_session(env.after(start).await, room);
        assert_eq!(ending(&turns), ended, "{turns:?}");
        assert_eq!(starts(&turns), [(lead, String::new())], "{turns:?}");
    }
    assert_eq!(env.fakes.record("turn-claude-bravo"), "", "Bea never ran");
    env.finish().await;
}

/// A message naming nobody steers the lead's running reply, and the member
/// that reply calls reads it as part of the user's message. While another
/// member answers, it waits for the lead's own turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_naming_nobody_steers_only_the_lead_and_reaches_the_called() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    env.fakes.plan("claude", TOKEN_A, "steer");
    env.fakes.action(&call(&[bea]));
    let start = env.latest().await;
    let first = env.queue(room, "여행 계획 짜 줘");
    env.wait_until(start, room, |events| {
        !of_kind(events, "ai_delta").is_empty()
    })
    .await;
    let second = env.queue(room, "바다 쪽으로");
    for task in [first, second] {
        assert_eq!(task.await.expect("join"), Ok(()));
    }
    let turns = in_session(env.after(start).await, room);
    let user = user_cursor(&turns).to_string();
    assert_eq!(of_kind(&turns, "ai_steered").len(), 1, "{turns:?}");
    assert_eq!(starts(&turns), [(lead, String::new()), (bea, user.clone())]);
    let prompt = env.prompt("bravo");
    let (lines, asked) = group_block(&prompt);
    assert_eq!(asked, "여행 계획 짜 줘");
    assert_eq!(
        transcript(&lines),
        [
            said("user", "바다 쪽으로"),
            said("croffle", "held 😀 steered"),
        ]
    );
    let more = format!("quoted user messages with an id above {user} came");
    assert!(prompt.contains(&more), "{prompt}");

    env.fakes.plan("claude", TOKEN_A, "reply");
    env.fakes.plan("claude", TOKEN_B, "gate");
    let start = env.latest().await;
    let first = env.queue(room, "@Bea 숙소 좀 찾아줘");
    env.wait_until(start, room, |events| {
        !of_kind(events, "ai_delta").is_empty()
    })
    .await;
    let second = env.queue(room, "그리고 하나 더");
    env.wait_until(start, room, |events| of_kind(events, "user").len() == 2)
        .await;
    env.fakes.open_gate();
    for task in [first, second] {
        assert_eq!(task.await.expect("join"), Ok(()));
    }
    let turns = in_session(env.after(start).await, room);
    let next = of_kind(&turns, "user")[1].cursor.to_string();
    assert!(of_kind(&turns, "ai_steered").is_empty(), "{turns:?}");
    assert_eq!(starts(&turns), [(bea, String::new()), (lead, next)]);
    env.finish().await;
}

/// An automatic turn of a member brings others in like the answer to a
/// message does, by call or by its reply: they answer the same prompt after
/// its reply, once, and can bring in nobody. Their place among automatic
/// turns is the caller's.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_turn_brings_members_in_once() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let (cy, _) = env.bot("Cy").await;
    let soul = "Bea knows places to stay.";
    env.identify(bea, soul).await;
    let room = env.group(lead, &[lead, bea, cy], "Trio").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes
        .deltas_for(TOKEN_B, &["/room call all", "@Cy 너는 어때?"]);
    let body = "주말 계획을 정리해.";
    let mine = "일정은 내가 정리했어.";
    let asking = "@Bea 숙소는 어때?";
    for (pieces, reply) in [
        (vec![call(&[bea]), mine.to_owned()], mine),
        (vec![asking.to_owned()], asking),
    ] {
        let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
        env.fakes.deltas_for(TOKEN_A, &pieces);
        env.due(room, lead, body, "once", false).await;
        let start = env.latest().await;
        assert_eq!(env.pass().await, 1);
        let turns = in_session(env.after(start).await, room);
        let scheduled = of_kind(&turns, "scheduled");
        assert_eq!(scheduled.len(), 1, "{turns:?}");
        let cause = scheduled[0].cursor.to_string();
        assert_eq!(
            log(&turns),
            [
                entry("ai_started", lead, &cause),
                entry("assistant", lead, reply),
                entry("ai_started", bea, &cause),
                entry("assistant", bea, "@Cy 너는 어때?"),
            ]
        );

        let prompt = env.prompt("alpha");
        assert!(prompt.contains("Croffle started it on its own"), "{prompt}");
        assert_eq!(
            participants(&prompt)[1],
            json!({"id": bea, "name": "Bea", "soul": soul})
        );
        let prompt = env.prompt("bravo");
        let (lines, asked) = group_block(&prompt);
        assert_eq!(asked, format!("{PROMPT_PREFIX}{body}"));
        assert_eq!(transcript(&lines).last(), Some(&said("croffle", reply)));
        assert!(prompt.contains(&asked_by(lead)), "{prompt}");
        assert!(prompt.contains("This turn: Croffle's note"), "{prompt}");
        assert!(refusal(&env.answers("bravo")[0]).contains("alone answers"));

        let started: Vec<i64> = of_kind(&turns, "ai_started")
            .iter()
            .map(|event| event.cursor)
            .collect();
        let places: Vec<(i64, i64, i16)> = sqlx::query_as(
            "SELECT turn, root, depth FROM croffle.turn_chains WHERE turn = ANY ($1) \
             ORDER BY turn",
        )
        .bind(&started)
        .fetch_all(&env.pool)
        .await
        .expect("read the chain");
        assert_eq!(
            places,
            [(started[0], started[0], 1), (started[1], started[0], 1)]
        );
        assert_eq!(env.pass().await, 0, "nothing goes on");
    }

    // What a person starts has no place, whoever is brought in.
    env.say(room, "어때?").await;
    let places: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.turn_chains")
        .fetch_one(&env.pool)
        .await
        .expect("count places");
    assert_eq!(places, 4);
    env.finish().await;
}

/// A run in a chat of its own lasts until the members it brought in have
/// answered: the next one waits for them too.
#[tokio::test(flavor = "multi_thread")]
async fn the_next_run_waits_for_the_members_of_the_last_one() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    env.fakes.plan("claude", TOKEN_A, "deltas");
    env.fakes.deltas_for(TOKEN_A, &["@Bea 숙소는 어때?"]);
    env.fakes.plan("claude", TOKEN_B, "gate");
    let id = env.due(room, lead, "계획해.", "daily", true).await;
    let start = env.latest().await;
    let chat = env.chat.clone();
    let first = tokio::spawn(async move { schedule::pass(&chat, &Channels::default()).await });
    let deadline = tokio::time::Instant::now() + WAIT;
    while starts(&env.after(start).await).len() < 2 {
        assert!(tokio::time::Instant::now() < deadline, "Bea answers");
        tokio::time::sleep(POLL).await;
    }
    sqlx::query("UPDATE croffle.schedules SET due_at = now() - interval '1 minute' WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .expect("make it due");
    assert_eq!(env.pass().await, 0, "Bea still answers");
    env.fakes.open_gate();
    assert_eq!(first.await.expect("join"), Ok(1));
    assert_eq!(env.pass().await, 1);
    let answering: Vec<i64> = starts(&env.after(start).await)
        .into_iter()
        .map(|(bot, _)| bot)
        .collect();
    assert_eq!(answering, [lead, bea, lead, bea]);
    env.finish().await;
}

/// A bot that has nothing to say leaves the answers of the others alone,
/// whether they were asked with it or called by it.
#[tokio::test(flavor = "multi_thread")]
async fn a_silent_member_does_not_silence_the_others() {
    let env = Env::start().await;
    let lead = env.bot;
    let (bea, _) = env.bot_with("Bea", TOKEN_B).await;
    let room = env.group(lead, &[lead, bea], "Pair").await;
    for token in [TOKEN_A, TOKEN_B] {
        env.fakes.plan("claude", token, "deltas");
    }
    env.fakes.deltas_for(TOKEN_A, &["NO_REPLY"]);
    env.fakes.deltas_for(TOKEN_B, &["바닷가가 좋아."]);
    let turns = env.say(room, "@all 어디가 좋을까?").await;
    let log = log(&turns);
    assert!(log.contains(&entry("assistant", lead, "")), "{log:?}");
    assert!(
        log.contains(&entry("assistant", bea, "바닷가가 좋아.")),
        "{log:?}"
    );

    let called = call(&[bea]);
    for pieces in [&[called.as_str(), "NO_REPLY"][..], &[called.as_str()]] {
        env.fakes.deltas_for(TOKEN_A, pieces);
        let turns = env.say(room, "숙소는?").await;
        let user = user_cursor(&turns).to_string();
        assert_eq!(
            self::log(&turns),
            [
                entry("user", lead, "숙소는?"),
                entry("ai_started", lead, ""),
                entry("assistant", lead, ""),
                entry("ai_started", bea, &user),
                entry("assistant", bea, "바닷가가 좋아."),
            ]
        );
    }

    // All of them may be silent, the called one too.
    env.fakes.deltas_for(TOKEN_B, &["NO_REPLY"]);
    let turns = env.say(room, "ㅇㅋ").await;
    assert!(
        turns
            .iter()
            .filter(|event| event.kind == "assistant")
            .all(|event| event.text.is_empty())
    );
    assert!(turns.iter().all(|event| !event.text.contains("NO_REPLY")));
    env.finish().await;
}
