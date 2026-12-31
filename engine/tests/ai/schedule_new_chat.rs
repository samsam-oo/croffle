//! Scheduled prompts that open a chat of their own for each run: with the
//! home chat's bots and folder, a title that tells the run, and every event
//! of the run, while the home chat gets none and holds nothing up. One run of
//! a schedule goes on at a time, an occurrence never leaves half a chat, and
//! with little room for chats the run happens in the home chat. Nested in
//! `schedules.rs` for its [`Env`].

use croffle_engine::auth::Auth;
use croffle_engine::channels::Channels;
use croffle_engine::chat::{self, schedule};
use croffle_proto::v1;
use serde_json::{Value, json};

use super::handoffs::{add_bot, events_in, wait_in};
use super::schedule_archive::{archive, change, changes, chat_in, folder_in, place, tree};
use super::{DAY, Env, joined, kinds};
use crate::fakes::TOKEN_A;
use crate::support::request;

const NEWS: &str = "뉴스를\n정리해 줘";

/// An approved, due prompt of `env.session` that opens a chat for each run;
/// answers its ID and the title its next run gets.
async fn apart(env: &Env, turn: Option<i64>, recurrence: &str) -> (i64, String) {
    let (id, _) = env
        .add_from(turn, "prompt", NEWS, -1, recurrence, None)
        .await;
    sqlx::query("UPDATE croffle.schedules SET new_chat = true, wake = true WHERE id = $1")
        .bind(id)
        .execute(&env.pool)
        .await
        .expect("open a chat for each run");
    (id, title(env, id).await)
}

/// The title of the chat for the occurrence schedule `id` is due for.
async fn title(env: &Env, id: i64) -> String {
    let when: String = sqlx::query_scalar(
        "SELECT to_char(due_at AT TIME ZONE zone, 'MM-DD HH24:MI') \
         FROM croffle.schedules WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&env.pool)
    .await
    .expect("read due time");
    format!("뉴스를 정리해 줘 · {when}")
}

/// A chat as stored: ID, bot, members, title, folder, the schedule that
/// opened it, and whether it is archived, waits for a title, or runs a turn.
#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Run {
    id: i64,
    bot_id: i64,
    members: Vec<i64>,
    title: String,
    folder_id: Option<i64>,
    schedule_id: Option<i64>,
    marked: bool,
}

/// The chats created after chat `after`, oldest first.
async fn runs(env: &Env, after: i64) -> Vec<Run> {
    sqlx::query_as(
        "SELECT id, bot_id, members, title, folder_id, schedule_id, \
                archived OR auto_title OR is_primary OR lease IS NOT NULL \
                    OR ai_turn IS NOT NULL AS marked \
         FROM croffle.sessions WHERE id > $1 ORDER BY id",
    )
    .bind(after)
    .fetch_all(&env.pool)
    .await
    .expect("read chats")
}

async fn newest_chat(env: &Env) -> i64 {
    sqlx::query_scalar("SELECT max(id) FROM croffle.sessions")
        .fetch_one(&env.pool)
        .await
        .expect("read newest chat")
}

/// The prompt of each turn since the last [`Fakes::forget_runs`], in no fixed
/// order: unlike [`Env::prompt`], turns at the same time keep their own.
///
/// [`Fakes::forget_runs`]: crate::fakes::Fakes::forget_runs
fn prompts(env: &Env) -> Vec<String> {
    std::fs::read_dir(env.fakes.rec())
        .expect("read record directory")
        .map(|entry| entry.expect("record entry").file_name())
        .filter_map(|name| name.into_string().ok())
        .filter(|name| name.starts_with("run-codex-"))
        .map(|name| {
            let line = env.fakes.record(&name);
            let turn: Value = serde_json::from_str(line.trim_end()).expect("JSON turn record");
            let text = turn["params"]["input"][0]["text"].as_str();
            text.expect("prompt text").to_owned()
        })
        .collect()
}

