//! What a paired device does with the schedules of its account, without the AI
//! (docs/adr/0330).
//!
//! `GET /api/schedules` ([`get`]) answers all of them, and
//! `POST /api/schedules` ([`answer`]) creates, updates, pauses, resumes, runs,
//! and cancels one, or lists its runs. Both are for an active device, never a
//! node, and never for the agent: its `/schedule` tool has its own operations,
//! and `/manage` reaches only those that name a `session_id`
//! ([`super::manage`]).
//!
//! An approval names the exact text, time, rule, and place of a schedule. So
//! `create` and `update` store one, requested and decided by the device, in
//! the transaction that stores the schedule, as [`super::confirmed_prompt`]
//! does. The schedule then belongs to that device: revoking it deletes the
//! schedule. The other operations change nothing that was approved.
//!
//! The database clock and the engine work out every time. Locks come in the
//! order chats, device, schedule, as everywhere, then the event log. Each
//! change appends [`changed`].

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, Transaction};

use super::super::{parse, preapproved};
use super::{MAX_ACTIVE, check_text, count, lock_chats, lock_devices, repeat_text};
use crate::chat::schedule::{advance, advance_cron, changed};
use crate::http::{self, AppState};
use crate::settings::present;
use crate::{Fault, api, events};

/// A change or question about one schedule.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Create {
        bot_id: i64,
        session_id: i64,
        text: String,
        #[serde(deserialize_with = "api::object")]
        timing: Timing,
        new_chat: bool,
    },
    Update {
        id: i64,
        revision: i64,
        #[serde(default, deserialize_with = "present")]
        text: Option<String>,
        #[serde(default, deserialize_with = "api::optional_object")]
        timing: Option<Timing>,
        #[serde(default, deserialize_with = "present")]
        new_chat: Option<bool>,
    },
    Pause {
        id: i64,
    },
    Resume {
        id: i64,
    },
    Run {
        id: i64,
    },
    Cancel {
        id: i64,
    },
    Runs {
        id: i64,
    },
}

/// The rules a device can give. It first runs at the first match after now.
#[derive(Deserialize)]
#[serde(tag = "repeat", rename_all = "snake_case", deny_unknown_fields)]
enum Timing {
    Once {
        at: String,
        zone: String,
    },
    Daily {
        time: String,
        zone: String,
    },
    Weekdays {
        time: String,
        zone: String,
    },
    Weekly {
        /// ISO: 1 is Monday.
        weekday: i32,
        time: String,
        zone: String,
    },
}

/// Everything of a schedule that its approval names.
struct Terms {
    kind: String,
    wake: bool,
    text: String,
    /// The next due time in `zone`.
    at: String,
    zone: String,
    recurrence: String,
    every: Option<i32>,
    /// The wall time of a calendar repeat.
    local_time: Option<String>,
    cron: Option<String>,
    new_chat: bool,
}

/// A due time in Unix seconds, `None` to keep the one it has.
type Due = Option<i64>;

#[derive(Serialize, sqlx::FromRow)]
struct Schedule {
    id: i64,
    kind: String,
    text: String,
    at: String,
    zone: String,
    repeat: String,
    every_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cron: Option<String>,
    wake: bool,
    new_chat: bool,
    bot_id: i64,
    session_id: i64,
    /// `{"provider","name"}` of the home chat's connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<Value>,
    due_at_ms: i64,
    paused: bool,
    requested: bool,
    revision: i64,
    /// As [`runs!`] gives it.
    last_run: Option<Value>,
}

