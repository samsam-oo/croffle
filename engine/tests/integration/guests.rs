//! Guests: a message may name any bot of the account at its start, in a
//! one-to-one chat and in a group the bot is not in. That bot answers the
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
    Env, ending, entry, fault, group_block, log, of_kind, said, search, starts, tool_log,
    transcript,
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

/// A guest answers in place, knowing the chat's messages and its own SOUL
/// but no MEMORY, in no session that is kept. The chat stays its own bot's:
/// the next message goes there, in the session it had, and brings what it
/// missed exactly once.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_answers_in_a_direct_chat_and_its_bot_catches_up_once() {
    let env = Env::start().await;
    let own = env.bot;
    let (guest, _) = env.bot_with("민지 봇", TOKEN_B).await;
    env.remember(own, "memory-marker of the chat's bot").await;
    env.remember(guest, "memory-marker of the guest").await;
    let chat = env.session;
    env.say(chat, "주말에 어디 갈까?").await;
    assert!(env.missed().is_none());
    let sessions = env.provider_sessions().await;

    let asked = "@민지 봇 너는 어떻게 생각해?";
    let turn = env.say(chat, asked).await;
    assert_eq!(
        log(&turn),
        [
            entry("user", guest, asked),
            entry("ai_started", guest, ""),
            entry("assistant", guest, BRAVO),
        ]
    );
    assert!(turn.iter().all(|event| event.bot_id == guest), "{turn:?}");
    let prompt = env.prompt("bravo");
    let (lines, text) = group_block(&prompt);
    assert_eq!(text, asked);
    assert!(prompt.contains("one-to-one chat"), "{prompt}");
    assert!(prompt.contains("You are a guest here"), "{prompt}");
    assert!(!prompt.contains("memory-marker"), "{prompt}");
    assert_eq!(lines[0]["you"]["id"], json!(guest));
    assert_eq!(
        lines[1]["participants"],
        json!([
            {"id": own, "name": "croffle"},
            {"id": guest, "name": "민지 봇", "guest": true},
        ])
    );
    assert_eq!(
        transcript(&lines),
        [said("user", "주말에 어디 갈까?"), said("croffle", ALPHA)]
    );
    assert_eq!(env.provider_sessions().await, sessions, "nothing kept");

    let turn = env.say(chat, "그럼 그렇게 하자").await;
    assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
    assert_eq!(env.session_use(), "resume");
    assert_eq!(
        env.missed(),
        Some(vec![said("user", asked), said("민지 봇", BRAVO)])
    );
    assert!(env.prompt("alpha").ends_with("그럼 그렇게 하자"));
    env.say(chat, "고마워").await;
    assert_eq!(env.missed(), None, "told once");

    // A guest that comes back sees the chat again, itself included.
    env.say(chat, "@민지 봇 하나 더").await;
    let prompt = env.prompt("bravo");
    let lines = transcript(&group_block(&prompt).0);
    assert!(lines.contains(&said("민지 봇", BRAVO)), "{lines:?}");
    env.finish().await;
}

/// The chat's own bot answers beside a guest only when named too: first,
/// whatever the order typed, in its own session, knowing who answers with
/// it. It saw the message, so afterwards it misses only the guest's reply.
#[tokio::test(flavor = "multi_thread")]
async fn the_own_bot_comes_first_beside_a_guest() {
    let env = Env::start().await;
    let own = env.bot;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    env.say(chat, "Hi").await;

    let asked = "@Bea @croffle 둘 다 의견 줘";
    let turn = env.say(chat, asked).await;
    let users = of_kind(&turn, "user");
    assert_eq!((users[0].bot_id, users[0].text.as_str()), (own, asked));
    let cause = users[0].cursor.to_string();
    assert_eq!(starts(&turn), [(own, cause.clone()), (guest, cause)]);
    let mut replies: Vec<(i64, &str)> = of_kind(&turn, "assistant")
        .iter()
        .map(|event| (event.bot_id, event.text.as_str()))
        .collect();
    replies.sort_unstable();
    assert_eq!(replies, [(own, ALPHA), (guest, BRAVO)]);

    assert_eq!(env.session_use(), "resume");
    let prompt = env.prompt("alpha");
    let (missed, block) = guests_block(&prompt).expect("who answers beside it");
    assert!(missed.is_empty(), "{block}");
    let named = json!([{"bot_id": guest, "name": "Bea"}]).to_string();
    assert!(block.contains(&named), "{block}");
    assert!(!prompt.contains("<croffle-group>"), "{prompt}");
    let prompt = env.prompt("bravo");
    assert!(
        prompt.contains(&format!("bot_id {own} is named first")),
        "{prompt}"
    );
    assert!(prompt.contains("You are a guest here"), "{prompt}");

    env.say(chat, "Then?").await;
    assert_eq!(env.missed(), Some(vec![said("Bea", BRAVO)]));
    env.say(chat, "Thanks").await;
    assert_eq!(env.missed(), None);
    env.finish().await;
}

