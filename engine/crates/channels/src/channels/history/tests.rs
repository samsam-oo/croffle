use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use tokio::net::TcpListener;
use url::Url;

use super::*;
use crate::channels::mocks::Loopback;
use crate::channels::registry::Secrets;
use crate::ingress::IngressPolicy;
use croffle_engine_core::testing::Database;

const SLACK_ROOM: &str = "C0TESTROOM";
const SLACK_USER: &str = "U0TESTUSER";
const TS: &str = "1700000000.000100";

/// A Discord connection of the bot `900` to room `100` for user `7`, with
/// `changes` to its configuration.
fn discord(changes: Value) -> Connection {
    let mut config = json!({
        "name": "Home", "provider": "discord", "owner": 1, "enabled": true,
        "rooms": ["100"], "users": ["7"],
    });
    merge(&mut config, changes);
    connection("900", config)
}

fn slack(changes: Value) -> Connection {
    let mut config = json!({
        "name": "Home", "provider": "slack", "owner": 1, "enabled": true,
        "rooms": [SLACK_ROOM], "users": [SLACK_USER],
    });
    merge(&mut config, changes);
    connection("U0TESTBOT", config)
}

fn merge(config: &mut Value, changes: Value) {
    let (Value::Object(config), Value::Object(changes)) = (config, changes) else {
        panic!("not objects");
    };
    config.extend(changes);
}

fn connection(identity: &str, config: Value) -> Connection {
    Connection {
        id: "0".repeat(32),
        revision: 1,
        sponsor: 1,
        identity: identity.to_owned(),
        generation: String::new(),
        config: serde_json::from_value(config).expect("a configuration"),
    }
}

fn room(room: &str) -> Target<'_> {
    Target {
        room,
        thread: None,
        in_thread: false,
        direct: None,
    }
}

fn query(provider: &str, op: &str, fields: Value) -> Query {
    parse(provider, op, fields).unwrap_or_else(|fault| panic!("{op}: {fault}"))
}

/// A message of user `7` with a known lack of roles.
fn said(id: &str, text: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        author: "7".to_owned(),
        text: text.to_owned(),
        at: at("discord", id).unwrap_or_default(),
        roles: Some(Vec::new()),
        ..Entry::default()
    }
}

fn found(messages: Vec<Entry>) -> Page {
    Page {
        messages,
        ..Page::default()
    }
}

fn shown(page: &Value) -> Vec<&str> {
    let messages = page["messages"].as_array().expect("messages");
    messages
        .iter()
        .map(|message| message["id"].as_str().expect("id"))
        .collect()
}

/// The Discord ID of the first message of a second.
fn snowflake(seconds: u64) -> String {
    ((seconds * 1000 - DISCORD_EPOCH) << 22).to_string()
}

