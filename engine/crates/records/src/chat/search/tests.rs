use croffle_proto::v1;

use super::*;
use crate::events::Events;
use crate::testing::Database;

#[test]
fn patterns_leave_no_wildcard_of_the_user() {
    let patterns = |q: &str| Query::new(q, false).expect("a query").patterns;
    assert_eq!(patterns("회의 a.b 50%"), [""; 0]);
    assert_eq!(patterns("회의록 100%_x"), ["%회의록%", "%100__x%"]);
    assert_eq!(patterns(r"C:\Temp"), ["%C__Temp%"]);
}

#[test]
fn snippets_are_one_short_line() {
    assert_eq!(snippet(" a\n\n b\t", false, false), "a b");
    assert_eq!(snippet("회의 록", true, true), "…회의 록…");
    let long = snippet(&"가 ".repeat(200), true, false);
    assert_eq!(long.chars().count(), SNIPPET_CHARS + 2);
    assert!(long.starts_with("…가 가") && long.ends_with('…'));
}

#[test]
fn snippets_decode_links_once_before_cutting() {
    assert_eq!(
        snippet("#[9223372036854775807:한%25%5B%5D%40%23]", false, false),
        "#한%[]@#"
    );
    assert_eq!(snippet("#[42:%23%5B7:안%5D]", false, false), "##[7:안]");
    let invalid = "#[0:안] #[42:안%2f] #[42:미완성";
    assert_eq!(snippet(invalid, false, false), invalid);
    assert_eq!(snippet("앞 #[42:미완성", false, true), "앞…");
    assert_eq!(
        snippet(&format!("{}#[42:가%25나]", "앞".repeat(199)), false, false),
        format!("{}#…", "앞".repeat(199))
    );
}

#[test]
fn snippet_windows_recover_tokens_at_every_start_position() {
    let token = format!("#[9223372036854775807:{}]", "%23".repeat(120));
    assert_eq!(token.chars().count(), chat_links::MAX_TOKEN_CHARS);
    let source = format!("{} {token} needle", "가".repeat(500));
    let token_start = 501;
    for inside in 1..token.chars().count() {
        let start = token_start + inside;
        let context = start.saturating_sub(chat_links::MAX_TOKEN_CHARS);
        let lead = start - context;
        let text: String = source
            .chars()
            .skip(context)
            .take(SNIPPET_WINDOW as usize + lead)
            .collect();
        assert_eq!(
            window(&text, lead as i32, context > 0, false),
            format!("…{} needle", "#".repeat(121)),
            "window starts {inside} characters into the token"
        );
    }
    assert_eq!(window("#[42:제목] 뒤", 4, false, false), "#제목 뒤");
    assert_eq!(window("평범한 앞 뒤", 4, false, false), "…앞 뒤");
    assert_eq!(window("앞 #[42:잘린", 0, false, true), "앞…");
}

/// Every page of `q`, each of which reads `messages` first and then stops,
/// and how many of them ended early.
async fn pages(pool: &PgPool, q: &str, messages: i64) -> (Vec<Hit>, usize) {
    let query = Query::new(q, false).expect("a query");
    let budget = Budget {
        messages,
        time: Duration::ZERO,
    };
    let (mut hits, mut partial, mut before) = (Vec::new(), 0, i64::MAX);
    loop {
        let page = find(pool, &query, before, budget).await.expect("search");
        hits.extend(page.results);
        partial += usize::from(page.partial);
        let Some(next) = page.next else {
            assert!(!page.partial);
            return (hits, partial);
        };
        assert!(next < before, "each page goes on");
        before = next;
    }
}