/// The pending failures in the Inbox.
async fn failures(env: &Env) -> usize {
    let bearer = format!("Authorization: Bearer {}", env.key);
    let response = request(env.addr(), "GET", "/api/inbox", &[&bearer]).await;
    assert_eq!(response.status, 200, "{response:?}");
    let feed: Value = serde_json::from_str(&response.body).expect("JSON");
    feed["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["kind"] == "failure" && item["pending"] == json!(true))
        .count()
}

/// A one-time and a repeating prompt each run in a new chat, the latter in
/// another one each time, in the home chat's folder. A prompt without the
/// flag still opens none.
#[tokio::test(flavor = "multi_thread")]
async fn each_run_gets_a_chat_of_its_own() {
    let mut env = Env::start().await;
    let folder = folder_in(&env, "Routines", None).await;
    env.session = chat_in(&env, "News", &[], Some(folder)).await;
    env.add("prompt", "Here", -1, "once", None).await;
    let start = env.latest().await;
    assert_eq!(env.pass().await, 1);
    assert!(runs(&env, env.session).await.is_empty());
    assert_eq!(kinds(&env.after(start).await)[0], "scheduled");

    let mut last = env.session;
    let (once, once_title) = apart(&env, None, "once").await;
    let (daily, daily_title) = apart(&env, None, "daily").await;
    let mut expected = vec![(once_title, None), (daily_title, Some(daily))];
    for round in 0..2 {
        let before = env.latest().await;
        env.fakes.forget_runs();
        assert_eq!(env.pass().await, expected.len());
        assert_eq!(env.due(once).await, None);
        assert!(env.after(before).await.is_empty(), "nothing at home");
        let opened = runs(&env, last).await;
        assert_eq!(opened.len(), expected.len(), "round {round}: {opened:?}");
        assert_eq!(changes(&env, before).await.len(), opened.len());
        for (run, (title, schedule_id)) in opened.iter().zip(expected) {
            assert_eq!(
                *run,
                Run {
                    id: run.id,
                    bot_id: env.bot,
                    members: Vec::new(),
                    title,
                    folder_id: Some(folder),
                    schedule_id,
                    marked: false,
                }
            );
            let events = events_in(&env, run.id, before).await;
            assert_eq!(
                (events[0].kind.as_str(), events[0].text.as_str()),
                ("scheduled", NEWS)
            );
            assert_eq!(events[1].kind, "ai_started");
            assert_eq!(events[1].text, events[0].cursor.to_string());
            assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
            assert!(events.iter().all(|event| event.actor_id == env.other));
        }
        let prompts = prompts(&env);
        assert_eq!(prompts.len(), opened.len(), "round {round}: {prompts:?}");
        for prompt in &prompts {
            assert!(prompt.starts_with(schedule::PROMPT_PREFIX), "{prompt}");
            assert!(prompt.contains(schedule::OWN_CHAT), "{prompt}");
            assert!(prompt.ends_with(&format!("\n\n{NEWS}")), "{prompt}");
        }
        // Only the repeating one is told which schedule it is.
        let told: Vec<_> = prompts
            .iter()
            .filter(|prompt| prompt.contains("This is schedule"))
            .collect();
        assert_eq!(told.len(), 1, "{prompts:?}");
        assert!(told[0].contains(&format!("This is schedule {daily},")));
        last = opened.last().expect("opened").id;
        env.advance(daily, DAY).await;
        expected = vec![(title(&env, daily).await, Some(daily))];
    }
    env.finish().await;
}

/// A group's run is a group of the same bots, answered by the bot that made
/// the schedule. An archived home chat stays archived, and so does its
/// folder, where the run would be hidden.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_keeps_the_group_and_leaves_the_archive_alone() {
    let mut env = Env::start().await;
    let (scout, _) = add_bot(&env, "Scout").await;
    let outer = folder_in(&env, "Old", None).await;
    let inner = folder_in(&env, "Reports", Some(outer)).await;
    env.session = chat_in(&env, "Team", &[scout, env.bot], Some(inner)).await;
    let turn = v1::Event {
        kind: "ai_started".to_owned(),
        bot_id: env.bot,
        session_id: env.session,
        ..v1::Event::default()
    };
    let turn = env.events.append(env.device, turn).await.expect("turn");
    apart(&env, Some(turn.cursor), "once").await;
    archive(&env, "chat", env.session).await;
    archive(&env, "folder", outer).await;
    let folders = tree(&env).await["folders"].clone();

    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let opened = runs(&env, env.session).await;
    let [run] = opened.as_slice() else {
        panic!("one chat: {opened:?}");
    };
    assert_eq!(
        (run.bot_id, run.members.as_slice(), run.folder_id),
        (env.bot, &[scout, env.bot][..], None)
    );
    let events = events_in(&env, run.id, before).await;
    assert_eq!(kinds(&events).last(), Some(&"assistant"), "{events:?}");
    assert!(events.iter().all(|event| event.bot_id == env.bot));
    assert_eq!(place(&env, env.session).await, (true, Some(inner)));
    assert_eq!(tree(&env).await["folders"], folders);
    env.finish().await;
}

