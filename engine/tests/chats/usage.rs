//! Token use of `GET /api/usage`: what the lists add up to, where a local
//! day starts, and who may read it.

use croffle_engine::auth::Kind;
use croffle_engine::db::PgPool;
use serde_json::{Value, json};

use crate::support::accounts::{Device, finish, start};
use crate::support::mcp::pair;
use crate::support::{self, Harness, RawResponse};

const USAGE: &str = "/api/usage";
const ALL: &str = "/api/usage?zone=UTC&by=day,bot,model,kind";
const M: i64 = 1_000_000;

/// Fresh input, cache writes, cache reads, output, and reasoning.
type Tokens = [Option<i64>; 5];

/// A stored run without parts.
struct Run<'a> {
    at: &'a str,
    kind: &'a str,
    bot: Option<i64>,
    provider: &'a str,
    model: &'a str,
    complete: Option<bool>,
}

const CHAT: Run<'static> = Run {
    at: "2026-12-30T12:00:00Z",
    kind: "chat",
    bot: None,
    provider: "claude",
    model: "claude-opus-5-6",
    complete: Some(true),
};

impl Run<'_> {
    /// Stores the run with one part per entry of `parts`: whether it is a
    /// side part, its model, and its tokens. Returns the run's ID.
    async fn store(&self, pool: &PgPool, parts: &[(bool, &str, Tokens)]) -> i64 {
        let id = sqlx::query_scalar(
            "INSERT INTO croffle.ai_usage \
                 (started_at, ended_at, kind, outcome, bot_id, provider, model, tool_calls, complete) \
             VALUES ($1::text::timestamptz, $1::text::timestamptz, $2, 'ok', $3, $4, $5, 0, $6) \
             RETURNING id",
        )
        .bind(self.at)
        .bind(self.kind)
        .bind(self.bot)
        .bind(self.provider)
        .bind(self.model)
        .bind(self.complete)
        .fetch_one(pool)
        .await
        .expect("store a run");
        for (part, (side, model, [input, write, read, output, reasoning])) in (0i16..).zip(parts) {
            sqlx::query(
                "INSERT INTO croffle.ai_usage_parts \
                     (run_id, part, side, model, fast, long, input_tokens, cache_write_tokens, \
                      cache_read_tokens, output_tokens, reasoning_tokens) \
                 VALUES ($1, $2, $3, $4, false, false, $5, $6, $7, $8, $9)",
            )
            .bind(id)
            .bind(part)
            .bind(side)
            .bind(model)
            .bind(input)
            .bind(write)
            .bind(read)
            .bind(output)
            .bind(reasoning)
            .execute(pool)
            .await
            .expect("store a part");
        }
        id
    }
}

async fn poll(device: &Device, target: &str, tag: &str) -> RawResponse {
    let bearer = format!("Authorization: Bearer {}", device.key);
    let condition = format!("If-None-Match: {tag}");
    support::request(device.addr, "GET", target, &[&bearer, &condition]).await
}

async fn bot(device: &Device, pool: &PgPool, name: &str) -> i64 {
    device.bot(name).await;
    sqlx::query_scalar("SELECT id FROM croffle.bots WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("new bot")
}

fn list<'a>(report: &'a Value, name: &str) -> &'a [Value] {
    report[name].as_array().expect(name)
}

