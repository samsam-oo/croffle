//! Token use for the Usage page of Settings (ADR 0357): totals over
//! `croffle.ai_usage` and its parts by local day, bot, model, and kind of
//! run, with their cost at list price.
//!
//! What no run reported stays unknown, never zero, and tokens without a list
//! price are named instead of guessed. Everything here is counts and names;
//! no text of a chat is near.

pub(crate) mod api;

use std::collections::{BTreeMap, BTreeSet};

use crate::db::PgPool;
use chrono::{Datelike as _, NaiveDate};
use futures_util::TryStreamExt as _;
use serde::Serialize;
use sqlx::FromRow;

use crate::Fault;
pub(crate) use croffle_engine_core::usage::prices;

/// The kind of all calls a CLI makes beside the conversation, whatever the
/// run was for.
const SIDE: &str = "side";

/// The period and the lists of a [`Report`].
pub(crate) struct Query {
    /// An IANA zone; [`report`] checks that the database knows it.
    zone: String,
    /// First and last local day, both included.
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    days: bool,
    bots: bool,
    models: bool,
    kinds: bool,
}

impl Query {
    /// Days are written `YYYY-MM-DD`. `by` lists `day`, `bot`, `model`, and
    /// `kind`, each at most once, separated by commas.
    pub(crate) fn new(
        zone: &str,
        from: Option<&str>,
        to: Option<&str>,
        by: Option<&str>,
    ) -> Result<Self, Fault> {
        let zoned = |b: u8| b.is_ascii_alphanumeric() || b"/_+-".contains(&b);
        let (from, to) = (from.map(day).transpose()?, to.map(day).transpose()?);
        if zone.is_empty()
            || !zone.bytes().all(zoned)
            || from.zip(to).is_some_and(|(from, to)| from > to)
        {
            return Err(Fault::Invalid);
        }
        let mut query = Self {
            zone: zone.to_owned(),
            from,
            to,
            days: false,
            bots: false,
            models: false,
            kinds: false,
        };
        for list in by.into_iter().flat_map(|by| by.split(',')) {
            let asked = match list {
                "day" => &mut query.days,
                "bot" => &mut query.bots,
                "model" => &mut query.models,
                "kind" => &mut query.kinds,
                _ => return Err(Fault::Invalid),
            };
            if std::mem::replace(asked, true) {
                return Err(Fault::Invalid);
            }
        }
        Ok(query)
    }

    /// The period in seconds since 1970, without its end.
    async fn bounds(&self, pool: &PgPool) -> Result<(f64, f64), Fault> {
        // Apart from the use of the zone, which fails if it is unknown.
        let known: bool = sqlx::query_scalar("SELECT croffle.schedule_zone($1)")
            .bind(&self.zone)
            .fetch_one(pool)
            .await?;
        if !known {
            return Err(Fault::Invalid);
        }
        if self.from.is_none() && self.to.is_none() {
            return Ok((f64::NEG_INFINITY, f64::INFINITY));
        }
        // A day starts at the first instant with its date: later than
        // midnight where the clocks skip it, and at the first midnight of
        // two, of which PostgreSQL takes the second.
        let (from, to): (Option<f64>, Option<f64>) = sqlx::query_as(
            "SELECT min(extract(epoch FROM t)) FILTER (WHERE NOT ending)::float8, \
                    min(extract(epoch FROM t)) FILTER (WHERE ending)::float8 \
             FROM (VALUES ($2::text::date, false), ($3::text::date + 1, true)) d (day, ending), \
                  generate_series((day::timestamp AT TIME ZONE $1) - interval '3 hours', \
                                  day::timestamp AT TIME ZONE $1, interval '15 minutes') t \
             WHERE (t AT TIME ZONE $1)::date >= day",
        )
        .bind(&self.zone)
        .bind(self.from.map(|day| day.to_string()))
        .bind(self.to.map(|day| day.to_string()))
        .fetch_one(pool)
        .await?;
        Ok((
            from.unwrap_or(f64::NEG_INFINITY),
            to.unwrap_or(f64::INFINITY),
        ))
    }
}

fn day(text: &str) -> Result<NaiveDate, Fault> {
    text.parse()
        .ok()
        // Other spellings of a day are none here, and neither is the year 0,
        // which PostgreSQL does not have.
        .filter(|day: &NaiveDate| text.len() == 10 && day.year() > 0 && day.to_string() == text)
        .ok_or(Fault::Invalid)
}

#[derive(Serialize)]
pub(crate) struct Report {
    prices_as_of: &'static str,
    total: Row,
    /// Models with tokens but no list price, `""` for an unknown one.
    unpriced: BTreeSet<String>,
    /// Each list only if it was asked for. Days ascend, the others start
    /// with what costs most.
    #[serde(skip_serializing_if = "Option::is_none")]
    days: Option<Vec<Day>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bots: Option<Vec<Bot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<Vec<Model>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kinds: Option<Vec<Kind>>,
}

