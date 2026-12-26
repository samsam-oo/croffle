//! The schedule clocks of migration 0024 on a real PostgreSQL time zone
//! database: exact local wall times and zone names, daylight saving gaps
//! and folds, the next occurrence of each recurrence with missed ones
//! skipped, and schedule rows going with the device that approved them.
//! Instants go in and come out as UTC text, so no session time zone or
//! wall clock is involved.

use croffle_engine::db;
use sqlx::PgPool;

use crate::support::TestDb;

const NEW_YORK: &str = "America/New_York";

async fn migrated() -> (TestDb, PgPool) {
    let test_db = TestDb::create().await;
    let pool = test_db.pool().await;
    db::migrate(&pool).await.expect("apply migrations");
    (test_db, pool)
}

async fn teardown(test_db: TestDb, pool: PgPool) {
    pool.close().await;
    test_db.drop_database().await;
}

/// `croffle.schedule_at` as UTC text, `None` for NULL.
async fn at(pool: &PgPool, stamp: Option<&str>, zone: Option<&str>) -> Option<String> {
    sqlx::query_scalar(
        "SELECT to_char(croffle.schedule_at($1, $2) AT TIME ZONE 'UTC', \
                        'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .bind(stamp)
    .bind(zone)
    .fetch_one(pool)
    .await
    .expect("call schedule_at")
}

async fn zone_known(pool: &PgPool, zone: &str) -> bool {
    sqlx::query_scalar("SELECT croffle.schedule_zone($1)")
        .bind(zone)
        .fetch_one(pool)
        .await
        .expect("call schedule_zone")
}

async fn local(pool: &PgPool, instant: &str, zone: &str) -> String {
    sqlx::query_scalar("SELECT croffle.schedule_local($1::timestamptz, $2)")
        .bind(instant)
        .bind(zone)
        .fetch_one(pool)
        .await
        .expect("call schedule_local")
}

/// One schedule as `croffle.schedule_next` sees it, instants as UTC text.
struct Rule<'a> {
    zone: &'a str,
    recurrence: &'a str,
    every_seconds: Option<i32>,
    local_time: Option<&'a str>,
}

const fn calendar<'a>(recurrence: &'a str, zone: &'a str, local_time: &'a str) -> Rule<'a> {
    Rule {
        zone,
        recurrence,
        every_seconds: None,
        local_time: Some(local_time),
    }
}

const fn interval(every_seconds: i32) -> Rule<'static> {
    Rule {
        zone: "UTC",
        recurrence: "interval",
        every_seconds: Some(every_seconds),
        local_time: None,
    }
}

async fn try_next(
    pool: &PgPool,
    rule: &Rule<'_>,
    due: &str,
    as_of: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT to_char(croffle.schedule_next($1::timestamptz, $2, $3, $4, $5::time, \
                                              $6::timestamptz) AT TIME ZONE 'UTC', \
                        'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .bind(due)
    .bind(rule.zone)
    .bind(rule.recurrence)
    .bind(rule.every_seconds)
    .bind(rule.local_time)
    .bind(as_of)
    .fetch_one(pool)
    .await
}

async fn next(pool: &PgPool, rule: &Rule<'_>, due: &str, as_of: &str) -> Option<String> {
    try_next(pool, rule, due, as_of)
        .await
        .expect("call schedule_next")
}

/// The occurrences that follow `due` while each one is delivered on time.
async fn chain(pool: &PgPool, rule: &Rule<'_>, due: &str, count: usize) -> Vec<String> {
    let mut due = due.to_owned();
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        due = next(pool, rule, &due, &due)
            .await
            .expect("a recurring schedule has a next occurrence");
        out.push(due.clone());
    }
    out
}