/// Wherever a page ends, also in the middle of an imported message, all
/// pages together give each message once, by reading and by the indexes.
#[tokio::test]
async fn pages_that_end_early_miss_and_repeat_nothing() {
    let db = Database::create().await;
    let device = db.pair().await;
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('Atlas', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(&db.pool)
    .await
    .expect("add a bot");
    let session: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(&db.pool)
            .await
            .expect("add a chat");
    let events = Events::new(db.pool.clone());
    let mut expected = Vec::new();
    for n in 0..30 {
        for (kind, text, named) in [
            ("user", "주간회의록 Report", true),
            ("ai_delta", "주간회의록 report", false),
            ("assistant", "nothing here", false),
            ("import_user_part", "지난회의록 report", false),
            ("import_user_part", "nothing here", false),
            ("import_user_part", "회의록 report", false),
            (
                "import_user",
                if n % 2 == 0 {
                    "end"
                } else {
                    "회의록 REPORT"
                },
                true,
            ),
        ] {
            let event = v1::Event {
                kind: kind.to_owned(),
                bot_id: bot,
                session_id: session,
                text: text.to_owned(),
                ..v1::Event::default()
            };
            let stored = events.append(device, event).await.expect("append");
            if named {
                expected.push(stored.cursor);
            }
        }
    }
    expected.reverse();
    // Two letters are only read, three and more also looked up.
    for (q, looked_up) in [("회의", false), ("회의록 report", true)] {
        for messages in [1, 2, 3, 5, 1000] {
            let (hits, partial) = pages(&db.pool, q, messages).await;
            let cursors: Vec<i64> = hits.iter().map(|hit| hit.cursor).collect();
            assert_eq!(cursors, expected, "{q} by {messages}");
            assert_eq!(partial > 0, !looked_up && messages < 1000);
        }
    }
    db.drop().await;
}

#[tokio::test]
async fn search_windows_hide_ids_without_changing_raw_word_matches() {
    let db = Database::create().await;
    let device = db.pair().await;
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('Atlas', $1) RETURNING id",
    )
    .bind(device)
    .fetch_one(&db.pool)
    .await
    .expect("add a bot");
    let session: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(&db.pool)
            .await
            .expect("add a chat");
    let text = format!(
        "{} #[9223372036854775807:{}] needle #[42:%23%5B7:안%5D]",
        "가".repeat(500),
        "%23".repeat(120)
    );
    let event = Events::new(db.pool.clone())
        .append(
            device,
            v1::Event {
                kind: "user".to_owned(),
                bot_id: bot,
                session_id: session,
                text: text.clone(),
                ..v1::Event::default()
            },
        )
        .await
        .expect("append");
    let query = Query::new("needle", false).expect("a query");
    let page = find(&db.pool, &query, i64::MAX, BUDGET)
        .await
        .expect("search");
    assert_eq!(page.results[0].cursor, event.cursor);
    assert_eq!(
        page.results[0].snippet,
        format!("…{} needle ##[7:안]", "#".repeat(121))
    );
    let query = Query::new("9223372036854775807", false).expect("a raw ID query");
    let indexed = indexed(&db.pool, &query, &query.patterns, i64::MAX, 0)
        .await
        .expect("indexed raw search");
    assert_eq!(indexed.len(), 1);
    let hit = Hit::from(indexed.into_iter().next().expect("a hit"));
    assert_eq!(hit.cursor, event.cursor);
    assert!(!hit.snippet.contains("9223372036854775807"));
    let stored: String = sqlx::query_scalar("SELECT text FROM croffle.events WHERE cursor = $1")
        .bind(event.cursor)
        .fetch_one(&db.pool)
        .await
        .expect("stored text");
    assert_eq!(stored, text);
    let clipped = format!(
        "needle {}#[9223372036854775807:{}]",
        " ".repeat(360),
        "%23".repeat(120)
    );
    Events::new(db.pool.clone())
        .append(
            device,
            v1::Event {
                kind: "assistant".to_owned(),
                bot_id: bot,
                session_id: session,
                text: clipped,
                ..v1::Event::default()
            },
        )
        .await
        .expect("append clipped preview");
    let query = Query::new("needle", false).expect("a query");
    let page = find(&db.pool, &query, i64::MAX, BUDGET)
        .await
        .expect("search");
    assert_eq!(page.results[0].snippet, "needle…");
    db.drop().await;
}

/// However many posts there are, a page reads some of the newest, and a word
/// the index has only those with it.
#[tokio::test]
async fn posts_are_found_by_indexes_however_many_there_are() {
    let db = Database::create().await;
    posts::testing::fill(&db.pool, 30_000).await;
    let query = Query::new("marzipan", true).expect("a query");
    let mut tx = posts::testing::guarded(&db.pool).await;
    let read: Vec<String> = sqlx::query_scalar(posts::testing::explain(READ))
        .bind(&query.words)
        .bind(query.caseless)
        .bind(i64::MAX)
        .bind(BUDGET.messages)
        .bind(true)
        .fetch_all(&mut *tx)
        .await
        .expect("plan");
    posts::testing::assert_quick(&read, &["events_posts"], 0);
    drop(tx);
    // Row security keeps conditions on the text from any trigram index, so
    // this is what the owner of the table gets.
    let found: Vec<String> = sqlx::query_scalar(posts::testing::explain(&lookup(1)))
        .bind(&query.words)
        .bind(query.caseless)
        .bind(i64::MAX)
        .bind(&query.patterns)
        .bind(true)
        .fetch_all(&db.pool)
        .await
        .expect("plan");
    posts::testing::assert_quick(&found, &["events_post_trgm"], 100);
    let page = find(&db.pool, &query, i64::MAX, BUDGET)
        .await
        .expect("search");
    assert_eq!(page.results.len(), LIMIT);
    db.drop().await;
}
