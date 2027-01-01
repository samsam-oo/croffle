//! What an answer may read from the platform itself: older messages of the
//! place its question was asked in, where the rules allow it.

use super::*;

const ANSWER: &str = "It was the certificate.";
const ROOT: &str = "1699990000.000100";
const HISTORY: &str = "conversations.history";
const REPLIES: &str = "conversations.replies";
const READ_SLACK: &str = r#"/slack {"op":"history","limit":10}"#;
const READ_DISCORD: &str = r#"/discord {"op":"history","limit":10}"#;

/// A connection whose AI makes the calls `actions` in each run.
async fn reader(provider: &str, reply: &str, actions: &[&str]) -> Live {
    let mut live = Live::with(ANSWER, provider, typing_rules(reply)).await;
    live.c.config.rules.typing = false;
    live.c.config.rules.platform_history = true;
    live.look_up(actions);
    live
}

impl Live {
    pub(super) fn recall(&self, method: &str, after: Duration, reply: Value) {
        let mut past = self.fake.past.lock().expect("past");
        past.insert(method.to_owned(), (after, reply));
    }

    /// The reads of messages since the last look.
    pub(super) fn reads(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.fake.reads.lock().expect("reads"))
    }

    /// The texts that tool call number `at` returned, and all it returned.
    fn found(&self, at: usize) -> (Vec<String>, String) {
        let reply = self.replies().remove(at).expect("messages");
        let (warning, data) = reply.split_once('\n').expect("two lines");
        assert_eq!(warning, UNTRUSTED);
        let data: Value = serde_json::from_str(data).expect("JSON");
        let found = texts(&data["messages"]).into_iter().map(str::to_owned);
        (found.collect(), reply)
    }

    async fn until_replies(&self, count: usize) {
        let replied = async {
            while self.replies().len() < count {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(10), replied)
            .await
            .unwrap_or_else(|_| panic!("not {count} replies"));
    }
}

pub(super) fn said(ts: &str, user: &str, text: &str) -> Value {
    json!({ "type": "message", "user": user, "text": text, "ts": ts, "team": TEAM })
}

fn below(root: &str, mut message: Value) -> Value {
    message["thread_ts"] = root.into();
    message
}

/// A page of Slack messages, in the order Slack gives them.
pub(super) fn page(messages: &[Value]) -> Value {
    json!({ "ok": true, "messages": messages, "has_more": false })
}

fn posted_in(room: &str, id: &str, author: &str, text: &str) -> Value {
    json!({
        "id": id, "channel_id": room, "type": 0, "content": text,
        "timestamp": "2015-01-01T00:00:00.000000+00:00", "edited_timestamp": null,
        "author": { "id": author, "username": "someone" },
        "mentions": [], "mention_roles": [], "attachments": [], "embeds": [], "flags": 0,
    })
}

#[tokio::test]
async fn an_alert_from_before_is_read_in_the_channel_of_the_question() {
    let live = reader(
        "slack",
        "thread",
        &[
            READ_SLACK,
            "/channel-context",
            READ_DISCORD,
            r#"/slack {"op":"history","channel":"C0OTHER"}"#,
            r#"/slack {"op":"send","text":"hi"}"#,
            "/run ls",
        ],
    )
    .await;
    let old = page(&[
        said("1699990300.000100", USER, &shaped()),
        said("1699990200.000100", "U0STRANGER", "a stranger's word"),
        said(ROOT, USER, "checkout is down"),
    ]);
    live.recall(HISTORY, Duration::ZERO, old);
    let m = asked("what broke before?");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));

    let (found, reply) = live.found(0);
    assert!(found.contains(&"checkout is down".to_owned()));
    assert!(!reply.contains("stranger") && !reply.contains(&shaped()));
    assert!(!reply.contains("xoxb-fake") && !reply.contains("xapp-fake"));
    let replies = live.replies();
    assert_eq!(replies.len(), 6);
    assert!(replies[1..].iter().all(Result::is_err));
    let reads = live.reads();
    assert_eq!(names(&reads), [HISTORY]);
    assert_eq!(reads[0].1["channel"], LIVE_ROOM);

    // What the filters need, and only here.
    assert_eq!(live.modes(), ["scoped"]);
    let data = live.asked().remove(0);
    assert_eq!(data["message"]["id"], MESSAGE);
    assert!(data["now"].as_u64().is_some_and(|now| now > 1_700_000_000));
    let calls = live.calls();
    assert_eq!(names(&calls), ["chat.postMessage"]);
    assert_eq!(calls[0].1["thread_ts"], MESSAGE);
    assert_eq!(calls[0].1["text"], ANSWER);
    live.db.drop().await;
}