/// A busy home chat holds no run up. The next run waits until the last one
/// has ended, here because the user stopped it, and is not lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_waits_for_the_last_one_but_not_for_the_home_chat() {
    let env = Env::start().await;
    env.fakes.plan("codex", TOKEN_A, "gate");
    let before = env.latest().await;
    let user = env.send("deploy the release");
    env.wait_for(before, "ai_started").await;

    let (id, _) = apart(&env, None, "daily").await;
    let pass = Env::spawn_pass(&env.chat);
    let home = env.session;
    let run = loop {
        if let Some(run) = runs(&env, home).await.pop() {
            break run.id;
        }
        tokio::time::sleep(super::POLL).await;
    };
    let turn = wait_in(&env, run, before, "ai_started").await.cursor;

    env.advance(id, DAY).await;
    let due = env.due(id).await;
    let second = env.engine();
    let channels = Channels::default();
    for chat in [&env.chat, &second] {
        assert_eq!(schedule::pass(chat, &channels).await, Ok(0));
    }
    assert_eq!(env.due(id).await, due, "left as it was");
    assert_eq!(runs(&env, home).await.len(), 1);

    env.chat
        .cancel(env.device, run, turn)
        .await
        .expect("stop the run");
    assert_eq!(joined(pass).await, Ok(1));
    let events = events_in(&env, run, before).await;
    assert_eq!(kinds(&events).last(), Some(&"ai_cancelled"));
    env.fakes.plan("codex", TOKEN_A, "reply");
    assert_eq!(env.pass().await, 1);
    assert_eq!(runs(&env, home).await.len(), 2);

    env.fakes.open_gate();
    assert_eq!(joined(user).await, Ok(()));
    env.finish().await;
}

/// With fewer than 1024 places left for chats, a run takes none: it happens
/// in the home chat as without the flag, once that is free, and brings it
/// back from the archive.
#[tokio::test(flavor = "multi_thread")]
async fn runs_leave_room_for_the_chats_of_people() {
    let mut env = Env::start().await;
    env.session = chat_in(&env, "News", &[], None).await;
    // Two chats exist: 4096 - 1023 in all.
    sqlx::query(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         SELECT $1, false, 'Filler' FROM generate_series(1, 3071)",
    )
    .bind(env.bot)
    .execute(&env.pool)
    .await
    .expect("fill the list");
    let last = newest_chat(&env).await;
    let (id, _) = apart(&env, None, "daily").await;
    archive(&env, "chat", env.session).await;

    env.fakes.plan("codex", TOKEN_A, "gate");
    let start = env.latest().await;
    let user = env.send("deploy the release");
    env.wait_for(start, "ai_started").await;
    assert_eq!(env.pass().await, 0, "the home chat is busy");
    assert_eq!(place(&env, env.session).await, (true, None));
    env.fakes.plan("codex", TOKEN_A, "reply");
    env.fakes.open_gate();
    assert_eq!(joined(user).await, Ok(()));

    let before = env.latest().await;
    assert_eq!(env.pass().await, 1);
    let events = env.after(before).await;
    assert_eq!(events[0].kind, "scheduled", "{events:?}");
    assert_eq!(kinds(&events).last(), Some(&"assistant"));
    assert!(!env.prompt().contains(schedule::OWN_CHAT));
    assert_eq!(place(&env, env.session).await, (false, None));
    assert!(runs(&env, last).await.is_empty());

    // One place more, and it opens a chat again.
    sqlx::query("UPDATE croffle.session_records SET deleted_at = now() WHERE id = $1")
        .bind(last)
        .execute(&env.pool)
        .await
        .expect("free a place");
    env.advance(id, DAY).await;
    assert_eq!(env.pass().await, 1);
    assert_eq!(runs(&env, last).await.len(), 1);
    env.finish().await;
}

