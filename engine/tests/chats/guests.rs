//! Guests: a group message may name any bot of the account anywhere.
//! Direct mentions are references only. A group guest answers the
//! one message there without joining the chat. It sees the chat's visible
//! messages and nothing private, may bring in the members of a group, gets
//! back what it delegated there, and may leave no schedule. A one-to-one chat's own bot goes on in its
//! own provider session and is told once what its guests were asked and
//! replied; nobody learns from it. The fakes are in [`crate::fakes`]; no
//! test runs a real CLI or uses a real credential.

use std::time::Duration;

use croffle_engine::Fault;
use croffle_engine::ai::ModelOverride;
use croffle_engine::channels::Channels;
use croffle_engine::chat::Action;
use croffle_engine::config::ApprovalMode;
use croffle_engine::documents::idle;
use croffle_proto::v1;
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::explorer::{
    Env, ending, fault, group_block, of_kind, said, search, starts, tool_log, transcript,
};
use crate::fakes::{TOKEN_A, TOKEN_B, escaped};

/// The reply of the bots on each account to anything, by default.
const ALPHA: &str = "Hello from alpha";
const BRAVO: &str = "Hello from bravo";
/// A node command that waits for an approval when the policy says so.
const RISKY: &str = "/run rm -rf /srv/data";
const DELETE: &str = "/api/bots/delete";

/// The messages the `<croffle-guests>` block of `prompt` quotes, if it has
/// one, and the text of the block.
fn guests_block(prompt: &str) -> Option<(Vec<(String, String)>, &str)> {
    let (_, rest) = prompt.split_once("<croffle-guests>\n")?;
    let (block, _) = rest
        .split_once("</croffle-guests>\n\n")
        .expect("a closed guests block");
    let lines: Vec<Value> = block
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).expect("JSON line"))
        .collect();
    Some((transcript(&lines), block))
}

impl Env {
    /// The exchanges with guests the own bot was told of in its last turn on
    /// the `alpha` account.
    fn missed(&self) -> Option<Vec<(String, String)>> {
        let prompt = self.prompt("alpha");
        guests_block(&prompt).map(|(lines, _)| lines)
    }

    /// How the last run on the `alpha` account opened its provider session.
    fn session_use(&self) -> String {
        let line = self.fakes.lines("threads-claude");
        let last = line.iter().rfind(|line| line.starts_with("alpha "));
        let words = last.expect("a run").split(' ').nth(1);
        words.expect("how").to_owned()
    }

    /// Answers `text` in the background, asking for every risky action.
    fn asking(&self, session: i64, text: &str) -> JoinHandle<Result<Option<Action>, Fault>> {
        let chat = self.chat.clone().with_approval_mode(ApprovalMode::Manual);
        let (device, text) = (self.device, text.to_owned());
        tokio::spawn(async move {
            chat.send(device, session, &text, None, &Channels::default())
                .await
        })
    }
}

/// A tool call for the fakes, which take it as JSON string content.
fn call(verb: &str, request: Value) -> String {
    escaped(&format!("{verb} {request}"))
}

fn count(events: &[v1::Event], kind: &str) -> usize {
    of_kind(events, kind).len()
}

