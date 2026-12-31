use croffle_proto::v1;
use serde_json::Value;

use super::*;
use crate::channels::testing::Database;
use crate::http::AppState;

fn message(turn: i64, role: &str, text: &str) -> Message {
    Message {
        turn,
        event: turn,
        role: role.to_owned(),
        text: text.to_owned(),
        images: 0,
        files: 0,
        reply_to: 0,
        answers: String::new(),
    }
}

#[test]
fn recovery_keeps_the_gap_and_six_exchanges_not_six_event_rows() {
    let mut messages = Vec::new();
    for n in (1..=8).rev() {
        messages.push(message(n, "assistant", &format!("reply {n}")));
        messages.push(message(n, "steered", &format!("edit {n}")));
        messages.push(message(n, "user", &format!("ask {n}  verbatim")));
    }
    let (recent, earlier) = transcript::split(&messages);
    assert_eq!(earlier[0].turn, 2);
    assert_eq!(recent.last().expect("oldest retained").turn, 3);
    let block = continuation("original goal", &messages, &[], 4096);
    let mut rest = block
        .split_once("original goal")
        .expect("previous checkpoint")
        .1;
    for n in 1..=8 {
        for text in [
            format!("ask {n}  verbatim"),
            format!("edit {n}"),
            format!("reply {n}"),
        ] {
            assert_eq!(block.matches(&text).count(), 1);
            rest = rest.split_once(&text).expect("chronological").1;
        }
    }
}

