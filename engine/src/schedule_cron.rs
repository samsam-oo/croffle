//! The next run of a cron schedule: five fields (minute, hour, day of month,
//! month, day of week) read on the wall clock of an IANA zone.
//!
//! croner does the calendar search. It also accepts forms a schedule must not
//! have (seconds, years, `@daily`, `?`, `+`) and reads some malformed entries
//! as something else, so [`strict`] refuses those first.
//!
//! Daylight saving follows croner: a single minute and hour that the clock
//! skips runs at the first instant after the gap, and one that happens twice
//! runs on the first pass only. A list, range, step, or `*` in either field
//! skips the gap and runs on both passes.

use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;
use croner::{Cron, YEAR_UPPER_LIMIT};

use crate::Fault;

/// Longest accepted expression.
const MAX_BYTES: usize = 128;

/// How many values each field has, which is also its largest step.
const SIZES: [u16; 5] = [60, 24, 31, 12, DAYS_OF_WEEK];
const DAYS_OF_WEEK: u16 = 7;

/// First instant strictly after `after` that matches `expr` in `zone`, both
/// in whole seconds since the Unix epoch. [`Fault::Invalid`] for a malformed
/// expression, one that never matches, an unknown zone, or an `after` outside
/// the years croner searches.
pub fn next(expr: &str, zone: &str, after: i64) -> Result<i64, Fault> {
    if !strict(expr) {
        return Err(Fault::Invalid);
    }
    let cron: Cron = expr.parse().map_err(|_| Fault::Invalid)?;
    let zone: Tz = zone.parse().map_err(|_| Fault::Invalid)?;
    // Local time near chrono's own limits panics; these years are far inside.
    let after = DateTime::<Utc>::from_timestamp(after, 0)
        .filter(|at| (1970..YEAR_UPPER_LIMIT).contains(&at.year()))
        .ok_or(Fault::Invalid)?
        .with_timezone(&zone);
    cron.find_next_occurrence(&after, false)
        .map(|at| at.timestamp())
        .map_err(|_| Fault::Invalid)
}

/// Whether `expr` has the shape of a five-field expression. Values, names,
/// and ranges are left to croner.
fn strict(expr: &str) -> bool {
    expr.len() <= MAX_BYTES
        && expr.split(' ').count() == SIZES.len()
        && expr
            .split(' ')
            .zip(SIZES)
            .all(|(field, size)| field.split(',').all(|entry| strict_entry(entry, size)))
}