/// The runs `r` that `$which` selects, each as one JSON object
/// `{"id","at_ms","session_id","cursor","outcome","fault"?,"manual"}`. A
/// turn's end is the first ending of its bot after it (`events_endings`). A
/// turn that has none and no longer runs was cut off; the next one in its
/// chat, or a restart, records that as a failure.
macro_rules! runs {
    ($which:literal) => {
        concat!(
            "SELECT jsonb_strip_nulls(to_jsonb(run)) FROM ( \
             SELECT r.id, floor(extract(epoch FROM r.started_at) * 1000)::bigint AS at_ms, \
                 r.session_id, r.cursor, r.manual, o.outcome, \
                 CASE WHEN o.outcome = 'failed' THEN coalesce(e.text, 'unavailable') END AS fault \
             FROM croffle.schedule_runs r \
             LEFT JOIN croffle.events t ON t.cursor = r.turn \
             LEFT JOIN LATERAL ( \
                 SELECT n.kind, n.text FROM croffle.events n \
                 WHERE n.session_id = t.session_id AND n.bot_id = t.bot_id \
                   AND n.cursor > t.cursor \
                   AND n.kind IN ('assistant', 'ai_failed', 'ai_cancelled') \
                 ORDER BY n.cursor LIMIT 1 \
             ) e ON true \
             LEFT JOIN croffle.sessions c ON c.id = r.session_id AND e.kind IS NULL \
                 AND c.lease_expires > now() \
                 AND (c.ai_turn = r.turn OR r.turn = ANY (c.parallel_turns)) \
             CROSS JOIN LATERAL (SELECT CASE \
                 WHEN r.turn IS NULL OR e.kind = 'assistant' THEN 'done' \
                 WHEN e.kind = 'ai_cancelled' THEN 'stopped' \
                 WHEN c.id IS NULL THEN 'failed' \
                 WHEN EXISTS (SELECT 1 FROM croffle.approvals p \
                     WHERE p.state = 'pending' AND p.ai_turn = r.turn) THEN 'waiting' \
                 ELSE 'running' END AS outcome) o ",
            $which,
            ") run"
        )
    };
}

/// The schedules `sc` that `$which` selects, as [`Schedule`]s. A schedule no
/// bot may answer shows its chat's bot. Of a channel's conversation only the
/// connection is told: the chat is in no list. Once the connection is gone,
/// the chat's title still starts with its name.
macro_rules! schedules {
    ($which:literal) => {
        concat!(
            "SELECT sc.id, sc.kind, sc.body AS text, croffle.schedule_local(sc.due_at, sc.zone) AS at, \
                 sc.zone, sc.recurrence AS repeat, sc.every_seconds, sc.cron, \
                 (sc.kind = 'prompt' OR sc.wake) AS wake, sc.new_chat, \
                 coalesce(sc.bot_id, s.bot_id) AS bot_id, sc.session_id, \
                 CASE WHEN s.channel_only THEN jsonb_build_object( \
                     'provider', coalesce(k.provider, 'unknown'), \
                     'name', coalesce(k.config ->> 'name', \
                         regexp_replace(s.title, ' · [^·]*$', ''))) END AS channel, \
                 floor(extract(epoch FROM sc.due_at) * 1000)::bigint AS due_at_ms, sc.paused, \
                 sc.requested_at IS NOT NULL AS requested, sc.revision, (",
            runs!("WHERE r.schedule_id = sc.id ORDER BY r.id DESC LIMIT 1"),
            ") AS last_run \
             FROM croffle.schedules sc JOIN croffle.sessions s ON s.id = sc.session_id \
             LEFT JOIN croffle.channel_conversations v \
                 ON s.channel_only AND v.session_id = s.id \
             LEFT JOIN croffle.channel_connections k ON k.id = v.connection_id ",
            $which
        )
    };
}

/// `GET /api/schedules`: `{"schedules":[…]}`, every schedule of the account,
/// the soonest first and paused ones last.
pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let listed = async {
        api::device(&state, &headers).await?;
        let schedules: Vec<Schedule> =
            sqlx::query_as(schedules!("ORDER BY sc.paused, sc.due_at, sc.id"))
                .fetch_all(&state.pool)
                .await?;
        Ok(schedules)
    };
    match listed.await {
        Ok(schedules) => api::respond(StatusCode::OK, &json!({"schedules": schedules})),
        Err(fault) => http::fault(fault),
    }
}