#[tokio::test]
async fn a_thread_is_read_only_for_an_answer_that_stays_in_it() {
    let mut live = reader("slack", "same", &[READ_SLACK]).await;
    let thread = page(&[
        below(ROOT, said(ROOT, USER, "checkout is down")),
        below(
            ROOT,
            said("1699990100.000100", USER, "only between us here"),
        ),
    ]);
    live.recall(REPLIES, Duration::ZERO, thread);
    let everywhere = page(&[said("1699990200.000100", USER, "elsewhere")]);
    live.recall(HISTORY, Duration::ZERO, everywhere);

    let m = within(ROOT, asked("what broke?"));
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    let (found, _) = live.found(0);
    assert!(found.contains(&"only between us here".to_owned()));
    assert!(!found.contains(&"elsewhere".to_owned()));
    let reads = live.reads();
    assert!(!reads.is_empty());
    for (method, asked) in &reads {
        assert_eq!(method, REPLIES);
        assert_eq!(asked["channel"], LIVE_ROOM);
        assert_eq!(asked["ts"], ROOT);
    }
    assert_eq!(live.asked()[0]["message"]["thread"], ROOT);

    // Seen in the channel, the answer could tell what the thread said.
    for (id, reply, broadcast) in [
        ("1700000000.000300", "channel", false),
        ("1700000000.000400", "same", true),
    ] {
        live.c.config.rules.reply = reply.to_owned();
        live.c.config.rules.broadcast = broadcast;
        let m = within(ROOT, asked_as(id));
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "{id}");
        assert_eq!(live.modes().last().expect("a run"), "isolated", "{id}");
        assert!(live.replies().last().expect("a reply").is_err(), "{id}");
        assert!(live.reads().is_empty(), "{id}");
        let data = live.asked().pop().expect("a prompt");
        assert!(data.get("now").is_none() && data["message"].get("id").is_none());
    }
    live.db.drop().await;
}