#[test]
fn an_action_is_one_command_of_its_own_provider() {
    let asked = parse_action("slack", r#"/slack {"op":"history"}"#).expect("query");
    assert_eq!((asked.op.as_str(), asked.limit), ("history", 10));
    let asked = parse_action("discord", r#"/discord {"op":"around","message":"5"}"#);
    let asked = asked.expect("query");
    assert_eq!((asked.message.as_deref(), asked.limit), (Some("5"), 11));

    for action in [
        r#"/discord {"op":"history"}"#,
        r#"/slackbot {"op":"history"}"#,
        r#" /slack {"op":"history"}"#,
        r#"slack {"op":"history"}"#,
        "/slack",
        "/channel-context",
        "/run ls",
        r#"/slack {"op":"send","channel":"C0TESTROOM","text":"hi"}"#,
        r#"/slack {"op":"recent"}"#,
    ] {
        let refused = parse_action("slack", action).err();
        assert_eq!(refused, Some(Fault::Forbidden), "{action}");
    }
    for action in [
        "/slack history",
        r#"/slack ["history"]"#,
        r#"/slack {"limit":5}"#,
        r#"/slack {"op":1}"#,
        r#"/slack {"op":"history"} {"op":"history"}"#,
        r#"/slack {"op":"history"}; /run ls"#,
        // Which of the two counts must not depend on the reader.
        r#"/slack {"op":"history","op":"search"}"#,
        r#"/slack {"op":"history","limit":5,"limit":6}"#,
        r#"/slack {"op":"history","channel":"C0OTHERROOM"}"#,
        r#"/slack {"op":"history","thread":"1700000000.000100"}"#,
        r#"/slack {"op":"history","connection_id":"1"}"#,
    ] {
        let refused = parse_action("slack", action).err();
        assert_eq!(refused, Some(Fault::Invalid), "{action}");
    }
    let padded = format!(
        r#"/slack {{"op":"history"{}}}"#,
        " ".repeat(MAX_ACTION_BYTES)
    );
    assert_eq!(parse_action("slack", &padded).err(), Some(Fault::Invalid));
}

#[test]
fn each_op_takes_only_its_own_fields_within_bounds() {
    for (op, fields) in [
        ("history", json!({})),
        (
            "history",
            json!({"limit": 15, "cursor": TS, "since": 1, "until": 2}),
        ),
        ("thread", json!({"limit": 1})),
        ("message", json!({"message": TS})),
        ("around", json!({"message": TS, "limit": 3})),
        ("search", json!({"query": "deploy"})),
        ("search", json!({"author": SLACK_USER, "limit": 5})),
        ("search", json!({"author": "B0TESTAPP"})),
        ("search", json!({"since": 1})),
    ] {
        assert!(parse("slack", op, fields.clone()).is_ok(), "{op} {fields}");
    }
    for (op, fields) in [
        ("history", json!({"limit": 0})),
        ("history", json!({"limit": 16})),
        ("history", json!({"limit": -1})),
        ("history", json!({"limit": 1.5})),
        ("history", json!({"message": TS})),
        ("history", json!({"query": "deploy"})),
        ("history", json!({"author": SLACK_USER})),
        ("history", json!({"since": 0})),
        ("history", json!({"until": -5})),
        ("history", json!({"since": "yesterday"})),
        ("history", json!({"since": 5, "until": 5})),
        // Neither Slack's own cursors nor links lead anywhere.
        ("history", json!({"cursor": "bmV4dF90czoxNzAw"})),
        (
            "history",
            json!({"cursor": "https://example.com/1700000000.000100"}),
        ),
        ("history", json!({"cursor": ""})),
        ("history", json!([])),
        ("message", json!({})),
        ("message", json!({"message": TS, "limit": 1})),
        ("message", json!({"message": "1700000000"})),
        ("message", json!({"message": TS, "cursor": TS})),
        ("around", json!({"limit": 5})),
        ("around", json!({"message": TS, "limit": 2})),
        ("around", json!({"message": TS, "since": 1})),
        ("search", json!({})),
        ("search", json!({"limit": 5})),
        ("search", json!({"cursor": TS})),
        ("search", json!({"query": "  "})),
        ("search", json!({"query": "a".repeat(MAX_QUERY_BYTES + 1)})),
        ("search", json!({"query": "a", "author": "someone"})),
        (
            "search",
            json!({"query": format!("Bearer {}", "Ab1".repeat(8))}),
        ),
        ("recent", json!({})),
    ] {
        let refused = parse("slack", op, fields.clone()).err();
        assert_eq!(refused, Some(Fault::Invalid), "{op} {fields}");
    }
    let trimmed = query("slack", "search", json!({"query": " a b "}));
    assert_eq!(trimmed.query.as_deref(), Some("a b"));
    // The IDs of one provider mean nothing at the other.
    assert!(parse("discord", "message", json!({"message": TS})).is_err());
    assert!(parse("slack", "message", json!({"message": "5"})).is_err());
    assert!(parse("telegram", "history", json!({})).is_err());
}

#[test]
fn ids_tell_when_a_message_was_written() {
    assert_eq!(at("discord", "175928847299117063"), Some(1_462_015_105));
    assert_eq!(at("slack", TS), Some(1_700_000_000));
    for id in ["", "0", "01", "+5", "5/..", "99999999999999999999", TS] {
        assert_eq!(at("discord", id), None, "{id}");
    }
    for id in ["", ".", "5", "5.", ".5", "5.a", "-5.1", "1.2.3"] {
        assert_eq!(at("slack", id), None, "{id}");
    }
}

#[test]
fn only_places_the_connection_reaches_are_read() {
    let history = query("discord", "history", json!({}));
    let thread = |thread| Target {
        thread: Some(thread),
        ..room("100")
    };
    let c = discord(json!({}));
    assert_eq!(reach(&c, room("100"), &history), Ok(()));
    assert_eq!(reach(&c, thread("300"), &history), Ok(()));
    assert_eq!(reach(&c, room("101"), &history), Err(Fault::Forbidden));
    assert_eq!(reach(&c, thread("../5"), &history), Err(Fault::Invalid));
    let within = query("discord", "thread", json!({}));
    assert_eq!(reach(&c, room("100"), &within), Err(Fault::Invalid));
    assert_eq!(reach(&c, thread("300"), &within), Ok(()));

    let open = discord(json!({"all_rooms": true, "blocked_rooms": ["101", "301"]}));
    assert_eq!(reach(&open, room("102"), &history), Ok(()));
    assert_eq!(reach(&open, room("101"), &history), Err(Fault::Forbidden));
    assert_eq!(reach(&open, thread("301"), &history), Err(Fault::Forbidden));
}

#[test]
fn a_direct_message_is_read_only_with_its_own_person() {
    let direct = |room, person| Target {
        room,
        thread: None,
        in_thread: false,
        direct: Some(person),
    };
    let asked = query("discord", "history", json!({}));
    let off = discord(json!({}));
    let on = discord(json!({"rules": {"dm": true}}));
    let forbidden = Err(Fault::Forbidden);
    assert_eq!(reach(&off, direct("500", "7"), &asked), forbidden);
    assert_eq!(reach(&on, direct("500", "7"), &asked), Ok(()));
    assert_eq!(reach(&on, direct("500", "8"), &asked), forbidden);
    let threaded = Target {
        thread: Some("300"),
        ..direct("500", "7")
    };
    assert_eq!(reach(&on, threaded, &asked), forbidden);

    let asked = query("slack", "history", json!({}));
    let on = slack(json!({"rules": {"dm": true}}));
    assert_eq!(reach(&on, direct("D0TESTDM0", SLACK_USER), &asked), Ok(()));
    assert_eq!(
        reach(&on, direct(SLACK_ROOM, SLACK_USER), &asked),
        forbidden
    );
    assert_eq!(reach(&on, room("D0TESTDM0"), &asked), forbidden);

    // Whoever else the connection takes elsewhere is not shown here.
    let c = discord(json!({"users": ["7", "8"], "rules": {"dm": true, "read_bots": true}}));
    let from = |id: &str, author: &str, bot: bool| Entry {
        author: author.to_owned(),
        bot,
        ..said(id, "hi")
    };
    let asked = query("discord", "history", json!({}));
    let all = found(vec![
        from("1", "7", false),
        from("2", "900", true),
        from("3", "8", false),
        from("4", "7", true),
    ]);
    let answer = page(&c, direct("500", "7"), &asked, all).expect("page");
    assert_eq!(shown(&answer), ["1", "2"]);
    assert_eq!(answer["partial"], true);
}

#[test]
fn a_page_shows_only_what_the_connection_takes_and_its_own_posts() {
    let messages = || {
        let by = |id: &str, author: &str| Entry {
            author: author.to_owned(),
            ..said(id, "hi")
        };
        vec![
            by("1", "7"),
            by("2", "8"),
            Entry {
                bot: true,
                ..by("3", "900")
            },
            Entry {
                bot: true,
                ..by("4", "7")
            },
            Entry {
                webhook: true,
                ..by("5", "7")
            },
            Entry {
                roles: Some(vec!["70".to_owned()]),
                ..by("6", "9")
            },
            // A webhook of the bot's own application is not the bot.
            Entry {
                webhook: true,
                ..by("7", "900")
            },
        ]
    };
    let asked = query("discord", "history", json!({}));
    for (changes, expected) in [
        (json!({}), vec!["1", "3"]),
        (json!({"users": []}), vec!["3"]),
        (json!({"roles": ["70"]}), vec!["1", "3", "6"]),
        (json!({"rules": {"read_bots": true}}), vec!["1", "3", "4"]),
        (
            json!({"rules": {"read_webhooks": true}}),
            vec!["1", "3", "5"],
        ),
        // The room's own rules decide there.
        (
            json!({"rules": {"read_bots": true}, "overrides": {"100": {}}}),
            vec!["1", "3"],
        ),
        (
            json!({"all_users": true, "blocked_users": ["7"], "blocked_roles": ["70"]}),
            vec!["2", "3"],
        ),
    ] {
        let c = discord(changes.clone());
        let answer = page(&c, room("100"), &asked, found(messages())).expect("page");
        assert_eq!(shown(&answer), expected, "{changes}");
        assert_eq!(answer["partial"], true, "{changes}");
    }
}

#[test]
fn only_the_app_can_follow_threads_from_visible_channel_messages() {
    let c = discord(json!({"all_rooms": true, "blocked_rooms": ["301"]}));
    let root = |id: &str| Entry {
        thread: Some(id.to_owned()),
        ..said(id, "question")
    };
    let asked = query("discord", "search", json!({"query": "question"}));
    let messages = found(vec![
        root("300"),
        root("301"),
        Entry {
            author: "8".to_owned(),
            ..root("302")
        },
        Entry {
            thread: Some("304".to_owned()),
            ..said("303", "question")
        },
        said("305", "question"),
    ]);
    let answer = page(&c, room("100"), &asked, messages).expect("page");
    assert_eq!(shown(&answer), ["300", "301", "303", "305"]);
    assert_eq!(answer["messages"][0]["thread"], "300");
    for index in 1..4 {
        assert!(answer["messages"][index].get("thread").is_none());
    }

    let isolated = parse_action("discord", r#"/discord {"op":"history"}"#).expect("query");
    let thread = Target {
        thread: Some("300"),
        ..room("100")
    };
    for (target, query) in [(room("100"), &isolated), (thread, &asked)] {
        let answer = page(&c, target, query, found(vec![root("300")])).expect("page");
        assert_eq!(shown(&answer), ["300"]);
        assert!(answer["messages"][0].get("thread").is_none());
    }
}

#[test]
fn an_author_who_may_be_blocked_is_hidden() {
    let asked = query("discord", "history", json!({}));
    let count = |changes: Value, entry: Entry| {
        let c = discord(changes);
        let answer = page(&c, room("100"), &asked, found(vec![entry])).expect("page");
        shown(&answer).len()
    };
    let unknown = || Entry {
        roles: None,
        ..said("1", "hi")
    };
    let open =
        json!({"all_users": true, "blocked_roles": ["71"], "rules": {"read_webhooks": true}});
    assert_eq!(count(open.clone(), unknown()), 0);
    assert_eq!(count(open.clone(), said("1", "hi")), 1);
    let webhook = Entry {
        webhook: true,
        ..unknown()
    };
    assert_eq!(count(open, webhook), 1);
    assert_eq!(count(json!({"all_users": true}), unknown()), 1);
    // Named, or perhaps let in by a role.
    assert_eq!(count(json!({"roles": ["70"]}), unknown()), 1);
    assert_eq!(count(json!({"users": [], "roles": ["70"]}), unknown()), 0);

    let app = || Entry {
        id: TS.to_owned(),
        author: "U0TESTAPP".to_owned(),
        bot: true,
        bot_id: Some("B0TESTAPP".to_owned()),
        ..Entry::default()
    };
    let asked = query("slack", "history", json!({}));
    for (blocked, expected) in [(json!([]), 1), (json!(["B0TESTAPP"]), 0)] {
        let c = slack(json!({
            "all_users": true, "blocked_users": blocked, "rules": {"read_bots": true},
        }));
        let answer = page(&c, room(SLACK_ROOM), &asked, found(vec![app()])).expect("page");
        assert_eq!(shown(&answer).len(), expected);
    }
}

#[test]
fn a_search_matches_text_author_and_time_without_hiding_that_more_exists() {
    let c = discord(json!({"users": ["7", "8"]}));
    let ids: Vec<String> = (0..4).map(|n| snowflake(1_700_000_000 + n)).collect();
    let messages = || {
        vec![
            said(&ids[3], "ÄRGER again"),
            said(&ids[0], "Deploy FAILED"),
            Entry {
                author: "8".to_owned(),
                ..said(&ids[1], "deploy failed too")
            },
            said(&ids[2], "lunch"),
        ]
    };
    let search = |fields: Value| {
        let asked = query("discord", "search", fields);
        page(&c, room("100"), &asked, found(messages())).expect("page")
    };
    for (fields, expected) in [
        (json!({"query": "deploy failed"}), vec![0, 1]),
        (json!({"query": "ärger"}), vec![3]),
        (json!({"query": "deploy", "author": "8"}), vec![1]),
        (
            json!({"since": 1_700_000_001, "until": 1_700_000_003}),
            vec![1, 2],
        ),
        (json!({"query": "nothing"}), vec![]),
    ] {
        let answer = search(fields.clone());
        let expected: Vec<&str> = expected
            .into_iter()
            .map(|n: usize| ids[n].as_str())
            .collect();
        assert_eq!(shown(&answer), expected, "{fields}");
        assert_eq!(answer["partial"], false, "{fields}");
    }

    // A search cannot find out what a withheld or hidden message says.
    let secret = format!("the password=hunter2{}", "Ab1".repeat(4));
    for hidden in [
        said("5", &secret),
        Entry {
            author: "9".to_owned(),
            ..said("5", "hunter2")
        },
    ] {
        let asked = query("discord", "search", json!({"query": "hunter2"}));
        let answer = page(&c, room("100"), &asked, found(vec![hidden])).expect("page");
        assert!(shown(&answer).is_empty());
        assert_eq!(answer["partial"], true);
    }
}

#[test]
fn the_cursor_survives_filtering_and_ends_with_the_time_range() {
    let boundary = snowflake(1_700_000_000);
    let c = discord(json!({}));
    let next = |op: &str, fields: Value| {
        let page_found = Page {
            messages: vec![Entry {
                author: "8".to_owned(),
                ..said(&boundary, "hi")
            }],
            next_cursor: Some(boundary.clone()),
            partial: false,
        };
        let asked = query("discord", op, fields);
        page(&c, room("100"), &asked, page_found).expect("page")
    };
    let answer = next("history", json!({}));
    assert!(shown(&answer).is_empty());
    assert_eq!(answer["next_cursor"], json!(boundary));
    assert_eq!(answer["direction"], "older");
    let answer = next("search", json!({"query": "x", "since": 1_700_000_000}));
    assert_eq!(answer["next_cursor"], json!(boundary));
    let answer = next("history", json!({"since": 1_700_000_001}));
    assert_eq!(answer["next_cursor"], Value::Null);

    // A Slack thread is read from its start, so it ends at `until`.
    let c = slack(json!({}));
    let thread = Target {
        thread: Some(TS),
        ..room(SLACK_ROOM)
    };
    for (until, more) in [(1_700_000_001, true), (1_700_000_000, false)] {
        let asked = query("slack", "thread", json!({"until": until}));
        let page_found = Page {
            next_cursor: Some("1700000000.000900".to_owned()),
            ..Page::default()
        };
        let answer = page(&c, thread, &asked, page_found).expect("page");
        assert_eq!(answer["direction"], "newer");
        assert_eq!(answer["next_cursor"].is_string(), more, "{until}");
    }
}

#[test]
fn a_named_message_that_is_hidden_looks_like_a_missing_one() {
    let c = discord(json!({}));
    let hidden = Entry {
        author: "8".to_owned(),
        ..said("2", "hi")
    };
    for op in ["message", "around"] {
        let asked = query("discord", op, json!({"message": "2"}));
        let ask = |messages| page(&c, room("100"), &asked, found(messages));
        assert_eq!(ask(vec![said("1", "hi")]), Err(Fault::Invalid));
        let around = vec![
            said("1", "hi"),
            Entry {
                author: "8".to_owned(),
                ..said("2", "hi")
            },
        ];
        assert_eq!(ask(around), Err(Fault::Invalid));
        let answer = ask(vec![said("10", "c"), said("2", "b"), said("1", "a")]);
        assert_eq!(shown(&answer.expect("page")), ["1", "2", "10"]);
    }
    let asked = query("discord", "message", json!({"message": "2"}));
    let only = page(&c, room("100"), &asked, found(vec![hidden]));
    assert_eq!(only, Err(Fault::Invalid));
}

#[test]
fn credentials_never_show() {
    let c = discord(json!({}));
    let asked = query("discord", "history", json!({}));
    let leaked = said("1", &format!("Authorization: Bearer {}", "Ab1".repeat(8)));
    let answer = page(&c, room("100"), &asked, found(vec![leaked])).expect("page");
    assert_eq!(shown(&answer), ["1"]);
    assert_eq!(answer["messages"][0]["text"], guard::WITHHELD);
    assert_eq!(answer["partial"], true);
}

#[test]
fn channel_excerpts_decode_once_before_the_byte_limit() {
    assert_eq!(
        excerpt("#[42:A%25%5B%5D%40%23] #[43:%23%5B7:안쪽%5D]".to_owned()),
        ("#A%[]@# ##[7:안쪽]".to_owned(), false)
    );
    let text = format!(
        "{}#[42:제목]{}",
        "a".repeat(MAX_TEXT_BYTES - 2),
        "z".repeat(30)
    );
    let (shown, cut) = excerpt(text);
    assert!(cut);
    assert!(shown.ends_with(CUT));
    assert!(!shown.contains("#[42:"));
    assert!(shown.len() <= MAX_TEXT_BYTES);
    assert_eq!(
        excerpt("#[042:title] #[42:bad%2f]".to_owned()),
        ("#[042:title] #[42:bad%2f]".to_owned(), false)
    );
}

#[test]
fn a_full_page_stays_within_its_size() {
    let author = "U12345678901234567890123";
    let c = slack(json!({"users": [author]}));
    let asked = query("slack", "history", json!({"limit": 15}));
    for text in ["é", "\u{1}", "\"\\", "a\n", "👀"] {
        let start = 9_000_000_000_000_000_000;
        let messages = (start..start + 15)
            .map(|at| {
                let id = format!("{at}.000100000000");
                Entry {
                    thread: Some(id.clone()),
                    id,
                    author: author.to_owned(),
                    text: text.repeat(4000),
                    at,
                    ..Entry::default()
                }
            })
            .collect();
        let page_found = Page {
            next_cursor: Some(format!("{start}.000100000000")),
            ..found(messages)
        };
        let answer = page(&c, room(SLACK_ROOM), &asked, page_found).expect("page");
        assert_eq!(shown(&answer).len(), 15);
        assert_eq!(answer["messages"][0]["thread"], answer["next_cursor"]);
        assert_eq!(answer["partial"], true);
        assert!(answer.to_string().len() <= 16 * 1024, "{text:?}");
        let kept = answer["messages"][0]["text"].as_str().expect("text");
        assert!(kept.starts_with(text) && kept.ends_with(CUT) && kept.len() <= MAX_TEXT_BYTES);
    }
    let whole = "a".repeat(MAX_TEXT_BYTES);
    assert_eq!(excerpt(whole.clone()), (whole, false));
}

/// A Discord with one message in room `100`. While the flag is set, the
/// connections change each time it is read.
async fn platform(
    State((pool, changing)): State<(PgPool, Arc<AtomicBool>)>,
    uri: Uri,
) -> (StatusCode, String) {
    let path: Vec<_> = uri.path().trim_start_matches('/').split('/').collect();
    let (status, answer) = match path[..] {
        ["channels", "100"] => (
            StatusCode::OK,
            json!({"id": "100", "type": 0, "guild_id": "1"}),
        ),
        ["channels", "100", "messages"] => {
            if changing.load(Ordering::Relaxed) {
                sqlx::query(
                    "UPDATE croffle.channel_connections SET revision = revision + 1, \
                     config = jsonb_set(config, '{enabled}', 'false')",
                )
                .execute(&pool)
                .await
                .expect("change the connection");
            }
            let message = json!({
                "id": "200", "channel_id": "100", "type": 0, "content": "before the bot came",
                "author": {"id": "7"}, "timestamp": "2015-01-01T00:00:00.000000+00:00",
                "mentions": [], "mention_roles": [], "embeds": [], "attachments": [],
            });
            (StatusCode::OK, json!([message]))
        }
        _ => (StatusCode::NOT_FOUND, Value::Null),
    };
    (status, answer.to_string())
}

#[tokio::test]
async fn nothing_is_answered_once_the_connection_changed() {
    let db = Database::create().await;
    let sponsor = db.pair().await;
    let owner: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('owner', $1) RETURNING id",
    )
    .bind(sponsor)
    .fetch_one(&db.pool)
    .await
    .expect("add a bot");
    let mut config = discord(json!({})).config;
    config.owner = owner;
    let secrets = Secrets {
        token: "not-a-real-token".to_owned(),
        app_token: String::new(),
    };
    let c = registry::insert(&db.pool, sponsor, config, secrets, "900")
        .await
        .expect("add a connection");

    let changing = Arc::new(AtomicBool::new(false));
    let app = Router::new()
        .fallback(platform)
        .with_state((db.pool.clone(), Arc::clone(&changing)));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(crate::server::serve(
        listener,
        app,
        IngressPolicy::default(),
        std::future::pending(),
    ));
    let api = Url::parse(&format!("http://{address}")).expect("URL");
    let _platforms = Loopback::set(api.clone(), api);

    let asked = query("discord", "history", json!({}));
    let answer = read(&db.pool, &c, room("100"), &asked).await.expect("read");
    assert_eq!(answer["messages"][0]["text"], "before the bot came");

    changing.store(true, Ordering::Relaxed);
    let late = read(&db.pool, &c, room("100"), &asked).await;
    assert_eq!(late, Err(Fault::Conflict));
    // From here on it is refused before anything is asked.
    changing.store(false, Ordering::Relaxed);
    let stale = read(&db.pool, &c, room("100"), &asked).await;
    assert_eq!(stale, Err(Fault::Conflict));
    db.drop().await;
}