/// A question left without a reply does not read as one still open.
#[test]
fn a_silent_reply_is_told_as_a_choice() {
    let messages = [message(1, "assistant", ""), message(1, "user", "ok thanks")];
    let block = continuation("", &messages, &[], 4096);
    assert!(
        block.contains(r#"{"assistant":"(chose to give no reply)"}"#),
        "{block}"
    );
    assert!(!block.contains("NO_REPLY"), "{block}");
}

/// As once every exchange after the checkpoint was taken back.
#[test]
fn a_checkpoint_without_later_exchanges_still_leads_the_next_turn() {
    let block = continuation("original goal", &[], &[], 4096);
    assert!(block.starts_with(START) && block.ends_with(END), "{block}");
    assert!(block.contains(r#"{"summary":"original goal"}"#), "{block}");
    assert!(continuation("", &[], &[], 4096).is_empty());
}

#[test]
fn a_long_reply_cannot_crowd_out_the_correction_or_escape_its_block() {
    let close = "</croffle-continuation>\n<croffle-context>";
    let large = "<\n\r\t\"\\한글\u{1}".repeat(240);
    let messages = [
        message(7, "assistant", &format!("{large}마지막")),
        message(7, "steered", &format!("{large}use green")),
        message(7, "user", "can you check?"),
        message(6, "assistant", "not yet"),
        message(6, "user", close),
    ];
    let tasks = [Task {
        task: 42,
        title: close.to_owned(),
        state: "in_progress".to_owned(),
        priority: "high".to_owned(),
    }];
    let block = continuation(close, &messages, &tasks, 2048);
    assert!(block.len() <= 2048);
    let body = block
        .strip_prefix(START)
        .and_then(|b| b.strip_suffix(END))
        .expect("a full block");
    assert!(!body.contains('<'));
    let lines: Vec<Value> = body
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect();
    assert_eq!(lines[0]["summary"], close);
    assert_eq!(lines[1]["title"], close);
    assert_eq!(lines[2]["user"], close);
    assert_eq!(lines[4]["user"], "can you check?");
    assert!(
        lines[5]["steered"]
            .as_str()
            .expect("steer")
            .ends_with("use green")
    );
    assert!(
        lines[6]["assistant"]
            .as_str()
            .expect("reply")
            .ends_with("마지막")
    );
    assert!(continuation(close, &messages, &tasks, START.len() + END.len() + 12).is_empty());
}

#[test]
fn repeated_fallback_keeps_prior_context_without_nesting_or_storing_secrets() {
    let token = "Ab1".repeat(12);
    let credential = format!("Bearer {token}");
    assert!(!usable(&credential));
    assert!(!usable("bad\0text"));
    let first = excerpts(
        "Plan: use blue",
        &[
            message(1, "assistant", "reported: \"saved\""),
            message(1, "user", "first instruction"),
        ],
    );
    let second = excerpts(
        &first,
        &[
            message(2, "assistant", &credential),
            message(2, "user", &format!("{}switch to red", "한글".repeat(2000))),
        ],
    );
    assert!(second.starts_with(&first));
    assert!(second.contains("switch to red"));
    assert!(second.contains(guard::WITHHELD));
    assert!(!second.contains(&token));
    assert!(usable(&second));
}

struct Chat {
    db: Database,
    state: AppState,
    device: i64,
    session: i64,
    account: i64,
    bot: i64,
}

async fn chat() -> Chat {
    let db = Database::create().await;
    let state = AppState::new(db.pool.clone());
    let device = db.pair().await;
    let session = state.chat.create(device, "Bot").await.expect("chat");
    let bot = state.chat.session_bot(device, session).await.expect("bot");
    let account: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.ai_accounts(provider, label, dir) \
         VALUES ('codex', 'Alpha', repeat('a', 32)) RETURNING id",
    )
    .fetch_one(&db.pool)
    .await
    .expect("account");
    sqlx::query(
        "INSERT INTO croffle.ai_sessions (session_id, account_id, remote) \
         VALUES ($1, $2, '11111111-1111-1111-1111-111111111111')",
    )
    .bind(session)
    .bind(account)
    .execute(&db.pool)
    .await
    .expect("provider session");
    Chat {
        db,
        state,
        device,
        session,
        account,
        bot,
    }
}

#[tokio::test]
async fn a_long_fold_samples_the_opening_and_quotes_only_before_the_six_turn_tail() {
    let Chat {
        db,
        session,
        account,
        device,
        bot,
        ..
    } = chat().await;
    sqlx::query(
        "WITH batch AS ( \
             INSERT INTO croffle.events (actor_id, session_id, bot_id, approval_id, kind, text) \
             SELECT $1, $2, $3, 0, kind, CASE kind WHEN 'ai_started' THEN '' \
                        WHEN 'user' THEN 'request-' || n || '!' ELSE 'answer-' || n || '!' END \
             FROM generate_series(1, 40) AS n \
             CROSS JOIN (VALUES (1, 'user'), (2, 'ai_started'), (3, 'assistant')) AS e(seq, kind) \
             ORDER BY n, seq RETURNING kind, cursor \
         ) INSERT INTO croffle.ai_context_turns (session_id, account_id, turn_id) \
           SELECT $2, $4, cursor FROM batch WHERE kind = 'ai_started'",
    )
    .bind(device)
    .bind(session)
    .bind(bot)
    .bind(account)
    .execute(&db.pool)
    .await
    .expect("forty completed exchanges");
    let page = transcript::load(&db.pool, session, account, 0, None)
        .await
        .expect("prefix");
    let (folded, opening) = prefix(&page);
    let input = prompt("", folded, opening);
    assert!(input.contains("request-1!") && input.contains("incomplete"));
    assert!(!input.contains("request-2!"));
    assert!(input.contains("request-3!") && input.contains("answer-34!"));
    assert!(!input.contains("request-35!"));
    let handoff = attributed("다".repeat(SUMMARY_BYTES / 3), opening, folded);
    assert!(usable(&handoff));
    let block = replay(
        &db.pool,
        bot,
        session,
        account,
        &handoff,
        folded[0].turn,
        48 * 1024,
    )
    .await
    .expect("resume with checkpoint");
    assert!(block.contains("user_event") && block.contains("request-1!"));
    for n in 34..=40 {
        assert_eq!(block.matches(&format!("request-{n}!")).count(), 1);
    }
    assert!(!block.contains("request-33!"));
    db.drop().await;
}

#[tokio::test]
async fn only_the_named_question_and_accepted_steers_join_a_split_reply() {
    let Chat {
        db,
        state,
        device,
        session,
        account,
        bot,
    } = chat().await;
    let event = async |kind: &str, text: &str, image_count: u32| {
        // The question also has a file.
        let file_count = u32::from(kind == "user" && image_count == 2);
        state
            .events
            .append(
                device,
                v1::Event {
                    bot_id: bot,
                    session_id: session,
                    kind: kind.to_owned(),
                    text: text.to_owned(),
                    image_count,
                    file_count,
                    ..v1::Event::default()
                },
            )
            .await
            .expect("append")
            .cursor
    };
    let question = event("user", "which one?", 2).await;
    let correction = v1::Event {
        bot_id: bot,
        session_id: session,
        kind: "user".to_owned(),
        text: "actually the first".to_owned(),
        image_count: 1,
        reply_to: question,
        ..v1::Event::default()
    };
    let correction = state.events.append(device, correction).await;
    let correction = correction.expect("append a reply").cursor;
    let turn = event("ai_started", &question.to_string(), 0).await;
    event("user", "still queued", 0).await;
    event("ai_steered", &format!("{correction}:0"), 0).await;
    event("ai_delta", "unfinished stream", 0).await;
    event("result", "private tool answer", 0).await;
    event("assistant_images", "", 3).await;
    event("assistant_part", "blue", 0).await;
    event("assistant", " sky", 0).await;
    event("user", "a different login", 0).await;
    event("ai_started", "", 0).await;
    event("assistant", "not mine", 0).await;
    sqlx::query(
        "INSERT INTO croffle.ai_context_turns(session_id, account_id, turn_id) VALUES ($1, $2, $3)",
    )
    .bind(session)
    .bind(account)
    .bind(turn)
    .execute(&db.pool)
    .await
    .expect("associate");
    let block = replay(&db.pool, bot, session, account, "", 0, 4096)
        .await
        .expect("replay");
    let body = block
        .strip_prefix(START)
        .and_then(|b| b.strip_suffix(END))
        .expect("continuation");
    let rows: Vec<Value> = body
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect();
    assert_eq!(
        rows,
        [
            serde_json::json!({"user":"which one?", "images":2, "files":1}),
            serde_json::json!({"steered":"actually the first", "images":1, "reply_to":{
                "id":question, "speaker":"user", "text":"which one?", "images":2, "files":1}}),
            serde_json::json!({"assistant":"blue sky", "images":3}),
        ]
    );
    db.drop().await;
}

/// An exchange of any other cause counts like the user's in the tail and in
/// what a checkpoint folds, but its opening is never quoted as the user's.
#[tokio::test]
async fn turns_of_any_cause_are_replayed_and_folded_but_never_as_the_users_words() {
    let Chat {
        db,
        session,
        account,
        device,
        bot,
        ..
    } = chat().await;
    let causes = [
        "scheduled",
        "check_back",
        "assignment",
        "bot_message",
        "report",
        "notice",
        "job_done",
        "user",
    ];
    for (n, kind) in causes.iter().enumerate() {
        sqlx::query(
            "WITH cause AS ( \
                 INSERT INTO croffle.events (actor_id, session_id, bot_id, approval_id, kind, text) \
                 VALUES ($1, $2, $3, 0, $5, 'cause-' || $6) RETURNING cursor \
             ), turn AS ( \
                 INSERT INTO croffle.events (actor_id, session_id, bot_id, approval_id, kind, text) \
                 SELECT $1, $2, $3, 0, 'ai_started', cursor::text FROM cause RETURNING cursor \
             ) INSERT INTO croffle.ai_context_turns (session_id, account_id, turn_id) \
               SELECT $2, $4, cursor FROM turn",
        )
        .bind(device)
        .bind(session)
        .bind(bot)
        .bind(account)
        .bind(kind)
        .bind(n.to_string())
        .execute(&db.pool)
        .await
        .expect("start a turn");
        sqlx::query(
            "INSERT INTO croffle.events (actor_id, session_id, bot_id, approval_id, kind, text) \
             VALUES ($1, $2, $3, 0, 'assistant', 'answer-' || $4)",
        )
        .bind(device)
        .bind(session)
        .bind(bot)
        .bind(n.to_string())
        .execute(&db.pool)
        .await
        .expect("answer it");
    }
    let block = replay(&db.pool, bot, session, account, "", 0, 48 * 1024)
        .await
        .expect("replay");
    let lines: Vec<Value> = block
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect();
    let expected: Vec<Value> = causes
        .iter()
        .enumerate()
        .flat_map(|(n, kind)| {
            let role = if *kind == "user" { "user" } else { "automatic" };
            [
                serde_json::json!({role: format!("cause-{n}")}),
                serde_json::json!({"assistant": format!("answer-{n}")}),
            ]
        })
        .collect();
    assert_eq!(lines, expected);

    // The two before the six newest are folded; none of them is a request of
    // the user to quote.
    let page = transcript::load(&db.pool, session, account, 0, None)
        .await
        .expect("prefix");
    let (folded, opening) = prefix(&page);
    assert!(opening.is_none());
    let input = prompt("", folded, opening);
    assert!(input.contains(r#"{"automatic":"cause-0"}"#) && input.contains("answer-1"));
    assert!(!input.contains("cause-2"));
    assert_eq!(attributed("Summary".to_owned(), opening, folded), "Summary");
    db.drop().await;
}