/// The runs of each day of `report`.
fn days(report: &Value) -> Vec<(&str, i64)> {
    list(report, "days")
        .iter()
        .map(|day| {
            (
                day["day"].as_str().expect("day"),
                day["runs"].as_i64().expect("runs"),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_list_adds_up_to_the_total_and_tells_unknown_from_zero() {
    let harness = Harness::start().await;
    let owner = Device::owner(&harness).await;
    let pool = &harness.pool;
    let scout = bot(&owner, pool, "Scout").await;
    let retired = bot(&owner, pool, "Retired").await;
    let opus = "claude-opus-5-6";

    // 4 + 2 dollars, and 1 for a call beside the conversation.
    Run {
        bot: Some(scout),
        model: "claude-opus-5-6[1m]",
        ..CHAT
    }
    .store(
        pool,
        &[
            (false, opus, [Some(M), None, None, Some(M / 10), Some(7)]),
            (true, "claude-haiku-4-5", [Some(M), None, None, None, None]),
        ],
    )
    .await;
    // 10 + 1 dollars, of the time before runs were marked complete.
    Run {
        at: "2026-12-28T12:00:00Z",
        kind: "compaction",
        bot: Some(retired),
        complete: None,
        ..CHAT
    }
    .store(
        pool,
        &[(false, opus, [Some(0), Some(2 * M), Some(5 * M), None, None])],
    )
    .await;
    // Tokens of a model nobody named.
    Run {
        kind: "helper",
        provider: "codex",
        model: "",
        complete: Some(false),
        ..CHAT
    }
    .store(pool, &[(false, "", [Some(100), None, None, Some(5), None])])
    .await;
    // Nothing reported, so nothing is known to lack a price.
    Run {
        bot: Some(scout),
        provider: "codex",
        model: "gpt-9-nova-2026-12-01",
        complete: None,
        ..CHAT
    }
    .store(pool, &[])
    .await;
    owner
        .post("/api/bots/delete", &json!({"bot_id": retired}))
        .await;

    let mut report = owner.get(ALL).await;
    assert_eq!(
        report["total"],
        json!({"runs":4, "incomplete":3, "input":2 * M + 100, "cache_write":2 * M,
               "cache_read":5 * M, "output":M / 10 + 5, "reasoning":7, "cost":18.0,
               "unpriced":true})
    );
    assert_eq!(report["unpriced"], json!([""]));
    for name in ["days", "bots", "models", "kinds"] {
        let rows = list(&report, name);
        for field in [
            "runs",
            "incomplete",
            "input",
            "cache_write",
            "cache_read",
            "output",
        ] {
            let sum: i64 = rows.iter().filter_map(|row| row[field].as_i64()).sum();
            assert_eq!(json!(sum), report["total"][field], "{field} of {name}");
        }
        let cost: f64 = rows.iter().filter_map(|row| row["cost"].as_f64()).sum();
        assert!((cost - 18.0).abs() < 1e-9, "{name}: {cost}");
    }
    assert_eq!(days(&report), [("2026-12-28", 1), ("2026-12-30", 3)]);

    let mut told = |name: &str, fields: &[&str]| -> Value {
        let rows = report[name].as_array_mut().expect("list");
        rows.iter_mut()
            .map(|row| {
                fields
                    .iter()
                    .map(|field| row[*field].take())
                    .collect::<Value>()
            })
            .collect()
    };
    assert_eq!(
        told(
            "bots",
            &[
                "id",
                "name",
                "deleted",
                "runs",
                "incomplete",
                "cost",
                "unpriced"
            ]
        ),
        json!([
            [retired, "Retired", true, 1, 1, 11.0, false],
            [scout, "Scout", false, 2, 1, 7.0, false],
            [null, null, false, 1, 1, null, true]
        ])
    );
    assert_eq!(
        told(
            "models",
            &[
                "provider", "model", "runs", "input", "output", "cost", "unpriced"
            ]
        ),
        json!([
            ["claude", opus, 2, M, M / 10, 17.0, false],
            ["claude", "claude-haiku-4-5", 0, M, null, 1.0, false],
            ["codex", "", 1, 100, 5, null, true],
            ["codex", "gpt-9-nova", 1, null, null, null, false]
        ])
    );
    assert_eq!(
        told("kinds", &["kind", "runs", "incomplete", "input", "cost"]),
        json!([
            ["compaction", 1, 1, 0, 11.0],
            ["chat", 2, 1, M, 6.0],
            ["side", 0, 0, M, 1.0],
            ["helper", 1, 1, 100, null]
        ])
    );
    harness.finish().await;
}

#[tokio::test]
async fn a_local_day_starts_and_ends_with_the_clocks_of_its_zone() {
    let harness = Harness::start().await;
    let owner = Device::owner(&harness).await;
    // Each day with the last instant before it, its first and last, and the
    // first after it. All are in the past, where no zone changes its rules.
    for (zone, day, instants) in [
        // 23 hours long.
        (
            "America/New_York",
            "2026-03-08",
            [
                "2026-03-08T04:59:59.999Z",
                "2026-03-08T05:00:00Z",
                "2026-03-09T03:59:59.999Z",
                "2026-03-09T04:00:00Z",
            ],
        ),
        // It has midnight twice, an hour apart.
        (
            "America/Havana",
            "2024-11-03",
            [
                "2024-11-03T03:59:59.999Z",
                "2024-11-03T04:00:00Z",
                "2024-11-04T04:59:59.999Z",
                "2024-11-04T05:00:00Z",
            ],
        ),
        // It starts at one o'clock.
        (
            "America/Santiago",
            "2024-09-08",
            [
                "2024-09-08T03:59:59.999Z",
                "2024-09-08T04:00:00Z",
                "2024-09-09T02:59:59.999Z",
                "2024-09-09T03:00:00Z",
            ],
        ),
    ] {
        sqlx::query("DELETE FROM croffle.ai_usage")
            .execute(&harness.pool)
            .await
            .expect("clear runs");
        for at in instants {
            Run { at, ..CHAT }.store(&harness.pool, &[]).await;
        }
        let target = format!("{USAGE}?zone={zone}&by=day");
        let only = owner.get(&format!("{target}&from={day}&to={day}")).await;
        assert_eq!(days(&only), [(day, 2)], "{zone}");
        assert_eq!(only["total"]["runs"], 2, "{zone}");
        let since = owner.get(&format!("{target}&from={day}")).await;
        assert_eq!(since["total"]["runs"], 3, "{zone}");
        let until = owner.get(&format!("{target}&to={day}")).await;
        assert_eq!(until["total"]["runs"], 3, "{zone}");
        let all = owner.get(&target).await;
        let runs: Vec<i64> = days(&all).into_iter().map(|(_, runs)| runs).collect();
        assert_eq!(runs, [1, 2, 1], "{zone}");
    }
    harness.finish().await;
}

#[tokio::test]
async fn only_a_device_with_an_exact_query_gets_a_report() {
    let harness = Harness::start().await;
    let owner = Device::owner(&harness).await;
    let (_, node) = pair(&harness, Kind::Node).await;
    let own = format!("Authorization: Bearer {}", owner.key);
    let node = format!("Authorization: Bearer {node}");
    for (headers, status) in [
        (vec![], 401),
        (vec![node.as_str()], 403),
        (vec![&own, "Origin: https://attacker.example.com"], 403),
    ] {
        let refused = support::request(owner.addr, "GET", ALL, &headers).await;
        assert_eq!(refused.status, status);
        assert!(refused.header("etag").is_none());
    }
    for query in [
        "",
        "?by=day",
        "?zone=",
        "?zone=Mars%2FOlympus",
        // Zones to PostgreSQL, but not names of the zone database.
        "?zone=utc",
        "?zone=UTC-3",
        "?zone=UTC%00",
        "?zone=UTC&zone=UTC",
        "?zone=UTC&from=2026-12-31&to=2026-12-30",
        "?zone=UTC&from=2026-02-29",
        "?zone=UTC&from=2026-2-3",
        "?zone=UTC&from=0000-01-01",
        "?zone=UTC&to=today",
        "?zone=UTC&to=",
        "?zone=UTC&by=",
        "?zone=UTC&by=day,day",
        "?zone=UTC&by=day,account",
        "?zone=UTC&limit=1",
    ] {
        let refused = owner.read(&format!("{USAGE}{query}")).await;
        assert_eq!(refused.status, 400, "{query}");
        assert_eq!(refused.body, r#"{"error":"invalid"}"#, "{query}");
    }
    let mut empty = owner
        .get("/api/usage?zone=Etc%2FGMT%2B3&from=0001-01-01&to=9999-12-31")
        .await;
    assert!(empty["prices_as_of"].take().is_string());
    assert_eq!(
        empty,
        json!({"prices_as_of":null, "unpriced":[],
               "total":{"runs":0, "incomplete":0, "input":null, "cache_write":null,
                        "cache_read":null, "output":null, "reasoning":null, "cost":null,
                        "unpriced":false}})
    );
    harness.finish().await;
}

#[tokio::test]
async fn a_report_is_of_one_account_and_unchanged_until_a_run_or_a_name_changes() {
    let (harness, _home) = start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    let pool = &harness.pool;
    let scout = bot(&owner, pool, "Scout").await;
    let run = Run {
        bot: Some(scout),
        ..CHAT
    };
    let tag = |response: &RawResponse| response.header("etag").expect("etag").to_owned();

    let empty = tag(&owner.read(ALL).await);
    let first = run.store(pool, &[]).await;
    let one = poll(&owner, ALL, &empty).await;
    assert_eq!(one.status, 200);
    let one = tag(&one);
    let unchanged = poll(&owner, ALL, &one).await;
    assert_eq!((unchanged.status, unchanged.body.as_str()), (304, ""));
    assert_eq!(tag(&unchanged), one);
    let other = poll(&owner, "/api/usage?zone=UTC", &one).await;
    assert_eq!(other.status, 200);

    // A run stored after one with a higher ID.
    let late = run.store(pool, &[]).await;
    run.store(pool, &[]).await;
    sqlx::query("DELETE FROM croffle.ai_usage WHERE id = $1")
        .bind(late)
        .execute(pool)
        .await
        .expect("take the late run back");
    let two = tag(&poll(&owner, ALL, &one).await);
    sqlx::query(
        "INSERT INTO croffle.ai_usage \
             (id, started_at, ended_at, kind, outcome, bot_id, provider, model, tool_calls) \
         OVERRIDING SYSTEM VALUE \
         SELECT $1, started_at, ended_at, kind, outcome, bot_id, provider, model, tool_calls \
         FROM croffle.ai_usage WHERE id = $2",
    )
    .bind(late)
    .bind(first)
    .execute(pool)
    .await
    .expect("store the late run");
    let three = poll(&owner, ALL, &two).await;
    assert_eq!(three.status, 200);
    let three = tag(&three);

    sqlx::query("UPDATE croffle.bots SET name = 'Ranger' WHERE id = $1")
        .bind(scout)
        .execute(pool)
        .await
        .expect("rename the bot");
    let renamed = poll(&owner, ALL, &three).await;
    assert_eq!(renamed.status, 200);
    let report: Value = serde_json::from_str(&renamed.body).expect("report");
    assert_eq!(report["total"]["runs"], 3);
    assert_eq!(report["bots"][0]["name"], "Ranger");

    let theirs = poll(&member, ALL, &tag(&renamed)).await;
    assert_eq!(theirs.status, 200);
    let theirs: Value = serde_json::from_str(&theirs.body).expect("report");
    assert_eq!(theirs["total"]["runs"], 0);
    assert_eq!(theirs["bots"], json!([]));
    finish(harness).await;
}