#[derive(Default, Serialize)]
struct Row {
    runs: i64,
    /// Of `runs`, those not known to have every call in their counts, as all
    /// from before that was recorded.
    incomplete: i64,
    /// Tokens; `None` if no run here reported any such count.
    input: Option<i64>,
    cache_write: Option<i64>,
    cache_read: Option<i64>,
    /// Includes `reasoning`.
    output: Option<i64>,
    reasoning: Option<i64>,
    /// US dollars at list price of the tokens that have one.
    cost: Option<f64>,
    /// Whether tokens here have no list price and are missing in `cost`.
    unpriced: bool,
}

#[derive(Serialize)]
struct Day {
    day: String,
    #[serde(flatten)]
    row: Row,
}

#[derive(Serialize)]
struct Bot {
    /// `None` for the engine itself.
    id: Option<i64>,
    name: Option<String>,
    deleted: bool,
    #[serde(flatten)]
    row: Row,
}

#[derive(Serialize)]
struct Model {
    provider: String,
    model: String,
    #[serde(flatten)]
    row: Row,
}

#[derive(Serialize)]
struct Kind {
    kind: String,
    #[serde(flatten)]
    row: Row,
}

/// Runs and tokens with one price: of one `day`, or else of the whole period
/// for one bot, provider, and kind, as far as these were asked for.
#[derive(FromRow)]
struct Group {
    day: Option<String>,
    bot_id: Option<i64>,
    bot: Option<String>,
    deleted: bool,
    provider: String,
    kind: Option<String>,
    side: bool,
    model: String,
    fast: bool,
    long: bool,
    runs: i64,
    incomplete: i64,
    input: Option<i64>,
    cache_write: Option<i64>,
    cache_write_1h: Option<i64>,
    cache_read: Option<i64>,
    output: Option<i64>,
    reasoning: Option<i64>,
}

impl Group {
    /// The cost, and whether there are tokens without one.
    fn cost(&self) -> (Option<f64>, bool) {
        let counts = [
            self.input,
            self.cache_write,
            self.cache_read,
            self.output,
            self.reasoning,
        ];
        if counts.iter().all(Option::is_none) {
            return (None, false);
        }
        let cost = prices::cost(
            &self.model,
            self.fast,
            self.long,
            prices::Counts {
                input: self.input,
                cache_write: self.cache_write,
                cache_write_1h: self.cache_write_1h,
                cache_read: self.cache_read,
                output: self.output,
            },
        );
        let spent = counts.into_iter().flatten().any(|count| count > 0);
        (cost, cost.is_none() && spent)
    }
}

impl Row {
    fn count(&mut self, group: &Group) {
        self.runs += group.runs;
        self.incomplete += group.incomplete;
    }

    fn spend(&mut self, group: &Group, (cost, unpriced): (Option<f64>, bool)) {
        for (total, count) in [
            (&mut self.input, group.input),
            (&mut self.cache_write, group.cache_write),
            (&mut self.cache_read, group.cache_read),
            (&mut self.output, group.output),
            (&mut self.reasoning, group.reasoning),
        ] {
            if let Some(count) = count {
                *total = Some(total.unwrap_or(0).saturating_add(count));
            }
        }
        if let Some(cost) = cost {
            *self.cost.get_or_insert(0.0) += cost;
        }
        self.unpriced |= unpriced;
    }

    fn add(&mut self, group: &Group, cost: (Option<f64>, bool)) {
        self.count(group);
        self.spend(group, cost);
    }

    fn tokens(&self) -> i64 {
        [self.input, self.cache_write, self.cache_read, self.output]
            .into_iter()
            .flatten()
            .fold(0, i64::saturating_add)
    }
}

/// `items` with the highest cost first, an unknown one last, and then by
/// tokens.
fn ranked<T>(items: impl Iterator<Item = T>, row: impl Fn(&T) -> &Row) -> Vec<T> {
    let mut items: Vec<T> = items.collect();
    items.sort_by(|a, b| {
        let (a, b) = (row(a), row(b));
        // No cost is negative.
        let cost = |row: &Row| row.cost.unwrap_or(-1.0);
        cost(b)
            .total_cmp(&cost(a))
            .then_with(|| b.tokens().cmp(&a.tokens()))
    });
    items
}