/// Direct mentions never disclose history to another provider, change the
/// replying bot, or discard any of the user's text.
#[tokio::test(flavor = "multi_thread")]
async fn direct_mentions_are_references_with_explicit_identity_data() {
    let env = Env::start().await;
    let own = env.bot;
    let (other, _) = env.bot_with("민지 봇", TOKEN_B).await;
    env.remember(own, "private-memory-marker").await;
    env.say(env.session, "private-history-marker").await;
    for text in [
        "@민지 봇 너는 어떻게 생각해?".to_owned(),
        format!("앞말@#{other}, 그리고 @민지 봇!"),
        format!("숫자 참조@#{other}."),
        "@민지 봇 /run ls".to_owned(),
        "@croffle @민지 봇 /run ls".to_owned(),
    ] {
        let turn = env.say(env.session, &text).await;
        assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
        assert_eq!(count(&turn, "ai_started"), 1);
        assert_eq!(ending(&turn), "assistant");
        assert_eq!(of_kind(&turn, "user")[0].text, text);
        let prompt = env.prompt("alpha");
        assert!(prompt.ends_with(&text), "{prompt}");
        assert!(prompt.contains("<croffle-mentions>"), "{prompt}");
        assert!(prompt.contains(&format!(r#""bot_id":{other}"#)), "{prompt}");
        assert!(prompt.contains(r#""name":"민지 봇""#), "{prompt}");
        assert_eq!(env.session_use(), "resume");
    }
    assert_eq!(
        env.fakes.record("turn-claude-bravo"),
        "",
        "no disclosure to the referenced bot"
    );
    assert_eq!(env.missed(), None);
    env.finish().await;
}

/// A reference queued behind an own-bot reply stays with that bot and
/// reaches it intact, without starting the referenced provider.
#[tokio::test(flavor = "multi_thread")]
async fn queued_direct_references_keep_the_own_bot_and_full_text() {
    let env = Env::start().await;
    let (other, _) = env.bot_with("Bea", TOKEN_B).await;
    env.fakes.plan("claude", TOKEN_A, "gate");
    let before = env.latest().await;
    let first = env.queue(env.session, "first");
    env.wait_until(before, env.session, |events| {
        count(events, "ai_started") == 1
    })
    .await;
    let text = format!("앞@#{other}, middle @Bea!");
    // A different model choice deliberately queues instead of steering.
    // The gate fake does not implement steering acknowledgements.
    let ticket = env.chat.queue(env.session).expect("a place in line");
    let (chat, device, queued_text) = (env.chat.clone(), env.device, text.clone());
    let second = tokio::spawn(async move {
        let model = ModelOverride::new("claude", "", Some("low"), false, None, None)
            .expect("valid override");
        chat.send_queued(
            ticket,
            device,
            &queued_text,
            Some(&model),
            &Channels::default(),
        )
        .await
        .map(|action| assert_eq!(action, None))
    });
    env.wait_until(before, env.session, |events| count(events, "user") == 2)
        .await;
    env.fakes.open_gate();
    assert_eq!(first.await.expect("first"), Ok(()));
    assert_eq!(second.await.expect("second"), Ok(()));
    let turn = env.after(before).await;
    assert!(turn.iter().all(|event| event.bot_id == env.bot), "{turn:?}");
    assert_eq!(count(&turn, "ai_started"), 2);
    assert_eq!(count(&turn, "assistant"), 2);
    let prompt = env.prompt("alpha");
    assert!(prompt.ends_with(&text), "{prompt}");
    assert!(prompt.contains("<croffle-mentions>"), "{prompt}");
    assert!(prompt.contains(r#""name":"Bea""#), "{prompt}");
    assert_eq!(env.fakes.record("turn-claude-bravo"), "");
    env.finish().await;
}

/// Existing direct-chat guest exchanges still catch up after an upgrade.
#[tokio::test(flavor = "multi_thread")]
async fn legacy_direct_guest_history_is_preserved() {
    let env = Env::start().await;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    env.say(chat, "Before the legacy exchange").await;
    // Reproduce historical direct-guest events without changing the chat's
    // immutable membership or using today's reference-only user routing.
    for (kind, text) in [
        ("user", "@Bea old exchange"),
        ("ai_started", ""),
        ("assistant", BRAVO),
    ] {
        env.events
            .append(
                env.device,
                v1::Event {
                    kind: kind.to_owned(),
                    bot_id: guest,
                    session_id: chat,
                    text: text.to_owned(),
                    ..v1::Event::default()
                },
            )
            .await
            .expect("historical guest event");
    }
    env.say(chat, "Continue").await;
    assert_eq!(
        env.missed(),
        Some(vec![said("user", "@Bea old exchange"), said("Bea", BRAVO)])
    );
    env.say(chat, "Thanks").await;
    assert_eq!(env.missed(), None, "legacy catchup delivered once");
    env.finish().await;
}

/// A group takes a guest without adding it to its members or @all.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_answers_in_a_group_without_joining_it() {
    let env = Env::start().await;
    let lead = env.bot;
    let (cy, _) = env.bot("Cy").await;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let room = env.group(lead, &[lead, cy], "Pair").await;
    let reply = "@croffle 너는 어때?";
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes.deltas_for(TOKEN_B, &["/room call all", reply]);
    let turn = env.say(room, "@Bea 한마디 해줘").await;
    let user = of_kind(&turn, "user")[0].cursor.to_string();
    assert_eq!(
        starts(&turn),
        [(guest, String::new()), (lead, user.clone()), (cy, user)]
    );
    let called = format!("/room call {lead} {cy}");
    assert_eq!(
        tool_log(&turn),
        [("ai_tool", called.as_str()), ("result", "ok")]
    );
    assert_eq!(count(&turn, "assistant"), 3, "{turn:?}");
    let prompt = env.prompt("bravo");
    assert!(prompt.contains("Croffle group chat"), "{prompt}");
    assert!(prompt.contains("You are a guest here"), "{prompt}");

    // The lead reads it in the room, as any message there.
    let turn = env.say(room, "그렇구나").await;
    assert_eq!(starts(&turn), [(lead, String::new())]);
    let prompt = env.prompt("alpha");
    let (lines, _) = group_block(&prompt);
    assert_eq!(
        transcript(&lines)[..2],
        [said("user", "@Bea 한마디 해줘"), said("Bea", reply)]
    );
    assert_eq!(transcript(&lines).len(), 4, "{lines:?}");
    assert_eq!(
        lines[1]["participants"].as_array().map(Vec::len),
        Some(2),
        "{prompt}"
    );
    let turn = env.say(room, "@all hi").await;
    let answering: Vec<i64> = starts(&turn).into_iter().map(|(bot, _)| bot).collect();
    assert_eq!(answering, [lead, cy]);
    // Beside every member there are more turns than members.
    let turn = env.say(room, "@Bea @all hi").await;
    let answering: Vec<i64> = starts(&turn).into_iter().map(|(bot, _)| bot).collect();
    assert_eq!(answering, [guest, lead, cy]);
    assert_eq!(count(&turn, "assistant"), 3, "{turn:?}");

    let before = env.latest().await;
    for text in ["@Nobody hi", "@Bea @Nobody hi", "@Bea @croffle /run ls"] {
        assert_eq!(env.send(room, text).await, Err(Fault::Invalid), "{text}");
    }
    assert_eq!(env.latest().await, before, "nothing refused was stored");
    env.finish().await;
}

/// Direct references keep model overrides and do not retarget typed actions.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_chat_reads_other_mentions_as_text_and_checks_the_rest() {
    let env = Env::start().await;
    let own = env.bot;
    env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    let channels = Channels::default();
    let model = ModelOverride::new("claude", "", Some("low"), false, None, None);
    let model = Some(model.as_ref().expect("valid override"));
    for text in [
        "@Nobody hi",
        "@all hi",
        "@bea hi",
        "tell @Bea",
        "@Bea hi",
        "@Bea @croffle hi",
        "@Bea /run ls",
        "@croffle @Bea /run ls",
    ] {
        for queued in [false, true] {
            let before = env.latest().await;
            let result = if queued {
                let ticket = env.chat.queue(chat).expect("a place in line");
                env.chat
                    .send_queued(ticket, env.device, text, model, &channels)
                    .await
            } else {
                env.chat
                    .send(env.device, chat, text, model, &channels)
                    .await
            };
            assert_eq!(result, Ok(None), "{text}");
            let turn = env.after(before).await;
            assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
            assert_eq!(ending(&turn), "assistant");
            assert!(env.prompt("alpha").ends_with(text));
            assert_eq!(
                env.fakes.tuning("claude").last().map(String::as_str),
                Some("alpha - low -"),
                "the direct model override is unchanged"
            );
        }
    }
    assert_eq!(
        env.chat
            .send(env.device, chat, "@croffle /run ls", None, &channels)
            .await,
        Ok(Some(Action {
            session_id: chat,
            bot_id: own,
            text: "/run ls".to_owned()
        }))
    );
    assert_eq!(env.fakes.record("turn-claude-bravo"), "");
    env.finish().await;
}

/// A group guest retains its own tools, approvals and history, but no schedule.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_uses_its_tools_but_leaves_no_schedule() {
    let env = Env::start().await;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let direct = env.session;
    env.say(direct, "apple marker").await;
    // Alone in its chat, the bot names no speakers.
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[search("apple")]);
    env.say(direct, "look").await;
    let answer = env.answers("alpha").pop().expect("an answer");
    assert!(answer.0 && !answer.1.contains("speaker"), "{answer:?}");
    let (member, _) = env.bot("Member").await;
    let chat = env.group(env.bot, &[env.bot, member], "Guest tools").await;
    env.fakes.plan("claude", TOKEN_A, "reply");
    env.say(chat, "apple marker").await;

    let refused = [
        json!({"op": "create", "kind": "prompt", "text": "again", "after_seconds": 60}),
        json!({"op": "upgrade", "id": 1}),
    ];
    let mut calls: Vec<String> = refused
        .iter()
        .map(|request| call("/schedule", request.clone()))
        .collect();
    for verb in ["/schedule", "/bots", "/notify"] {
        calls.push(call(verb, json!({"op": "list"})));
    }
    calls.push(call("/doc", json!({"op": "context"})));
    calls.push(escaped(&search("apple")));
    let mut pieces: Vec<&str> = calls.iter().map(String::as_str).collect();
    pieces.push("done");
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes.deltas_for(TOKEN_B, &pieces);
    let before = env.latest().await;
    let sent = env.asking(chat, "@Bea try").await.expect("answered");
    assert_eq!(sent, Ok(None));
    let turn = env.after(before).await;
    assert_eq!(count(&turn, "approval_requested"), 0, "{turn:?}");
    let answers = env.answers("bravo");
    assert_eq!(answers.len(), calls.len(), "{answers:?}");
    let (forbidden, allowed) = answers.split_at(refused.len());
    assert_eq!(forbidden, [fault("forbidden"), fault("forbidden")]);
    assert!(allowed.iter().all(|answer| answer.0), "{allowed:?}");
    let context: Value = serde_json::from_str(&allowed[3].1).expect("JSON context");
    assert_eq!(context["soul"]["bot_id"], json!(guest));
    assert!(allowed[4].1.contains(r#""speaker":"user""#), "{allowed:?}");

    // Its approval is asked for and decided as its own.
    env.fakes.deltas_for(TOKEN_B, &[RISKY, "ok"]);
    let before = env.latest().await;
    let task = env.asking(chat, "@Bea clean up");
    let waiting = env
        .wait_until(before, chat, |events| {
            count(events, "approval_requested") == 1
        })
        .await;
    let asked = of_kind(&waiting, "approval_requested")[0].clone();
    assert_eq!((asked.bot_id, asked.text.as_str()), (guest, RISKY));
    assert_eq!(
        env.post(DELETE, &json!({"bot_id": guest})).await.status,
        409,
        "not while it answers"
    );
    let decided = env.chat.decide(env.device, asked.approval_id, false).await;
    assert_eq!(decided, Ok(None));
    assert_eq!(task.await.expect("answered"), Ok(None));
    let turn = env.after(before).await;
    assert_eq!(of_kind(&turn, "approval_denied")[0].bot_id, guest);
    assert_eq!(env.answers("bravo"), [fault("forbidden")]);

    // Now the chat's own bot is told who said what.
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[search("Bea")]);
    env.say(chat, "who?").await;
    let answer = env.answers("alpha").pop().expect("an answer");
    assert!(
        answer.0 && answer.1.contains(r#""speaker":"user""#),
        "{answer:?}"
    );
    env.finish().await;
}

/// What a guest delegated comes back to it in the chat, once, and the chat's
/// own bot is told of it like of any reply. Deleting the guest first stops
/// the work, and the chat stays free.
#[tokio::test(flavor = "multi_thread")]
async fn a_guests_delegated_work_comes_back_to_the_chat() {
    let env = Env::start().await;
    let own = env.bot;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let (helper, _) = env.bot("Cy").await;
    let chat = env.group(own, &[own, helper], "Delegation").await;
    let jobs = json!([{"target": helper, "text": "Look up the opening hours."}]);
    let delegate = call("/bots", json!({"op": "delegate", "jobs": jobs}));
    let ask = async || {
        env.fakes.plan("claude", TOKEN_B, "deltas");
        env.fakes
            .deltas_for(TOKEN_B, &[&delegate, "Cy looks it up."]);
        let turn = env.say(chat, "@Bea when do they open?").await;
        assert_eq!(ending(&turn), "assistant", "{turn:?}");
        assert!(env.answers("bravo")[0].0);
        env.fakes.plan("claude", TOKEN_B, "reply");
    };
    ask().await;
    assert_eq!(env.pass().await, 1, "Cy works");
    let before = env.latest().await;
    assert_eq!(env.pass().await, 1, "Bea reports");
    let turn: Vec<v1::Event> = env
        .after(before)
        .await
        .into_iter()
        .filter(|event| event.session_id == chat)
        .collect();
    let report = of_kind(&turn, "report")[0].cursor.to_string();
    assert_eq!(starts(&turn), [(guest, report)]);
    assert_eq!(ending(&turn), "assistant");
    assert!(turn.iter().all(|event| event.bot_id == guest), "{turn:?}");
    let prompt = env.prompt("bravo");
    assert!(prompt.contains("Croffle started it on its own"), "{prompt}");
    assert!(prompt.contains("You are a guest here"), "{prompt}");
    assert!(group_block(&prompt).1.contains(ALPHA), "{prompt}");
    assert_eq!(env.pass().await, 0);
    let turn = env.say(chat, "Good").await;
    assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
    let prompt = env.prompt("alpha");
    assert!(transcript(&group_block(&prompt).0).contains(&said("Bea", BRAVO)));

    ask().await;
    env.post(DELETE, &json!({"bot_id": guest}))
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(env.pass().await, 0, "nothing starts");
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM croffle.handoffs WHERE state = 'open'")
            .fetch_one(&env.pool)
            .await
            .expect("count handoffs");
    assert_eq!(open, 0);
    env.finish().await;
}

/// A question card of a guest is its own, to answer and to close.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_asks_with_its_own_card_and_keeps_no_answer() {
    let env = Env::start().await;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let (member, _) = env.bot("Member").await;
    let chat = env
        .group(env.bot, &[env.bot, member], "Guest question")
        .await;
    let card = json!({"title": "Report", "questions": [{
        "id": "paid", "type": "boolean", "title": "Paid ads?",
    }]});
    env.fakes.plan("claude", TOKEN_B, "deltas");
    env.fakes.deltas_for(TOKEN_B, &[&call("/ask", card), "ok"]);
    let before = env.latest().await;
    let task = env.queue(chat, "@Bea ask me");
    let waiting = env
        .wait_until(before, chat, |events| count(events, "ask_requested") == 1)
        .await;
    let asked = of_kind(&waiting, "ask_requested")[0].clone();
    assert_eq!(asked.bot_id, guest);
    let answers = json!({"paid": {"state": "answered", "value": true}});
    let body = json!({"request_id": asked.text, "status": "answered", "answers": answers});
    let response = env.post("/api/asking", &body).await;
    assert_eq!(response.status, 200, "{response:?}");
    assert_eq!(task.await.expect("answered"), Ok(()));
    let turn = env.after(before).await;
    assert_eq!(of_kind(&turn, "ask_resolved")[0].bot_id, guest);
    assert!(env.answers("bravo")[0].0);
    env.finish().await;
}

/// A guest can be deleted like any bot, only not while it answers. The chat
/// stays, still names it to its own bot, and reads its mention as text.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_guest_leaves_the_chat() {
    let env = Env::start().await;
    let own = env.bot;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let (member, _) = env.bot("Member").await;
    let chat = env.group(own, &[own, member], "Guest deletion").await;
    env.fakes.plan("claude", TOKEN_B, "gate");
    let before = env.latest().await;
    let held = env.queue(chat, "@Bea hi");
    env.wait_until(before, chat, |events| count(events, "ai_started") == 1)
        .await;
    let delete = json!({"bot_id": guest});
    env.post(DELETE, &delete)
        .await
        .assert_json(409, r#"{"error":"conflict"}"#);
    env.fakes.open_gate();
    assert_eq!(held.await.expect("answered"), Ok(()));
    env.post(DELETE, &delete)
        .await
        .assert_json(200, r#"{"ok":true}"#);

    let turn = env.say(chat, "Is @Bea still here?").await;
    assert_eq!(ending(&turn), "assistant");
    assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
    let prompt = env.prompt("alpha");
    assert!(transcript(&group_block(&prompt).0).contains(&said("Bea", BRAVO)));
    env.finish().await;
}

/// Neither bot learns from what a guest was asked: the guest has nothing to
/// review, and the chat's own bot only its own exchanges.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_learns_from_a_guest() {
    let env = Env::start().await;
    env.bot_with("Bea", TOKEN_B).await;
    env.say(env.session, "own-marker").await;
    let (member, _) = env.bot("Member").await;
    let chat = env
        .group(env.bot, &[env.bot, member], "Guest learning")
        .await;
    env.say(chat, "@Bea guest-marker").await;
    let reviewed = idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await;
    assert_eq!(reviewed, Ok(1), "only the chat's own bot");
    let sent = env.fakes.record("review-claude-alpha");
    assert!(sent.contains("own-marker"), "{sent}");
    assert!(!sent.contains("guest-marker"), "{sent}");
    assert_eq!(env.fakes.record("review-claude-bravo"), "");
    env.finish().await;
}