/// A failure while the turn is stored leaves no chat, no event, and the
/// occurrence due. Two engines then deliver it once.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_start_leaves_no_chat_and_loses_nothing() {
    let env = Env::start().await;
    let (id, _) = apart(&env, None, "daily").await;
    sqlx::raw_sql(
        "CREATE FUNCTION croffle.refuse() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN RAISE EXCEPTION 'refused'; END $$; \
         CREATE TRIGGER refuse BEFORE INSERT ON croffle.event_records FOR EACH ROW \
             WHEN (NEW.kind = 'ai_started') EXECUTE FUNCTION croffle.refuse();",
    )
    .execute(&env.pool)
    .await
    .expect("refuse turns");
    let (due, before) = (env.due(id).await, env.latest().await);
    assert_eq!(env.pass().await, 0);
    assert!(runs(&env, env.session).await.is_empty());
    assert_eq!(
        (env.due(id).await, env.latest().await),
        (due, before),
        "nothing changed"
    );
    sqlx::query("DROP TRIGGER refuse ON croffle.event_records")
        .execute(&env.pool)
        .await
        .expect("allow turns");

    let second = env.engine();
    let channels = Channels::default();
    let (one, two) = tokio::join!(
        schedule::pass(&env.chat, &channels),
        schedule::pass(&second, &channels),
    );
    assert_eq!(one.expect("first pass") + two.expect("second pass"), 1);
    assert_eq!(runs(&env, env.session).await.len(), 1);
    env.finish().await;
}

/// The turn of a run cancels its own schedule, which belongs to the home
/// chat, and no other one of that chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_cancels_only_its_own_schedule() {
    let env = Env::start().await;
    let (id, _) = apart(&env, None, "daily").await;
    let (other, _) = env.add("prompt", "Report", DAY, "daily", None).await;
    env.fakes.plan("codex", TOKEN_A, "tools");
    let cancel = |id: i64| format!("/schedule {}", json!({"op": "cancel", "id": id}));
    env.fakes.actions(&[cancel(other), cancel(id)]);
    assert_eq!(env.pass().await, 1);
    let answers = env.answers();
    assert_eq!(
        answers.iter().map(|(ok, _)| *ok).collect::<Vec<_>>(),
        [false, true],
        "{answers:?}"
    );
    assert_eq!(env.due(id).await, None);
    assert!(env.due(other).await.is_some());
    let opened = runs(&env, env.session).await;
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].schedule_id, None);
    env.finish().await;
}

/// Cancelling from a chat an earlier run opened, while the next run starts,
/// ends as if one had come after the other.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_from_a_run_while_the_next_one_starts_ends_in_one_order() {
    let env = Env::start().await;
    let channels = Channels::default();
    for round in 0..8 {
        let (id, _) = apart(&env, None, "daily").await;
        assert_eq!(env.pass().await, 1);
        let first = newest_chat(&env).await;
        env.advance(id, DAY).await;
        let cancel = json!({"session_id": first, "op": "cancel", "id": id});
        let (passed, cancelled) = tokio::join!(
            schedule::pass(&env.chat, &channels),
            env.post("/api/schedules", &cancel)
        );
        assert_eq!(cancelled.status, 200, "round {round}: {cancelled:?}");
        let opened = runs(&env, first).await;
        assert_eq!(passed, Ok(opened.len()), "round {round}");
        assert!(opened.iter().all(|run| run.schedule_id.is_none()));
        assert_eq!(env.due(id).await, None);
    }
    env.finish().await;
}