/// A turn is told what guests did before it, never what was only queued
/// behind it: that comes with the turn after. A turn that failed counts as
/// none, so the next one is told again.
#[tokio::test(flavor = "multi_thread")]
async fn queued_and_failed_turns_lose_and_repeat_nothing() {
    let env = Env::start().await;
    let own = env.bot;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    env.fakes.plan("claude", TOKEN_B, "gate");
    let before = env.latest().await;
    let first = env.queue(chat, "@Bea one");
    env.wait_until(before, chat, |events| count(events, "ai_started") == 1)
        .await;
    let second = env.queue(chat, "two");
    env.wait_until(before, chat, |events| count(events, "user") == 2)
        .await;
    let third = env.queue(chat, "@Bea three");
    let waiting = env
        .wait_until(before, chat, |events| count(events, "user") == 3)
        .await;
    assert_eq!(count(&waiting, "assistant"), 0);
    env.fakes.open_gate();
    for sent in [first, second, third] {
        assert_eq!(sent.await.expect("answered"), Ok(()));
    }
    let answering: Vec<i64> = starts(&env.after(before).await)
        .into_iter()
        .map(|(bot, _)| bot)
        .collect();
    assert_eq!(answering, [guest, own, guest]);
    assert_eq!(
        env.missed(),
        Some(vec![said("user", "@Bea one"), said("Bea", BRAVO)])
    );

    let missed = Some(vec![said("user", "@Bea three"), said("Bea", BRAVO)]);
    env.fakes.plan("claude", TOKEN_A, "broken");
    assert_eq!(ending(&env.say(chat, "four").await), "ai_failed");
    assert_eq!(env.missed(), missed);
    env.fakes.plan("claude", TOKEN_A, "reply");
    assert_eq!(ending(&env.say(chat, "five").await), "assistant");
    assert_eq!(env.missed(), missed, "again after a failed turn");
    env.say(chat, "six").await;
    assert_eq!(env.missed(), None);
    env.finish().await;
}

/// A group takes a guest the same way: it stays outside and is no part of
/// `@all`, but brings members in by call and by reply. A mention that names nobody
/// is still refused there.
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

/// A one-to-one chat refuses no `@`: what names nobody is the message of its
/// own bot. A model for one message is only for that bot alone, and a typed
/// node action for exactly one bot, which is then a guest's.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_chat_reads_other_mentions_as_text_and_checks_the_rest() {
    let env = Env::start().await;
    let own = env.bot;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    let channels = Channels::default();
    for text in ["@Nobody hi", "@all hi", "@bea hi", "@ hi", "tell @Bea"] {
        let turn = env.say(chat, text).await;
        assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
        assert!(env.prompt("alpha").ends_with(text), "{text}");
    }

    let model = ModelOverride::new("claude", "", Some("low"), false, None, None);
    let model = Some(model.as_ref().expect("valid override"));
    let before = env.latest().await;
    for text in ["@Bea hi", "@Bea @croffle hi"] {
        let sent = env.chat.send(env.device, chat, text, model, &channels);
        assert_eq!(sent.await, Err(Fault::Invalid), "{text}");
        let ticket = env.chat.queue(chat).expect("a place in line");
        let queued = env
            .chat
            .send_queued(ticket, env.device, text, model, &channels);
        assert_eq!(queued.await, Err(Fault::Invalid), "{text}");
    }
    assert_eq!(
        env.send(chat, "@croffle @Bea /run ls").await,
        Err(Fault::Invalid)
    );
    assert_eq!(env.latest().await, before, "nothing refused was stored");
    for text in ["@croffle hi", "@Nobody hi"] {
        let sent = env.chat.send(env.device, chat, text, model, &channels);
        assert_eq!(sent.await, Ok(None), "{text}");
    }

    let sent = env
        .chat
        .send(env.device, chat, "@Bea /run ls", None, &channels);
    assert_eq!(
        sent.await,
        Ok(Some(Action {
            session_id: chat,
            bot_id: guest,
            text: "/run ls".to_owned(),
        }))
    );
    env.finish().await;
}

/// Only a schedule, which would keep the guest in the chat, is refused, before
/// anyone is asked. The rest works as itself, under its own approvals, and the
/// chat's `/history` names all speakers.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_uses_its_tools_but_leaves_no_schedule() {
    let env = Env::start().await;
    let (guest, _) = env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    env.say(chat, "apple marker").await;
    // Alone in its chat, the bot names no speakers.
    env.fakes.plan("claude", TOKEN_A, "tools");
    env.fakes.actions(&[search("apple")]);
    env.say(chat, "look").await;
    let answer = env.answers("alpha").pop().expect("an answer");
    assert!(answer.0 && !answer.1.contains("speaker"), "{answer:?}");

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
    let chat = env.session;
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
    let missed = env.missed().expect("the exchange");
    assert_eq!(missed.last(), Some(&said("Bea", BRAVO)));
    assert_eq!(missed.len(), 3, "{missed:?}");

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
    let chat = env.session;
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
    let chat = env.session;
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

    let turn = env.say(chat, "@Bea still here?").await;
    assert_eq!(ending(&turn), "assistant");
    assert!(turn.iter().all(|event| event.bot_id == own), "{turn:?}");
    assert_eq!(
        env.missed(),
        Some(vec![said("user", "@Bea hi"), said("Bea", BRAVO)])
    );
    env.finish().await;
}

/// Neither bot learns from what a guest was asked: the guest has nothing to
/// review, and the chat's own bot only its own exchanges.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_learns_from_a_guest() {
    let env = Env::start().await;
    env.bot_with("Bea", TOKEN_B).await;
    let chat = env.session;
    env.say(chat, "own-marker").await;
    env.say(chat, "@Bea guest-marker").await;
    let reviewed = idle::pass(&env.pool, &env.events, &env.ai, Duration::ZERO).await;
    assert_eq!(reviewed, Ok(1), "only the chat's own bot");
    let sent = env.fakes.record("review-claude-alpha");
    assert!(sent.contains("own-marker"), "{sent}");
    assert!(!sent.contains("guest-marker"), "{sent}");
    assert_eq!(env.fakes.record("review-claude-bravo"), "");
    env.finish().await;
}