/// One pass over the runs of the period and their parts. Every part counts
/// for its day, if asked for, and for its bot, provider, and kind; the run
/// itself counts with its first part, or alone if it has none.
const GROUPS: &str = "
    SELECT g.*, b.name AS bot, b.deleted_at IS NOT NULL AS deleted
    FROM (
        SELECT to_char(day, 'YYYY-MM-DD') AS day, bot_id, provider, kind,
            coalesce(side, false) AS side, model, fast, long,
            count(*) FILTER (WHERE part = 0) AS runs,
            count(*) FILTER (WHERE incomplete) AS incomplete,
            sum(input_tokens)::bigint AS input,
            sum(cache_write_tokens)::bigint AS cache_write,
            sum(cache_write_1h_tokens)::bigint AS cache_write_1h,
            sum(cache_read_tokens)::bigint AS cache_read,
            sum(output_tokens)::bigint AS output,
            sum(reasoning_tokens)::bigint AS reasoning
        FROM (
            SELECT CASE WHEN $4 THEN (u.started_at AT TIME ZONE $1)::date END AS day,
                CASE WHEN $5 THEN u.bot_id END AS bot_id,
                u.provider,
                CASE WHEN $6 THEN u.kind END AS kind,
                $6 AND coalesce(p.side, false) AS side,
                coalesce(p.model, u.model) AS model,
                coalesce(p.fast, false) AS fast,
                coalesce(p.long, false) AS long,
                coalesce(p.part, 0) AS part,
                p.part IS NULL OR p.part = 0 AND u.complete IS NOT TRUE AS incomplete,
                p.input_tokens, p.cache_write_tokens, p.cache_write_1h_tokens,
                p.cache_read_tokens, p.output_tokens, p.reasoning_tokens
            FROM croffle.ai_usage u
            LEFT JOIN croffle.ai_usage_parts p ON p.run_id = u.id
            WHERE u.started_at >= to_timestamp($2) AND u.started_at < to_timestamp($3)
        ) parts
        GROUP BY GROUPING SETS ((day, provider, model, fast, long),
            (bot_id, provider, kind, side, model, fast, long))
        HAVING $4 OR GROUPING(day) = 1
    ) g
    LEFT JOIN croffle.bot_records b ON b.id = g.bot_id";

pub(crate) async fn report(pool: &PgPool, query: &Query) -> Result<Report, Fault> {
    let (from, to) = query.bounds(pool).await?;
    let mut total = Row::default();
    let mut unpriced = BTreeSet::new();
    let mut days = BTreeMap::<String, Row>::new();
    let mut bots = BTreeMap::<Option<i64>, Bot>::new();
    let mut models = BTreeMap::<(String, String), Row>::new();
    let mut kinds = BTreeMap::<String, Row>::new();

    // Hundreds of thousands of runs spill to disk with the default memory,
    // and compiling the query takes longer than it saves.
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('work_mem', '32MB', true), set_config('jit', 'off', true)")
        .execute(&mut *tx)
        .await?;
    // A plan kept for any period is several times slower for each.
    let mut groups = sqlx::query_as::<_, Group>(GROUPS)
        .persistent(false)
        .bind(&query.zone)
        .bind(from)
        .bind(to)
        .bind(query.days)
        .bind(query.bots)
        .bind(query.kinds)
        .fetch(&mut *tx);
    while let Some(mut group) = groups.try_next().await? {
        let cost = group.cost();
        if let Some(day) = group.day.take() {
            days.entry(day).or_default().add(&group, cost);
            continue;
        }
        total.add(&group, cost);
        let model = prices::canonical(&group.model);
        if cost.1 && !unpriced.contains(model) {
            unpriced.insert(model.to_owned());
        }
        if query.models {
            let key = (group.provider.clone(), model.to_owned());
            models.entry(key).or_default().add(&group, cost);
        }
        if let Some(kind) = group.kind.take() {
            if !group.side {
                kinds.entry(kind).or_default().add(&group, cost);
            } else {
                kinds
                    .entry(SIDE.to_owned())
                    .or_default()
                    .spend(&group, cost);
                // A run whose only calls were beside the conversation.
                if group.runs > 0 {
                    kinds.entry(kind).or_default().count(&group);
                }
            }
        }
        if query.bots {
            let bot = bots.entry(group.bot_id).or_insert_with(|| Bot {
                id: group.bot_id,
                name: group.bot.take(),
                deleted: group.deleted,
                row: Row::default(),
            });
            bot.row.add(&group, cost);
        }
    }

    Ok(Report {
        prices_as_of: prices::AS_OF,
        total,
        unpriced,
        days: query.days.then(|| {
            days.into_iter()
                .map(|(day, row)| Day { day, row })
                .collect()
        }),
        bots: query
            .bots
            .then(|| ranked(bots.into_values(), |bot| &bot.row)),
        models: query.models.then(|| {
            let models = models.into_iter().map(|((provider, model), row)| Model {
                provider,
                model,
                row,
            });
            ranked(models, |model| &model.row)
        }),
        kinds: query.kinds.then(|| {
            let kinds = kinds.into_iter().map(|(kind, row)| Kind { kind, row });
            ranked(kinds, |kind| &kind.row)
        }),
    })
}

/// What every [`Report`] depends on besides its query and the price table;
/// it changes with each new run and with a renamed or deleted bot.
#[derive(FromRow)]
pub(crate) struct Stamp {
    newest: i64,
    /// Runs among the newest IDs: a run can be stored after one with a
    /// higher ID, which leaves `newest` as it was.
    recent: i64,
    bots: Vec<u8>,
}

pub(crate) async fn stamp(pool: &PgPool) -> Result<Stamp, Fault> {
    Ok(sqlx::query_as(
        "SELECT coalesce(max(id), 0) AS newest, count(*) AS recent, \
             (SELECT sha256(convert_to(coalesce(string_agg( \
                  format('%s %L %L', id, deleted_at, name), ',' ORDER BY id), ''), 'UTF8')) \
              FROM croffle.bot_records) AS bots \
         FROM croffle.ai_usage \
         WHERE id > (SELECT max(id) FROM croffle.ai_usage) - 1000",
    )
    .fetch_one(pool)
    .await?)
}