/// A run cut by a restart fails in its chat, is not repeated, and frees the
/// next one. Revoking the approving device ends the schedule and keeps the
/// chats.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_or_revocation_keeps_the_chats_of_runs() {
    let env = Env::start().await;
    let (id, _) = apart(&env, None, "daily").await;
    env.fakes.plan("codex", TOKEN_A, "hang");
    let before = env.latest().await;
    let pass = Env::spawn_pass(&env.chat);
    let run = loop {
        if let Some(run) = runs(&env, env.session).await.pop() {
            break run.id;
        }
        tokio::time::sleep(super::POLL).await;
    };
    wait_in(&env, run, before, "ai_started").await;
    pass.abort();
    let _ = pass.await;
    chat::recover(&env.pool).await.expect("recover");
    let events = events_in(&env, run, before).await;
    let last = events.last().expect("ending");
    assert_eq!(
        (last.kind.as_str(), last.text.as_str()),
        ("ai_failed", chat::INTERRUPTED)
    );
    assert!(!runs(&env, env.session).await[0].marked, "free again");

    env.fakes.plan("codex", TOKEN_A, "reply");
    let restarted = env.engine();
    let channels = Channels::default();
    assert_eq!(schedule::pass(&restarted, &channels).await, Ok(0));
    env.advance(id, DAY).await;
    assert_eq!(schedule::pass(&restarted, &channels).await, Ok(1));

    Auth::new(env.pool.clone())
        .revoke(env.other)
        .await
        .expect("revoke sponsor");
    assert_eq!(env.count("croffle.schedules").await, 0);
    let opened = runs(&env, env.session).await;
    assert_eq!(opened.len(), 2);
    assert!(opened.iter().all(|run| run.schedule_id.is_none()));
    env.finish().await;
}

/// Each run fails in a chat of its own, where nothing would follow it, but
/// only the last one waits in the Inbox, also once the schedule is gone. A
/// later run that succeeds clears it.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_last_failed_run_needs_attention() {
    let env = Env::start().await;
    let (id, _) = apart(&env, None, "daily").await;
    env.fakes.plan("codex", TOKEN_A, "broken");
    for _ in 0..3 {
        assert_eq!(env.pass().await, 1);
        assert_eq!(failures(&env).await, 1);
        env.advance(id, DAY).await;
    }
    env.fakes.plan("codex", TOKEN_A, "reply");
    assert_eq!(env.pass().await, 1);
    assert_eq!(failures(&env).await, 0);
    let cancel = json!({"session_id": env.session, "op": "cancel", "id": id});
    assert_eq!(env.post("/api/schedules", &cancel).await.status, 200);
    assert_eq!(failures(&env).await, 0);
    env.finish().await;
}

/// Deleting the bot takes the home chat, the chats of its runs, and the
/// schedule along.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_the_bot_deletes_its_runs_with_their_schedule() {
    let env = Env::start().await;
    let (id, _) = apart(&env, None, "daily").await;
    assert_eq!(env.pass().await, 1);
    env.advance(id, DAY).await;
    let run = runs(&env, env.session).await[0].id;
    // A chat that a run opened may be renamed and filed like any other.
    change(
        &env,
        json!({"op": "rename", "kind": "chat", "id": run, "title": "Kept"}),
    )
    .await;
    env.post("/api/bots/delete", &json!({"bot_id": env.bot}))
        .await
        .assert_json(200, r#"{"ok":true}"#);
    assert_eq!(env.due(id).await, None);
    assert_eq!(tree(&env).await["chats"], json!([]));
    assert_eq!(env.pass().await, 0);
    env.finish().await;
}