#[tokio::test]
async fn the_thread_below_a_question_is_read_only_for_an_answer_in_it() {
    let mut live = reader("slack", "thread", &[r#"/slack {"op":"thread"}"#]).await;
    for (id, reply, broadcast, allowed) in [
        ("1700000001.000100", "thread", false, true),
        ("1700000002.000100", "thread", true, false),
        ("1700000003.000100", "same", false, false),
        ("1700000004.000100", "channel", false, false),
    ] {
        live.c.config.rules.reply = reply.to_owned();
        live.c.config.rules.broadcast = broadcast;
        let thread = page(&[
            below(id, said(id, USER, "what shipped?")),
            below(id, said("1700000009.000100", USER, "between us")),
        ]);
        live.recall(REPLIES, Duration::ZERO, thread);
        assert_eq!(live.process(&live.state, &asked_as(id)).await, Ok(()));
        // The channel itself could be read for each of them.
        assert_eq!(live.modes().last().expect("a run"), "scoped", "{id}");
        let read = live.replies().pop().expect("a reply");
        let reads = live.reads();
        if allowed {
            assert!(read.expect("messages").contains("between us"), "{id}");
            assert_eq!(names(&reads), [REPLIES], "{id}");
            assert_eq!(reads[0].1["ts"], id);
        } else {
            assert_eq!(read, Err("forbidden".to_owned()), "{id}");
            assert!(reads.is_empty(), "{id}");
        }
    }
    live.db.drop().await;
}

#[tokio::test]
async fn older_messages_are_read_for_every_sender_and_only_where_that_is_on() {
    let mut live = reader("slack", "thread", &[READ_SLACK]).await;
    live.recall(HISTORY, Duration::ZERO, page(&[]));
    live.c.config.all_users = true;
    live.c.config.rules.read_bots = true;
    live.c.config.rules.read_webhooks = true;
    live.c.config.rules.answer_bots = true;
    let allowed = live.c.config.rules.clone();
    let mut off = allowed.clone();
    off.platform_history = false;
    let mut bare = allowed.clone();
    bare.context = 0;
    let bot = Incoming {
        sender: "U0OTHERBOT".to_owned(),
        bot: true,
        ..asked_as("1700000003.000100")
    };
    let hook = Incoming {
        mentioned: true,
        ..alert(asked_as("1700000004.000100"))
    };
    for (rules, m, scoped) in [
        (off.clone(), asked_as("1700000001.000100"), false),
        (bare, asked_as("1700000002.000100"), false),
        (allowed.clone(), bot, true),
        (allowed.clone(), hook, true),
        (allowed.clone(), asked_as("1700000005.000100"), true),
    ] {
        live.c.config.rules = rules;
        let id = m.id.clone();
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "{id}");
        let mode = if scoped { "scoped" } else { "isolated" };
        assert_eq!(live.modes().last().expect("a run"), mode, "{id}");
        let read = live.replies().pop().expect("a reply");
        assert_eq!(read.is_ok(), scoped, "{id}");
        assert_eq!(live.reads().len(), usize::from(scoped), "{id}");
    }

    // The rules of the room count, not those around it.
    live.c.config.rules = allowed;
    let rooms = &mut live.c.config.overrides;
    rooms.insert(LIVE_ROOM.to_owned(), off);
    let m = asked_as("1700000006.000100");
    assert_eq!(live.process(&live.state, &m).await, Ok(()));
    assert_eq!(live.modes().last().expect("a run"), "isolated");
    assert!(live.reads().is_empty());
    live.db.drop().await;
}

#[tokio::test]
async fn failed_reads_count_for_all_runs_of_an_answer() {
    let mut live = reader("slack", "thread", &[READ_SLACK; 3]).await;
    live.follow_updates();
    let pool = &live.db.pool;
    let down = alert(Incoming {
        id: "1699999999.000100".to_owned(),
        ..asked("checkout is down")
    });
    hear(pool, &live.c, &down).await;
    let pause = live.dir.path().join("pause");
    fs::write(&pause, "").expect("make it pause");
    let meanwhile = async {
        live.until_replies(3).await;
        // Makes it start over.
        hear(pool, &live.c, &edit(&down, "checkout is resolved")).await;
        live.until_replies(6).await;
        fs::remove_file(&pause).expect("let it go on");
    };
    let m = asked("what broke?");
    let (done, ()) = tokio::join!(live.process(&live.state, &m), meanwhile);
    assert_eq!(done, Ok(()));
    let codes: Vec<String> = live
        .replies()
        .into_iter()
        .map(|reply| reply.expect_err("no messages"))
        .collect();
    let failed = "unavailable";
    assert_eq!(
        codes,
        [failed, failed, failed, failed, "limited", "limited"]
    );
    // It is answered from what there is.
    assert_eq!(live.asked().len(), 2);
    let calls = live.calls();
    assert_eq!(names(&calls), ["chat.postMessage"]);
    assert_eq!(calls[0].1["text"], ANSWER);
    live.db.drop().await;
}

#[tokio::test]
async fn nothing_read_reaches_the_ai_once_the_connection_changed() {
    let live = reader("slack", "thread", &[READ_SLACK]).await;
    let old = page(&[said(ROOT, USER, "checkout is down")]);
    live.recall(HISTORY, Duration::from_millis(500), old);
    let changed = async {
        let asked = async {
            while live.fake.reads.lock().expect("reads").is_empty() {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(10), asked)
            .await
            .expect("a read");
        sqlx::query(
            "UPDATE croffle.channel_connections SET revision = revision + 1, \
             config = jsonb_set(config, '{enabled}', 'false')",
        )
        .execute(&live.db.pool)
        .await
        .expect("change the connection");
    };
    let m = asked("what broke?");
    let (done, ()) = tokio::join!(live.process(&live.state, &m), changed);
    assert_eq!(done, Err(Fault::Conflict));
    assert!(live.replies().iter().all(Result::is_err));
    assert!(live.calls().is_empty());
    live.db.drop().await;
}

#[tokio::test]
async fn discord_reads_the_room_the_thread_or_the_direct_message() {
    let thread = r#"/discord {"op":"thread"}"#;
    let actions = [READ_DISCORD, thread, "/channel-context", READ_SLACK];
    let mut live = reader("discord", "thread", &actions).await;
    live.c.config.rules.dm = true;
    for (room, text) in [
        (GUILD_ROOM, "in the room"),
        (GUILD_THREAD, "in the thread"),
        (GUILD_DIRECT, "between two"),
        ("204", "below the question"),
    ] {
        let path = format!("channels/{room}/messages");
        let old = json!([posted_in(room, "150", GUILD_USER, text)]);
        live.recall(&path, Duration::ZERO, old);
    }
    // Another answer opened it before.
    let threads = &live.fake.threads;
    threads.lock().expect("threads").insert("204".to_owned());
    let question = |id: &str| Incoming {
        room: GUILD_ROOM.to_owned(),
        ..message(id, GUILD_USER, "what broke?")
    };
    let direct = Incoming {
        room: GUILD_DIRECT.to_owned(),
        dm: true,
        ..question("206")
    };
    // The message, and what its history and its thread hold.
    let cases = [
        (
            question("204"),
            "in the room",
            GUILD_ROOM,
            Some(("below the question", "204")),
        ),
        (
            within(GUILD_THREAD, question("205")),
            "in the thread",
            GUILD_THREAD,
            Some(("in the thread", GUILD_THREAD)),
        ),
        (direct, "between two", GUILD_DIRECT, None),
    ];
    for (at, (m, text, place, below)) in cases.into_iter().enumerate() {
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "case {at}");
        let first = at * actions.len();
        assert_eq!(live.found(first).0, [text], "case {at}");
        let mut expected = vec![format!("channels/{place}/messages")];
        match below {
            Some((text, thread)) => {
                assert_eq!(live.found(first + 1).0, [text], "case {at}");
                expected.push(format!("channels/{thread}/messages"));
            }
            None => assert!(live.replies()[first + 1].is_err(), "case {at}"),
        }
        assert_eq!(names(&live.reads()), expected, "case {at}");
        let refused = &live.replies()[first + 2..first + 4];
        assert!(refused.iter().all(Result::is_err), "case {at}");
    }
    live.db.drop().await;
}

/// The thread that the answer is about to open has no messages yet, which is
/// not the same as one that cannot be read.
#[tokio::test]
async fn a_discord_thread_that_is_not_open_yet_is_empty() {
    let read = [r#"/discord {"op":"thread"}"#];
    let live = reader("discord", "thread", &read).await;
    let path = format!("channels/{GUILD_ROOM}/messages");
    for (at, (id, thread, empty)) in [
        ("207", Value::Null, true),
        (
            "208",
            json!({ "id": "208", "type": 11, "parent_id": GUILD_ROOM }),
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut root = posted_in(GUILD_ROOM, id, GUILD_USER, "what broke?");
        root["thread"] = thread;
        live.recall(&path, Duration::ZERO, json!([root]));
        let m = Incoming {
            room: GUILD_ROOM.to_owned(),
            ..message(id, GUILD_USER, "what broke?")
        };
        assert_eq!(live.process(&live.state, &m).await, Ok(()), "{id}");
        if empty {
            assert!(live.found(at).0.is_empty(), "{id}");
        } else {
            assert!(live.replies()[at].is_err(), "{id}");
        }
    }
    live.db.drop().await;
}