#[tokio::test]
async fn schedule_at_reads_only_exact_existing_wall_times_in_known_zones() {
    let (test_db, pool) = migrated().await;

    let some = |utc: &str| Some(utc.to_owned());
    let cases: [(Option<&str>, Option<&str>, Option<String>); 23] = [
        (
            Some("2026-07-01T09:00:00"),
            Some("UTC"),
            some("2026-07-01T09:00:00Z"),
        ),
        (
            Some("2026-07-01T09:00:00"),
            Some("Asia/Seoul"),
            some("2026-07-01T00:00:00Z"),
        ),
        (
            Some("2026-07-01T09:00:00"),
            Some(NEW_YORK),
            some("2026-07-01T13:00:00Z"),
        ),
        (
            Some("2026-01-01T09:00:00"),
            Some(NEW_YORK),
            some("2026-01-01T14:00:00Z"),
        ),
        (
            Some("2028-02-29T23:59:59"),
            Some("UTC"),
            some("2028-02-29T23:59:59Z"),
        ),
        (
            Some("0001-01-01T00:00:00"),
            Some("UTC"),
            some("0001-01-01T00:00:00Z"),
        ),
        // Spring forward: 02:00-03:00 does not exist in New York.
        (
            Some("2026-03-08T01:59:59"),
            Some(NEW_YORK),
            some("2026-03-08T06:59:59Z"),
        ),
        (Some("2026-03-08T02:30:00"), Some(NEW_YORK), None),
        (
            Some("2026-03-08T03:00:00"),
            Some(NEW_YORK),
            some("2026-03-08T07:00:00Z"),
        ),
        // Fall back: 01:30 happens twice; the later one, standard time.
        (
            Some("2026-11-01T01:30:00"),
            Some(NEW_YORK),
            some("2026-11-01T06:30:00Z"),
        ),
        // Not on the calendar or clock: rejected, never normalized.
        (Some("2026-02-29T09:00:00"), Some("UTC"), None),
        (Some("2026-04-31T09:00:00"), Some("UTC"), None),
        (Some("2026-13-01T09:00:00"), Some("UTC"), None),
        (Some("2026-01-01T24:00:00"), Some("UTC"), None),
        (Some("2026-01-01T09:60:00"), Some("UTC"), None),
        (Some("2026-01-01T09:00:60"), Some("UTC"), None),
        (Some("0000-01-01T00:00:00"), Some("UTC"), None),
        // Other forms.
        (Some("2026-01-01 09:00:00"), Some("UTC"), None),
        (Some("2026-01-01T09:00"), Some("UTC"), None),
        (Some("2026-01-01T09:00:00Z"), Some("UTC"), None),
        (Some("2026-01-01T09:00:00.5"), Some("UTC"), None),
        (Some("2026-01-01T09:00:00\n"), Some("UTC"), None),
        (None, Some("UTC"), None),
    ];
    for (stamp, zone, expected) in cases {
        assert_eq!(
            at(&pool, stamp, zone).await,
            expected,
            "{stamp:?} in {zone:?}"
        );
    }

    // Zones: exact IANA names only, the same set schedule_zone accepts.
    for zone in ["UTC", "Asia/Seoul", NEW_YORK, "Etc/GMT+3", "Pacific/Apia"] {
        assert!(zone_known(&pool, zone).await, "{zone} is a zone");
        assert!(
            at(&pool, Some("2026-07-01T09:00:00"), Some(zone))
                .await
                .is_some(),
            "{zone} is accepted"
        );
    }
    for zone in [
        "asia/seoul",
        "ASIA/SEOUL",
        "Asia/Nowhere",
        "UTC+3",
        "+09:00",
        "KST",
        "posixrules",
        "Factory",
        "",
    ] {
        assert!(!zone_known(&pool, zone).await, "{zone:?} is not a zone");
        assert_eq!(
            at(&pool, Some("2026-07-01T09:00:00"), Some(zone)).await,
            None,
            "{zone:?} is rejected"
        );
    }
    assert_eq!(at(&pool, Some("2026-07-01T09:00:00"), None).await, None);

    // Back to wall time, fraction cut; both instants of a fold read alike.
    assert_eq!(
        local(&pool, "2026-07-01T00:00:00.999Z", "Asia/Seoul").await,
        "2026-07-01T09:00:00"
    );
    assert_eq!(
        local(&pool, "2026-11-01T05:30:00Z", NEW_YORK).await,
        "2026-11-01T01:30:00"
    );
    assert_eq!(
        local(&pool, "2026-11-01T06:30:00Z", NEW_YORK).await,
        "2026-11-01T01:30:00"
    );

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn calendar_schedules_keep_wall_time_and_weekday_across_daylight_saving() {
    let (test_db, pool) = migrated().await;

    // Daily 09:00 in New York through spring forward: 14:00Z, then 13:00Z.
    let daily = calendar("daily", NEW_YORK, "09:00");
    assert_eq!(
        chain(&pool, &daily, "2026-03-06T14:00:00Z", 3).await,
        [
            "2026-03-07T14:00:00Z",
            "2026-03-08T13:00:00Z",
            "2026-03-09T13:00:00Z"
        ]
    );

    // Daily 02:30, skipped on the spring-forward day: that day once at
    // 03:30 EDT (moved forward by the gap), then back to 02:30.
    let gap = calendar("daily", NEW_YORK, "02:30");
    assert_eq!(
        chain(&pool, &gap, "2026-03-07T07:30:00Z", 2).await,
        ["2026-03-08T07:30:00Z", "2026-03-09T06:30:00Z"]
    );
    assert_eq!(
        local(&pool, "2026-03-08T07:30:00Z", NEW_YORK).await,
        "2026-03-08T03:30:00"
    );

    // Daily 01:30 through fall back: once, at the later 01:30.
    let fold = calendar("daily", NEW_YORK, "01:30");
    assert_eq!(
        chain(&pool, &fold, "2026-10-31T05:30:00Z", 2).await,
        ["2026-11-01T06:30:00Z", "2026-11-02T06:30:00Z"]
    );

    // A relative delay can land on the earlier 01:30 (EDT) of that night.
    // The later 01:30 is the same day's occurrence, already delivered, so
    // the next one is a day or a week on, even when seen in between.
    assert_eq!(
        chain(&pool, &fold, "2026-11-01T05:30:00Z", 1).await,
        ["2026-11-02T06:30:00Z"]
    );
    assert_eq!(
        next(&pool, &fold, "2026-11-01T05:30:00Z", "2026-11-01T06:00:00Z").await,
        Some("2026-11-02T06:30:00Z".to_owned())
    );
    let weekly_fold = calendar("weekly", NEW_YORK, "01:30");
    assert_eq!(
        chain(&pool, &weekly_fold, "2026-11-01T05:30:00Z", 1).await,
        ["2026-11-08T06:30:00Z"]
    );

    // Weekdays 09:00 UTC from Thursday 2026-01-01: Friday, then Monday.
    let weekdays = calendar("weekdays", "UTC", "09:00");
    assert_eq!(
        chain(&pool, &weekdays, "2026-01-01T09:00:00Z", 3).await,
        [
            "2026-01-02T09:00:00Z",
            "2026-01-05T09:00:00Z",
            "2026-01-06T09:00:00Z"
        ]
    );

    // Weekly from Friday 2026-03-06 09:00 EST: the next Friday 09:00 EDT.
    let weekly = calendar("weekly", NEW_YORK, "09:00");
    assert_eq!(
        chain(&pool, &weekly, "2026-03-06T14:00:00Z", 2).await,
        ["2026-03-13T13:00:00Z", "2026-03-20T13:00:00Z"]
    );

    // Apia skipped Friday 2011-12-30 entirely. The weekly Friday 10:00
    // falls on the gap and moves by it, yet the week after is a Friday
    // 10:00 again, not a Saturday.
    let apia = calendar("weekly", "Pacific/Apia", "10:00");
    let chained = chain(&pool, &apia, "2011-12-23T20:00:00Z", 2).await;
    assert_eq!(chained, ["2011-12-30T20:00:00Z", "2012-01-05T20:00:00Z"]);
    assert_eq!(
        local(&pool, &chained[1], "Pacific/Apia").await,
        "2012-01-06T10:00:00"
    );

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn missed_occurrences_are_skipped_to_the_next_future_one_on_the_original_grid() {
    let (test_db, pool) = migrated().await;

    // Due exactly now, or not yet due: the occurrence after the due one.
    let daily = calendar("daily", "Asia/Seoul", "08:00");
    assert_eq!(
        next(
            &pool,
            &daily,
            "2026-06-01T23:00:00Z",
            "2026-06-01T23:00:00Z"
        )
        .await,
        Some("2026-06-02T23:00:00Z".to_owned())
    );
    assert_eq!(
        next(
            &pool,
            &daily,
            "2026-06-01T23:00:00Z",
            "2026-05-01T00:00:00Z"
        )
        .await,
        Some("2026-06-02T23:00:00Z".to_owned())
    );

    // Months late: the first occurrence strictly after as_of.
    assert_eq!(
        next(
            &pool,
            &daily,
            "2026-06-01T23:00:00Z",
            "2026-09-10T22:59:59Z"
        )
        .await,
        Some("2026-09-10T23:00:00Z".to_owned())
    );
    assert_eq!(
        next(
            &pool,
            &daily,
            "2026-06-01T23:00:00Z",
            "2026-09-10T23:00:00Z"
        )
        .await,
        Some("2026-09-11T23:00:00Z".to_owned())
    );

    // Weekdays seen on a Saturday: Monday.
    let weekdays = calendar("weekdays", "UTC", "09:00");
    assert_eq!(
        next(
            &pool,
            &weekdays,
            "2026-01-02T09:00:00Z",
            "2026-01-10T12:00:00Z"
        )
        .await,
        Some("2026-01-12T09:00:00Z".to_owned())
    );

    // Weekly Friday seen weeks later, on a Friday after its time and on a
    // Thursday: the next Friday either way, across spring forward.
    let weekly = calendar("weekly", NEW_YORK, "09:00");
    assert_eq!(
        next(
            &pool,
            &weekly,
            "2026-02-06T14:00:00Z",
            "2026-03-27T13:00:01Z"
        )
        .await,
        Some("2026-04-03T13:00:00Z".to_owned())
    );
    assert_eq!(
        next(
            &pool,
            &weekly,
            "2026-02-06T14:00:00Z",
            "2026-04-02T12:00:00Z"
        )
        .await,
        Some("2026-04-03T13:00:00Z".to_owned())
    );

    // Interval: due plus whole periods of absolute time, however late, in
    // one step, unmoved by daylight saving.
    let hourly = interval(3600);
    assert_eq!(
        next(
            &pool,
            &hourly,
            "2026-01-01T00:00:00Z",
            "2026-01-01T00:00:00Z"
        )
        .await,
        Some("2026-01-01T01:00:00Z".to_owned())
    );
    assert_eq!(
        next(
            &pool,
            &hourly,
            "2026-01-01T00:00:00Z",
            "2025-12-01T00:00:00Z"
        )
        .await,
        Some("2026-01-01T01:00:00Z".to_owned())
    );
    assert_eq!(
        next(
            &pool,
            &hourly,
            "2026-01-01T00:20:00Z",
            "2126-06-15T10:30:00.5Z"
        )
        .await,
        Some("2126-06-15T11:20:00Z".to_owned())
    );
    let ny_interval = Rule {
        zone: NEW_YORK,
        ..interval(900)
    };
    assert_eq!(
        chain(&pool, &ny_interval, "2026-03-08T06:45:00Z", 2).await,
        ["2026-03-08T07:00:00Z", "2026-03-08T07:15:00Z"]
    );
    let yearly = interval(31_536_000);
    assert_eq!(
        next(
            &pool,
            &yearly,
            "2026-01-01T00:00:00Z",
            "2030-01-01T00:00:00Z"
        )
        .await,
        Some("2030-12-31T00:00:00Z".to_owned())
    );

    // Every three days is exactly 72 hours, also across the end of a month,
    // where a day-of-month step would start again on the first.
    let third_day = interval(259_200);
    assert_eq!(
        chain(&pool, &third_day, "2026-01-28T09:00:00Z", 3).await,
        [
            "2026-01-31T09:00:00Z",
            "2026-02-03T09:00:00Z",
            "2026-02-06T09:00:00Z"
        ]
    );

    // A one-time schedule has no next occurrence.
    let once = Rule {
        zone: "UTC",
        recurrence: "once",
        every_seconds: None,
        local_time: None,
    };
    assert_eq!(
        next(&pool, &once, "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z").await,
        None
    );

    // Arguments no row can have raise instead of reading as 'once'.
    for rule in [
        Rule {
            recurrence: "hourly",
            ..interval(3600)
        },
        Rule {
            every_seconds: None,
            ..interval(3600)
        },
        Rule {
            local_time: None,
            ..calendar("daily", "UTC", "09:00")
        },
    ] {
        let result = try_next(&pool, &rule, "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z").await;
        assert!(result.is_err(), "{} raises", rule.recurrence);
    }

    teardown(test_db, pool).await;
}

#[tokio::test]
async fn schedules_hold_their_rule_shape_and_go_with_the_approving_device() {
    let (test_db, pool) = migrated().await;

    let mut devices = Vec::new();
    for n in 1..=2u8 {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.devices (kind, key_hash) VALUES ('device', $1) RETURNING id",
        )
        .bind(vec![n; 32])
        .fetch_one(&pool)
        .await
        .expect("insert device");
        devices.push(id);
    }
    let bot: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.bots (name, created_by) VALUES ('b', $1) RETURNING id",
    )
    .bind(devices[0])
    .fetch_one(&pool)
    .await
    .expect("insert bot");
    let session: i64 =
        sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
            .bind(bot)
            .fetch_one(&pool)
            .await
            .expect("insert session");

    // (approver, recurrence, every_seconds, local_time, cron, wake, accepted)
    type Shape = (
        usize,
        &'static str,
        Option<i32>,
        Option<&'static str>,
        Option<&'static str>,
        bool,
        bool,
    );
    let nine = Some("09:00");
    let mondays = Some("0 9 * * MON");
    let rows: [Shape; 15] = [
        (0, "once", None, None, None, false, true),
        (0, "daily", None, nine, None, false, true),
        (1, "interval", Some(60), None, None, false, true),
        (0, "cron", None, None, mondays, true, true),
        (0, "once", None, nine, None, false, false),
        (0, "weekly", None, None, None, false, false),
        (0, "interval", None, None, None, false, false),
        (0, "interval", Some(59), None, None, false, false),
        (0, "interval", Some(31_536_001), None, None, false, false),
        (0, "daily", Some(900), nine, None, false, false),
        (0, "cron", None, None, None, true, false),
        (0, "cron", None, None, mondays, false, false),
        (0, "cron", Some(60), None, mondays, true, false),
        (0, "cron", None, nine, mondays, true, false),
        (0, "once", None, None, mondays, true, false),
    ];
    for (approver, recurrence, every_seconds, local_time, cron, wake, accepted) in rows {
        let approval: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.approvals (session_id, requested_by, action) \
             VALUES ($1, $2, 'schedule') RETURNING id",
        )
        .bind(session)
        .bind(devices[approver])
        .fetch_one(&pool)
        .await
        .expect("insert approval");
        let inserted = sqlx::query(
            "INSERT INTO croffle.schedules \
                 (session_id, device_id, approval_id, kind, body, due_at, zone, \
                  recurrence, every_seconds, local_time, cron, wake) \
             VALUES ($1, $2, $3, 'reminder', 'stretch', '2026-01-01T09:00:00Z', 'UTC', \
                     $4, $5, $6::time, $7, $8)",
        )
        .bind(session)
        .bind(devices[approver])
        .bind(approval)
        .bind(recurrence)
        .bind(every_seconds)
        .bind(local_time)
        .bind(cron)
        .bind(wake)
        .execute(&pool)
        .await;
        assert_eq!(
            inserted.is_ok(),
            accepted,
            "{recurrence} every {every_seconds:?} at {local_time:?} cron {cron:?} wake {wake}"
        );
    }

    sqlx::query("DELETE FROM croffle.devices WHERE id = $1")
        .bind(devices[0])
        .execute(&pool)
        .await
        .expect("revoke the first device");
    let left: Vec<(i64, String)> =
        sqlx::query_as("SELECT device_id, recurrence FROM croffle.schedules ORDER BY due_at, id")
            .fetch_all(&pool)
            .await
            .expect("read schedules");
    assert_eq!(left, [(devices[1], "interval".to_owned())]);

    teardown(test_db, pool).await;
}