fn strict_entry(entry: &str, size: u16) -> bool {
    entry
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"*-/#".contains(&b))
        // croner reads a step past the field, like `*/90`, as the first value.
        && entry.split_once('/').is_none_or(|(_, step)| {
            step.parse::<u16>()
                .is_ok_and(|step| (1..=size).contains(&step))
        })
        // croner reads `MON#2L` as the last Monday.
        && entry.split_once('#').is_none_or(|(day, nth)| {
            !day.contains('-') && matches!(nth.as_bytes(), [b'1'..=b'5'])
        })
        // croner reads `FRIL5L` as the last Friday.
        && (size != DAYS_OF_WEEK
            || entry
                .split_once(['L', 'l'])
                .is_none_or(|(_, rest)| rest.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEOUL: &str = "Asia/Seoul";
    const NEW_YORK: &str = "America/New_York";

    fn epoch(time: &str) -> i64 {
        DateTime::parse_from_rfc3339(time)
            .expect("test time")
            .timestamp()
    }

    /// Checks that the runs after `after` are `runs`, each found from the one
    /// before it.
    fn check(expr: &str, zone: &str, after: &str, runs: &[&str]) {
        let mut at = epoch(after);
        for run in runs {
            let found = next(expr, zone, at);
            assert_eq!(found, Ok(epoch(run)), "{expr} in {zone}, expected {run}");
            at = epoch(run);
        }
    }

    #[test]
    fn every_minute_is_strictly_after() {
        check(
            "* * * * *",
            "UTC",
            "2026-12-22T10:00:59Z",
            &["2026-12-22T10:01:00Z", "2026-12-22T10:02:00Z"],
        );
    }

    #[test]
    fn weekdays_and_hours_follow_the_zone() {
        check(
            "0 9 * * MON,WED,FRI",
            SEOUL,
            "2026-12-22T09:00:00+09:00",
            &[
                "2026-12-23T09:00:00+09:00",
                "2026-12-25T09:00:00+09:00",
                "2026-12-28T09:00:00+09:00",
            ],
        );
        check(
            "*/30 9-17 * * MON-FRI",
            SEOUL,
            "2026-12-25T17:00:00+09:00",
            &[
                "2026-12-25T17:30:00+09:00",
                "2026-12-28T09:00:00+09:00",
                "2026-12-28T09:30:00+09:00",
            ],
        );
    }

    #[test]
    fn last_days() {
        check(
            "0 9 L * *",
            "UTC",
            "2028-01-31T09:00:00Z",
            &["2028-02-29T09:00:00Z", "2028-03-31T09:00:00Z"],
        );
        // 31 January 2027 is a Sunday.
        let after = "2027-01-01T12:00:00Z";
        check("0 9 LW * *", "UTC", after, &["2027-01-29T09:00:00Z"]);
        check(
            "0 9 * * SUNL",
            "UTC",
            after,
            &["2027-01-31T09:00:00Z", "2027-02-28T09:00:00Z"],
        );
    }

    #[test]
    fn nth_weekday() {
        check(
            "0 9 * * MON#2",
            "UTC",
            "2027-01-01T00:00:00Z",
            &["2027-01-11T09:00:00Z", "2027-02-08T09:00:00Z"],
        );
    }

    #[test]
    fn nearest_weekday_stays_in_the_month() {
        // 15 May 2027 is a Saturday, 15 August a Sunday, 1 May a Saturday.
        check(
            "0 9 15W 5,8 *",
            "UTC",
            "2027-05-01T00:00:00Z",
            &["2027-05-14T09:00:00Z", "2027-08-16T09:00:00Z"],
        );
        check(
            "0 9 1W 5 *",
            "UTC",
            "2027-04-01T00:00:00Z",
            &["2027-05-03T09:00:00Z"],
        );
    }

    #[test]
    fn sunday_and_month_names() {
        for sunday in ["0", "7", "SUN", "sun"] {
            check(
                &format!("0 0 * * {sunday}"),
                "UTC",
                "2026-12-22T00:00:00Z",
                &["2026-12-27T00:00:00Z", "2027-01-03T00:00:00Z"],
            );
        }
        check(
            "0 0 1 JAN,jul *",
            "UTC",
            "2026-12-22T00:00:00Z",
            &["2027-01-01T00:00:00Z", "2027-07-01T00:00:00Z"],
        );
    }

    #[test]
    fn either_day_field_matches() {
        check(
            "0 0 13 * FRI",
            "UTC",
            "2027-01-02T00:00:00Z",
            &[
                "2027-01-08T00:00:00Z",
                "2027-01-13T00:00:00Z",
                "2027-01-15T00:00:00Z",
            ],
        );
    }

    #[test]
    fn leap_day_skips_common_years() {
        check(
            "0 0 29 2 *",
            "UTC",
            "2092-03-01T00:00:00Z",
            // 2100 is not a leap year.
            &["2096-02-29T00:00:00Z", "2104-02-29T00:00:00Z"],
        );
    }

    #[test]
    fn skipped_wall_times() {
        // 02:00 to 03:00 does not exist on 14 March 2027.
        check(
            "30 2 * * *",
            NEW_YORK,
            "2027-03-13T02:30:00-05:00",
            &["2027-03-14T03:00:00-04:00", "2027-03-15T02:30:00-04:00"],
        );
        check(
            "*/30 2 * * *",
            NEW_YORK,
            "2027-03-13T02:30:00-05:00",
            &["2027-03-15T02:00:00-04:00"],
        );
    }

    #[test]
    fn repeated_wall_times() {
        // 01:00 to 02:00 happens twice on 7 November 2027.
        check(
            "30 1 * * *",
            NEW_YORK,
            "2027-11-07T00:00:00-04:00",
            &["2027-11-07T01:30:00-04:00", "2027-11-08T01:30:00-05:00"],
        );
        // Starting on the second pass does not go back to the first.
        check(
            "30 1 * * *",
            NEW_YORK,
            "2027-11-07T01:10:00-05:00",
            &["2027-11-08T01:30:00-05:00"],
        );
        check(
            "*/30 * * * *",
            NEW_YORK,
            "2027-11-07T01:00:00-04:00",
            &[
                "2027-11-07T01:30:00-04:00",
                "2027-11-07T01:00:00-05:00",
                "2027-11-07T01:30:00-05:00",
                "2027-11-07T02:00:00-05:00",
            ],
        );
    }

    #[test]
    fn malformed_or_impossible_expressions_are_invalid() {
        for expr in [
            "",
            "*",
            "* * * *",
            // Seconds, a year, a command, and macros.
            "0 * * * * *",
            "0 0 1 1 * 2027",
            "* * * * * reboot",
            "@daily",
            "@reboot",
            "0 0 * * @daily",
            // Spacing.
            " * * * * *",
            "* * * * * ",
            "*  * * * *",
            " * * * *",
            "*\t* * * *",
            "* * * * *\n",
            "* * * *\n*",
            "* * * * *\r\n* * * * *",
            "*\u{a0}* * * *",
            // Out of range.
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * 32 * *",
            "* * * 0 *",
            "* * * 13 *",
            "* * * * 8",
            "-1 * * * *",
            "99999999999999999999 * * * *",
            // Ranges, lists, and steps.
            "30-10 * * * *",
            "1-2-3 * * * *",
            "1- * * * *",
            "0-60 * * * *",
            "* * * * FRI-MON",
            "1,,2 * * * *",
            "1, * * * *",
            "*/0 * * * *",
            "*/61 * * * *",
            "* */25 * * *",
            "* * * * */8",
            "1-5/65535 * * * *",
            "*/ * * * *",
            "/5 * * * *",
            "5/15 * * * *",
            "*/5/5 * * * *",
            "*/+5 * * * *",
            // Names and day modifiers in the wrong place or shape.
            "MON * * * *",
            "* * * MON *",
            "* * * * JAN",
            "* * * * MONDAY",
            "* * * * MON6",
            "* * ? * *",
            "* * 1 * +MON",
            "* * * * L",
            "* * * * MON#0",
            "* * * * MON#6",
            "* * * * MON#L",
            "* * * * MON#2L",
            "* * * * MON-FRI#2",
            "* * * * FRILL",
            "* * * * FRIL5L",
            "* * L-3 * *",
            "* * 5L * *",
            "* * W * *",
            "* * 0W * *",
            "* * 1-5W * *",
            "* * 15W5 * *",
            "L * * * *",
            "월 * * * *",
            // Never on the calendar.
            "0 0 30 2 *",
            "0 0 31 2,4,6,9,11 *",
            "* * 30W FEB *",
        ] {
            assert_eq!(next(expr, NEW_YORK, 0), Err(Fault::Invalid), "{expr:?}");
        }
    }

    #[test]
    fn length_is_bounded() {
        let longest = format!("{}00 * * * *", "0,".repeat(59));
        assert_eq!(longest.len(), MAX_BYTES);
        assert_eq!(next(&longest, "UTC", 0), Ok(3600));
        let longer = format!("{}0 * * * *", "0,".repeat(60));
        assert_eq!(longer.len(), MAX_BYTES + 1);
        assert_eq!(next(&longer, "UTC", 0), Err(Fault::Invalid));
    }

    #[test]
    fn unknown_zones_and_far_instants_are_invalid() {
        for zone in ["", "Mars/Base", "asia/seoul", "Asia/Seoul\n", "+09:00"] {
            assert_eq!(next("* * * * *", zone, 0), Err(Fault::Invalid), "{zone:?}");
        }
        let last = epoch("4999-12-31T23:59:59Z");
        for after in [i64::MIN, -1, last + 1, i64::MAX] {
            assert_eq!(next("* * * * *", SEOUL, after), Err(Fault::Invalid));
        }
        assert_eq!(next("* * * * *", "UTC", last), Ok(last + 1));
    }
}
