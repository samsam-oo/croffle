use croffle_proto::v1;

use super::*;
use crate::channels::testing::Database;
use crate::events::Events;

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