/// The answer to `body` of `POST /api/schedules` for `device`. `Invalid` for
/// anything malformed and an unknown schedule, chat, or bot; `Conflict` for
/// an edit of an older revision and for resuming what happens once and has
/// passed; `Limited` for a chat with [`MAX_ACTIVE`] schedules; `Forbidden`
/// for a chat a device may not use this way.
pub(super) async fn answer(
    pool: &PgPool,
    device: i64,
    body: Map<String, Value>,
) -> Result<Value, Fault> {
    let creates = body.get("op").and_then(Value::as_str) == Some("create");
    if !creates && body.contains_key("session_id") {
        return super::manage(pool, device, body).await;
    }
    let request: Request = parse(Value::Object(body))?;
    let mut tx = pool.begin().await?;
    let (id, changes) = match request {
        Request::Create {
            bot_id,
            session_id,
            text,
            timing,
            new_chat,
        } => {
            let id = create(
                &mut tx,
                device,
                (session_id, bot_id),
                text,
                timing,
                new_chat,
            );
            (id.await?, true)
        }
        Request::Update {
            id,
            revision,
            text,
            timing,
            new_chat,
        } => {
            update(&mut tx, device, (id, revision), text, timing, new_chat).await?;
            (id, true)
        }
        Request::Pause { id } => (id, pause(&mut tx, device, id).await?),
        Request::Resume { id } => (id, resume(&mut tx, device, id).await?),
        Request::Run { id } => (id, run(&mut tx, device, id).await?),
        Request::Cancel { id } => {
            let home = home(&mut tx, id).await?;
            lock_chats(&mut tx, home, id).await?;
            let answer = super::cancel(&mut tx, device, home, super::Cancel { id }).await?;
            tx.commit().await?;
            return Ok(answer);
        }
        Request::Runs { id } => return runs(&mut tx, id).await,
    };
    let schedule: Schedule = sqlx::query_as(schedules!("WHERE sc.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if changes {
        events::append_in(&mut tx, device, changed()).await?;
    }
    tx.commit().await?;
    serde_json::to_value(schedule).map_err(|_| Fault::Unavailable)
}

/// Stores a new prompt of the chat `home`, answered there or in new chats by
/// its bot or member `bot`.
async fn create(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    (home, bot): (i64, i64),
    text: String,
    timing: Timing,
    new_chat: bool,
) -> Result<i64, Fault> {
    check_text(&text)?;
    let chat: Option<(bool, bool)> = sqlx::query_as(
        "SELECT bot_id = $2 OR $2 = ANY (members), channel_only OR connected_app \
         FROM croffle.sessions WHERE id = $1 FOR NO KEY UPDATE",
    )
    .bind(home)
    .bind(bot)
    .fetch_optional(&mut **tx)
    .await?;
    match chat {
        None => return Err(Fault::Invalid),
        Some((_, true)) => return Err(Fault::Forbidden),
        Some((false, false)) => return Err(Fault::Invalid),
        Some((true, false)) => {}
    }
    lock_devices(tx, &[device]).await?;
    if count(&mut **tx, home).await? >= MAX_ACTIVE {
        return Err(Fault::Limited);
    }
    let mut terms = Terms {
        kind: "prompt".to_owned(),
        wake: true,
        text,
        at: String::new(),
        zone: String::new(),
        recurrence: String::new(),
        every: None,
        local_time: None,
        cron: None,
        new_chat,
    };
    let due = terms.time(tx, timing).await?;
    let approval = preapproved(tx, home, device, None, &terms.approval_text(None)).await?;
    Ok(sqlx::query_scalar(
        "INSERT INTO croffle.schedules \
             (session_id, device_id, approval_id, bot_id, kind, body, due_at, zone, recurrence, \
              local_time, wake, new_chat) \
         VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7::bigint), $8, $9, $10::text::time, \
             true, $11) RETURNING id",
    )
    .bind(home)
    .bind(device)
    .bind(approval)
    .bind(bot)
    .bind(&terms.kind)
    .bind(&terms.text)
    .bind(due)
    .bind(&terms.zone)
    .bind(&terms.recurrence)
    .bind(&terms.local_time)
    .bind(terms.new_chat)
    .fetch_one(&mut **tx)
    .await?)
}

/// Changes what is given of schedule `id`, still at `revision`, and makes it
/// one of `device`. Everything else stays, the next due time included, and a
/// reminder without AI stays one.
async fn update(
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    (id, revision): (i64, i64),
    text: Option<String>,
    timing: Option<Timing>,
    new_chat: Option<bool>,
) -> Result<(), Fault> {
    if let Some(text) = &text {
        check_text(text)?;
    }
    let home = home(tx, id).await?;
    let closed: bool = sqlx::query_scalar(
        "SELECT channel_only OR connected_app FROM croffle.sessions WHERE id = $1 \
         FOR NO KEY UPDATE",
    )
    .bind(home)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)?;
    lock_devices(tx, &[device]).await?;
    let stored: Option<Stored> = sqlx::query_as(
        "SELECT revision, kind, wake, body, croffle.schedule_local(due_at, zone), zone, \
             recurrence, every_seconds, local_time::text, cron, new_chat \
         FROM croffle.schedules WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let (current, kind, wake, body, at, zone, recurrence, every, local_time, cron, apart) =
        stored.ok_or(Fault::Invalid)?;
    if current != revision {
        return Err(Fault::Conflict);
    }
    if new_chat == Some(true) {
        if kind != "prompt" {
            return Err(Fault::Invalid);
        }
        // A run in a private chat would have rights this chat does not have.
        if closed {
            return Err(Fault::Forbidden);
        }
    }
    let mut terms = Terms {
        kind,
        wake,
        text: text.unwrap_or(body),
        at,
        zone,
        recurrence,
        every,
        local_time,
        cron,
        new_chat: new_chat.unwrap_or(apart),
    };
    let due: Due = match timing {
        Some(timing) => Some(terms.time(tx, timing).await?),
        None => None,
    };
    let approval = preapproved(tx, home, device, None, &terms.approval_text(Some(id))).await?;
    // A later upgrade finds the turn of the first approval here.
    sqlx::query(
        "UPDATE croffle.schedules SET body = $2, zone = $3, recurrence = $4, \
             every_seconds = $5, local_time = $6::text::time, cron = $7, new_chat = $8, \
             due_at = coalesce(to_timestamp($9::bigint), due_at), \
             original_turn = CASE WHEN kind = 'reminder' THEN coalesce(original_turn, \
                 (SELECT a.ai_turn FROM croffle.approvals a WHERE a.id = approval_id)) END, \
             device_id = $10, approval_id = $11, revision = revision + 1 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&terms.text)
    .bind(&terms.zone)
    .bind(&terms.recurrence)
    .bind(terms.every)
    .bind(&terms.local_time)
    .bind(&terms.cron)
    .bind(terms.new_chat)
    .bind(due)
    .bind(device)
    .bind(approval)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// A schedule as `update` finds it: its revision and what [`Terms`] holds.
type Stored = (
    i64,
    String,
    bool,
    String,
    String,
    String,
    String,
    Option<i32>,
    Option<String>,
    Option<String>,
    bool,
);

/// Keeps schedule `id` from being due; whether that changed anything.
async fn pause(tx: &mut Transaction<'_, Postgres>, device: i64, id: i64) -> Result<bool, Fault> {
    lock_devices(tx, &[device]).await?;
    let paused: bool =
        sqlx::query_scalar("SELECT paused FROM croffle.schedules WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Fault::Invalid)?;
    if !paused {
        sqlx::query("UPDATE croffle.schedules SET paused = true WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(!paused)
}

/// Lets the paused schedule `id` be due again, first after now: what it
/// missed is skipped. Whether that changed anything.
async fn resume(tx: &mut Transaction<'_, Postgres>, device: i64, id: i64) -> Result<bool, Fault> {
    lock_devices(tx, &[device]).await?;
    let stored: Option<(bool, bool, String, Option<String>, String, i64)> = sqlx::query_as(
        "SELECT paused, due_at <= now(), recurrence, cron, zone, \
             floor(extract(epoch FROM now()))::bigint \
         FROM croffle.schedules WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let (paused, passed, recurrence, cron, zone, now) = stored.ok_or(Fault::Invalid)?;
    if !paused {
        return Ok(false);
    }
    if passed {
        match cron {
            Some(cron) => advance_cron(tx, id, &cron, &zone, now).await?,
            None if recurrence == "once" => return Err(Fault::Conflict),
            None => advance(tx, id, false).await?,
        }
    }
    sqlx::query("UPDATE croffle.schedules SET paused = false WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(true)
}

/// Asks for one run of schedule `id` outside its times; `false` when one was
/// already asked for and has not started.
async fn run(tx: &mut Transaction<'_, Postgres>, device: i64, id: i64) -> Result<bool, Fault> {
    lock_devices(tx, &[device]).await?;
    let asked: bool = sqlx::query_scalar(
        "SELECT requested_at IS NOT NULL FROM croffle.schedules WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Invalid)?;
    if !asked {
        sqlx::query("UPDATE croffle.schedules SET requested_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(!asked)
}

/// The kept runs of schedule `id`, the newest first.
async fn runs(tx: &mut Transaction<'_, Postgres>, id: i64) -> Result<Value, Fault> {
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM croffle.schedules WHERE id = $1)")
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
    if !known {
        return Err(Fault::Invalid);
    }
    let runs: Vec<Value> = sqlx::query_scalar(runs!("WHERE r.schedule_id = $1 ORDER BY r.id DESC"))
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
    Ok(json!({"runs": runs}))
}

/// The home chat of schedule `id`, which never changes.
async fn home(tx: &mut Transaction<'_, Postgres>, id: i64) -> Result<i64, Fault> {
    sqlx::query_scalar("SELECT session_id FROM croffle.schedules WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Invalid)
}

/// `time` when it is exactly `HH:MM`.
fn clock(time: String) -> Result<String, Fault> {
    let valid = match time.as_bytes() {
        [h1, h2, b':', m1, m2] => {
            [h1, h2, m1, m2].iter().all(|b| b.is_ascii_digit())
                && (*h1, *h2) < (b'2', b'4')
                && *m1 < b'6'
        }
        _ => false,
    };
    if valid { Ok(time) } else { Err(Fault::Invalid) }
}

impl Terms {
    /// Gives it the rule `timing`, and answers its first match after now.
    /// `Invalid` for a time that has passed or does not exist and for an
    /// unknown zone.
    async fn time(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        timing: Timing,
    ) -> Result<i64, Fault> {
        let (recurrence, at, weekday, time, zone) = match timing {
            Timing::Once { at, zone } => ("once", Some(at), None, None, zone),
            Timing::Daily { time, zone } => ("daily", None, None, Some(clock(time)?), zone),
            Timing::Weekdays { time, zone } => ("weekdays", None, None, Some(clock(time)?), zone),
            Timing::Weekly {
                weekday: weekday @ 1..=7,
                time,
                zone,
            } => ("weekly", None, Some(weekday), Some(clock(time)?), zone),
            Timing::Weekly { .. } => return Err(Fault::Invalid),
        };
        if zone.contains('\0') || at.as_ref().is_some_and(|at| at.contains('\0')) {
            return Err(Fault::Invalid);
        }
        let first: Option<(i64, String)> = sqlx::query_as(
            "SELECT floor(extract(epoch FROM x.due))::bigint, \
                 croffle.schedule_local(x.due, $2::text) \
             FROM (SELECT CASE WHEN $1::text IS NOT NULL \
                     THEN croffle.schedule_at($1::text, $2::text) \
                 ELSE croffle.schedule_first($2::text, $3::text, $4::integer, $5::text::time, \
                     now()) END AS due \
                 WHERE croffle.schedule_zone($2::text)) x \
             WHERE x.due > now()",
        )
        .bind(&at)
        .bind(&zone)
        .bind(recurrence)
        .bind(weekday)
        .bind(&time)
        .fetch_optional(&mut **tx)
        .await?;
        let (due, at) = first.ok_or(Fault::Invalid)?;
        self.at = at;
        self.zone = zone;
        recurrence.clone_into(&mut self.recurrence);
        self.every = None;
        self.local_time = time;
        self.cron = None;
        Ok(due)
    }

    /// The text of the approval of a new schedule, or of the edit of `id`:
    /// every field, the text last and preceded by its byte length so it
    /// cannot fake another field.
    fn approval_text(&self, id: Option<i64>) -> String {
        let change = id.map_or_else(|| "create".to_owned(), |id| format!("update {id}"));
        let effect = if self.kind == "reminder" && !self.wake {
            "At each due time the text below is posted in this chat, without AI."
        } else if self.kind == "reminder" {
            "At each due time this bot's AI takes a turn in this chat to check back on the \
             request this reminder was created in, with the text below as its own note and the \
             usual permissions and approvals."
        } else if self.new_chat {
            "At each due time this bot's AI runs the text below as a scheduled prompt, with the \
             usual permissions and approvals, in a new chat opened for each run, with the same \
             bots. Only when little room for new chats is left does it run in this chat."
        } else {
            "At each due time this bot's AI runs the text below in this chat as a scheduled \
             prompt, with the usual permissions and approvals."
        };
        let mut repeat = match &self.cron {
            Some(cron) => format!("cron {cron}"),
            None => repeat_text(&self.recurrence, self.every),
        };
        if let Some(time) = &self.local_time {
            repeat.push_str(" at ");
            repeat.push_str(time);
        }
        format!(
            "/schedule {change}, on the Schedules page. Exactly this schedule is approved. \
             {effect} It stays active until done or cancelled; revoking the approving device \
             cancels it.\n\
             kind: {kind}\n\
             next: {at}\n\
             zone: {zone}\n\
             repeat: {repeat}\n\
             text ({bytes} bytes):\n{text}",
            kind = self.kind,
            at = self.at,
            zone = self.zone,
            bytes = self.text.len(),
            text = self.text,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_approval_names_every_field_and_fits_a_chat_message() {
        let terms = Terms {
            kind: "prompt".to_owned(),
            wake: true,
            text: "\n".repeat(super::super::MAX_TEXT_BYTES),
            at: "2027-01-04T09:00:00".to_owned(),
            zone: "America/Argentina/ComodRivadavia".to_owned(),
            recurrence: "weekly".to_owned(),
            every: None,
            local_time: Some("09:00".to_owned()),
            cron: None,
            new_chat: true,
        };
        let text = terms.approval_text(Some(i64::MAX));
        assert!(text.len() <= croffle_proto::MAX_CHAT_TEXT_BYTES);
        assert!(text.starts_with(&format!("/schedule update {}, ", i64::MAX)));
        assert!(text.contains("in a new chat opened for each run"), "{text}");
        assert!(
            text.ends_with(&format!(
                "\nkind: prompt\nnext: 2027-01-04T09:00:00\n\
                 zone: America/Argentina/ComodRivadavia\nrepeat: weekly at 09:00\n\
                 text (2048 bytes):\n{}",
                terms.text
            )),
            "{text}"
        );
    }

    #[test]
    fn a_clock_time_has_one_spelling() {
        for time in ["00:00", "09:05", "19:59", "23:59"] {
            assert_eq!(clock(time.to_owned()).as_deref(), Ok(time));
        }
        for time in [
            "24:00", "9:00", "09:60", "09:00:00", "0900", "", "2a:00", "１:00",
        ] {
            assert_eq!(clock(time.to_owned()), Err(Fault::Invalid), "{time}");
        }
    }
}
