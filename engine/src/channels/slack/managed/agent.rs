//! The native progress of an answer in a Slack thread: the status of its
//! agent session, and one streamed message that shows a plan and in the end
//! holds the answer.
//!
//! Only the engine uses this; no operation an AI can ask for leads here.
//! [`send`] makes the same checks as [`crate::channels::commands::deliver`].
//! Slack shows titles and the answer as plain text, so neither can mention
//! anyone or carry formatting, and it unfurls no links in a stream.
//!
//! A stream stays open for ten minutes, unless the person stops it before.
//! See <https://docs.slack.dev/ai/agent-sessions> and
//! <https://docs.slack.dev/reference/methods/chat.startStream>.

use crate::db::PgPool;
use serde_json::{Map, Value, json};

use super::{api, reaches, string};
use crate::channels::registry::{self, Connection, Secrets};
use crate::channels::slack::{MAX_SAY_CHARS, object, timestamp};
use crate::{Fault, guard};

/// Slack's limit for the text of one section block.
const MAX_SECTION_CHARS: usize = 3000;
/// Slack drops the tasks of a message past this many.
const MAX_CHUNKS: usize = 50;
const MAX_TITLE_CHARS: usize = 200;
const MAX_TASK_ID_BYTES: usize = 64;

/// What to show. `chunks` are `task_update`s with just `id`, `title`, and
/// `status`, and `plan_update`s with just `title`.
pub(crate) enum Action<'a> {
    /// Sets the session to working. Slack ends that by itself only after an
    /// hour.
    Processing,
    /// Sets the session to ready for the next message.
    Active,
    /// Opens the stream for `user`. `team` is the user's workspace, which
    /// Slack needs except in a direct message.
    Start {
        user: &'a str,
        team: Option<&'a str>,
        chunks: &'a [Value],
    },
    Append {
        ts: &'a str,
        chunks: &'a [Value],
    },
    /// Closes the stream, with the answer `text` below the plan if there is
    /// one, and sets the session to ready.
    Finish {
        ts: &'a str,
        chunks: &'a [Value],
        text: Option<&'a str>,
    },
}

/// Performs `action` once in `thread` of `room`, a direct message if `dm`:
/// the timestamp of the streamed message, or a fixed text for a status.
///
/// Only `Unavailable` and `Limited` leave open whether Slack did it.
/// `Conflict` means that the connection changed, or that Slack had already
/// closed the stream, because it was stopped or too old, and added nothing.
/// After any other fault nothing changed either, and an open stream still
/// is. `Finish` is also `Invalid` for text only a message of its own can
/// show: with a URL, which would not become a link, or too long.
pub(crate) async fn send(
    pool: &PgPool,
    c: &Connection,
    room: &str,
    thread: &str,
    dm: bool,
    action: Action<'_>,
) -> Result<String, Fault> {
    let request = Request::new(c, room, thread, dm, action)?;
    registry::current(pool, c).await?;
    request.send(&registry::secrets(pool, c)?).await
}

/// A checked Web API call.
struct Request<'a> {
    method: &'static str,
    body: Value,
    /// The result, unless Slack's reply names it.
    done: Option<&'a str>,
}

impl<'a> Request<'a> {
    fn new(
        c: &Connection,
        room: &str,
        thread: &str,
        dm: bool,
        action: Action<'a>,
    ) -> Result<Self, Fault> {
        if c.config.provider != "slack" || !reaches(c, room, dm) {
            return Err(Fault::Forbidden);
        }
        if !timestamp(thread) {
            return Err(Fault::Invalid);
        }
        let status = |status: &'static str| Self {
            method: "agents.sessions.setStatus",
            body: json!({ "channel_id": room, "thread_ts": thread, "status": status }),
            done: Some(status),
        };
        Ok(match action {
            Action::Processing => status("processing"),
            Action::Active => status("active"),
            Action::Start { user, team, chunks } => {
                if !object(user, b"UW")
                    || !team.map_or(dm, |team| object(team, b"T"))
                    || chunks.is_empty()
                {
                    return Err(Fault::Invalid);
                }
                check(chunks)?;
                let mut body = json!({
                    "channel": room,
                    "thread_ts": thread,
                    "task_display_mode": "plan",
                    "chunks": chunks,
                });
                if let Some(team) = team {
                    body["recipient_user_id"] = json!(user);
                    body["recipient_team_id"] = json!(team);
                }
                Self {
                    method: "chat.startStream",
                    body,
                    done: None,
                }
            }
            Action::Append { ts, chunks } => {
                if !timestamp(ts) || chunks.is_empty() {
                    return Err(Fault::Invalid);
                }
                check(chunks)?;
                Self {
                    method: "chat.appendStream",
                    body: json!({ "channel": room, "ts": ts, "chunks": chunks }),
                    done: Some(ts),
                }
            }
            Action::Finish { ts, chunks, text } => {
                if !timestamp(ts) {
                    return Err(Fault::Invalid);
                }
                check(chunks)?;
                let mut body = json!({
                    "channel": room,
                    "ts": ts,
                    "session_status": "active",
                });
                if !chunks.is_empty() {
                    body["chunks"] = json!(chunks);
                }
                if let Some(text) = text {
                    body["blocks"] = answer(text)?;
                }
                Self {
                    method: "chat.stopStream",
                    body,
                    done: Some(ts),
                }
            }
        })
    }

    async fn send(self, s: &Secrets) -> Result<String, Fault> {
        let reply = api()?.call(&s.token, self.method, Some(&self.body)).await?;
        self.done
            .or_else(|| string(&reply, "ts").filter(|ts| timestamp(ts)))
            .map(str::to_owned)
            .ok_or(Fault::Unavailable)
    }
}

/// `Invalid` unless `chunks` are progress only, as [`Action`] describes: no
/// text, links, icons, or blocks.
fn check(chunks: &[Value]) -> Result<(), Fault> {
    let valid = |chunk: &Value| {
        let field = |name: &str| string(chunk, name);
        let fields = chunk.as_object().map_or(0, Map::len);
        let titled = field("title").is_some_and(|title| {
            !title.trim().is_empty()
                && title.chars().count() <= MAX_TITLE_CHARS
                && !title.contains(char::is_control)
                && guard::check(title).is_ok()
        });
        titled
            && match field("type") {
                Some("plan_update") => fields == 2,
                Some("task_update") => {
                    fields == 4
                        && field("id").is_some_and(task_id)
                        && matches!(
                            field("status"),
                            Some("pending" | "in_progress" | "complete" | "error")
                        )
                }
                _ => false,
            }
    };
    (chunks.len() <= MAX_CHUNKS && chunks.iter().all(valid))
        .then_some(())
        .ok_or(Fault::Invalid)
}

fn task_id(id: &str) -> bool {
    (1..=MAX_TASK_ID_BYTES).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// The blocks that show `text` literally.
fn answer(text: &str) -> Result<Value, Fault> {
    if text.trim().is_empty() || text.contains("://") || text.chars().count() > MAX_SAY_CHARS {
        return Err(Fault::Invalid);
    }
    guard::check(text)?;
    let blocks: Vec<Value> = sections(text)
        .into_iter()
        .map(|text| {
            json!({
                "type": "section",
                "expand": true,
                "text": { "type": "plain_text", "text": text, "emoji": false },
            })
        })
        .collect();
    Ok(blocks.into())
}

/// `text` without the space at its end, in pieces a section block can hold,
/// cut after a line or else a word where possible. None is blank unless
/// `text` has a blank stretch longer than a section.
fn sections(text: &str) -> Vec<&str> {
    let mut rest = text.trim_end();
    let mut sections = Vec::new();
    while let Some((limit, _)) = rest.char_indices().nth(MAX_SECTION_CHARS) {
        let head = &rest[..limit];
        let cut = head
            .rfind('\n')
            .or_else(|| head.rfind(' '))
            .map(|at| at + 1)
            .filter(|cut| !head[..*cut].trim().is_empty())
            .unwrap_or(limit);
        let (section, after) = rest.split_at(cut);
        sections.push(section);
        rest = after;
    }
    sections.push(rest);
    sections
}

#[cfg(test)]
mod tests {
    use super::super::tests::{DM, PARENT, TS, USER, connection, secrets};
    use super::*;
    use crate::channels::registry::Config;
    use crate::channels::slack::TEST_API;
    use crate::channels::slack::tests::{ROOM, opened, serve};
    use crate::channels::testing::Database;

    const TEAM: &str = "T0OTHERTEAM";

    fn task(status: &str) -> Value {
        json!({ "type": "task_update", "id": "context", "title": "Reading", "status": status })
    }

    fn plan() -> Value {
        json!({ "type": "plan_update", "title": "Working" })
    }

    fn start<'a>(team: Option<&'a str>, chunks: &'a [Value]) -> Action<'a> {
        Action::Start {
            user: USER,
            team,
            chunks,
        }
    }

    fn finish(text: &str) -> Action<'_> {
        Action::Finish {
            ts: TS,
            chunks: &[],
            text: Some(text),
        }
    }

    /// The fault of `action` in the thread of `ROOM` before any call.
    fn refused(action: Action<'_>) -> Option<Fault> {
        Request::new(&connection(), ROOM, PARENT, false, action).err()
    }

    /// What `action` comes to when Slack answers `reply`, and the one call.
    async fn run(
        c: &Connection,
        room: &str,
        action: Action<'_>,
        reply: Value,
    ) -> (Result<String, Fault>, (String, Value)) {
        let (mock, slack) = serve(opened(), reply, Vec::new()).await;
        let request =
            Request::new(c, room, PARENT, room.starts_with('D'), action).expect("a valid request");
        let secrets = secrets("xoxb-fake", "xapp-fake");
        let result = TEST_API
            .scope(slack.api.url.clone(), request.send(&secrets))
            .await;
        let mut calls = mock.calls();
        assert_eq!(calls.len(), 1);
        let (method, auth, body) = calls.remove(0);
        assert_eq!(auth, "Bearer xoxb-fake");
        (result, (method, body))
    }

    #[tokio::test]
    async fn a_session_status_names_only_its_thread() {
        for (action, status) in [
            (Action::Processing, "processing"),
            (Action::Active, "active"),
        ] {
            let (result, (method, body)) =
                run(&connection(), ROOM, action, json!({ "ok": true })).await;
            assert_eq!(result.as_deref(), Ok(status));
            assert_eq!(method, "agents.sessions.setStatus");
            assert_eq!(
                body,
                json!({ "channel_id": ROOM, "thread_ts": PARENT, "status": status })
            );
        }
    }

    #[tokio::test]
    async fn a_plan_streams_into_the_answer() {
        let c = connection();
        let reply = json!({ "ok": true, "channel": ROOM, "ts": TS });
        let chunks = [plan(), task("in_progress")];
        let (result, (method, body)) =
            run(&c, ROOM, start(Some(TEAM), &chunks), reply.clone()).await;
        assert_eq!(result.as_deref(), Ok(TS));
        assert_eq!(method, "chat.startStream");
        assert_eq!(
            body,
            json!({
                "channel": ROOM, "thread_ts": PARENT, "task_display_mode": "plan",
                "chunks": chunks, "recipient_user_id": USER, "recipient_team_id": TEAM,
            })
        );

        let chunks = [task("complete")];
        let append = Action::Append {
            ts: TS,
            chunks: &chunks,
        };
        let (result, (method, body)) = run(&c, ROOM, append, reply.clone()).await;
        assert_eq!(result.as_deref(), Ok(TS));
        assert_eq!(method, "chat.appendStream");
        assert_eq!(body, json!({ "channel": ROOM, "ts": TS, "chunks": chunks }));

        let text = "<!channel> *hi* & :eyes: <@U0OTHER00>";
        let last = Action::Finish {
            ts: TS,
            chunks: &chunks,
            text: Some(text),
        };
        let (result, (method, body)) = run(&c, ROOM, last, reply.clone()).await;
        assert_eq!(result.as_deref(), Ok(TS));
        assert_eq!(method, "chat.stopStream");
        assert_eq!(
            body,
            json!({
                "channel": ROOM, "ts": TS, "session_status": "active", "chunks": chunks,
                "blocks": [{
                    "type": "section",
                    "expand": true,
                    "text": { "type": "plain_text", "text": text, "emoji": false },
                }],
            })
        );

        let bare = Action::Finish {
            ts: TS,
            chunks: &[],
            text: None,
        };
        let (_, (_, body)) = run(&c, ROOM, bare, reply).await;
        assert_eq!(
            body,
            json!({ "channel": ROOM, "ts": TS, "session_status": "active" })
        );
    }

    #[tokio::test]
    async fn only_a_direct_message_needs_no_team() {
        let chunks = [plan()];
        assert_eq!(refused(start(None, &chunks)), Some(Fault::Invalid));
        let mut c = connection();
        c.config.rules.dm = true;
        let reply = json!({ "ok": true, "ts": TS });
        let (result, (_, body)) = run(&c, DM, start(None, &chunks), reply).await;
        assert_eq!(result.as_deref(), Ok(TS));
        assert_eq!(body["channel"], DM);
        assert!(body.get("recipient_user_id").is_none() && body.get("recipient_team_id").is_none());
    }

    #[tokio::test]
    async fn refusals_differ_from_outages_and_closed_streams() {
        let chunks = [plan()];
        let c = connection();
        let error = |error: &str| json!({ "ok": false, "error": error });
        for (code, expected) in [
            ("feature_disabled", Fault::Forbidden),
            ("not_authorized", Fault::Forbidden),
            ("unknown_method", Fault::Forbidden),
            ("missing_scope", Fault::Forbidden),
            ("thread_ts_not_allowed", Fault::Invalid),
            ("ratelimited", Fault::Limited),
            ("internal_error", Fault::Unavailable),
        ] {
            let (result, _) = run(&c, ROOM, Action::Processing, error(code)).await;
            assert_eq!(result, Err(expected), "{code}");
        }
        for (code, expected) in [
            ("channel_type_not_supported", Fault::Forbidden),
            ("restricted_action_thread_locked", Fault::Forbidden),
            ("missing_recipient_team_id", Fault::Invalid),
            ("invalid_chunks", Fault::Invalid),
            ("fatal_error", Fault::Unavailable),
        ] {
            let (result, _) = run(&c, ROOM, start(Some(TEAM), &chunks), error(code)).await;
            assert_eq!(result, Err(expected), "{code}");
        }
        for (code, expected) in [
            ("message_not_in_streaming_state", Fault::Conflict),
            ("stopped_by_user", Fault::Conflict),
            ("message_not_owned_by_app", Fault::Forbidden),
            ("message_not_found", Fault::Invalid),
            ("msg_too_long", Fault::Invalid),
            ("invalid_blocks", Fault::Invalid),
            ("rate_limited", Fault::Limited),
            ("messaging_processing_failed", Fault::Unavailable),
        ] {
            let (result, _) = run(&c, ROOM, finish("hi"), error(code)).await;
            assert_eq!(result, Err(expected), "{code}");
        }
        // Started, but nothing can refer to it.
        for reply in [json!({ "ok": true }), json!({ "ok": true, "ts": "now" })] {
            let (result, _) = run(&c, ROOM, start(Some(TEAM), &chunks), reply).await;
            assert_eq!(result, Err(Fault::Unavailable));
        }
    }

    #[test]
    fn a_place_the_connection_does_not_reach_is_refused() {
        let mut c = connection();
        let place = |c: &Connection, room: &str, thread: &str, dm: bool| {
            Request::new(c, room, thread, dm, Action::Active).err()
        };
        assert_eq!(place(&c, ROOM, PARENT, false), None);
        for (room, dm) in [
            ("C0OTHERROOM", false),
            (DM, true),
            (DM, false),
            (ROOM, true),
        ] {
            assert_eq!(place(&c, room, PARENT, dm), Some(Fault::Forbidden));
        }
        for thread in ["", "now", "1.2/../3"] {
            assert_eq!(place(&c, ROOM, thread, false), Some(Fault::Invalid));
        }
        c.config.rules.dm = true;
        assert_eq!(place(&c, DM, PARENT, true), None);
        assert_eq!(place(&c, ROOM, PARENT, true), Some(Fault::Forbidden));
        c.config.provider = "discord".into();
        assert_eq!(place(&c, ROOM, PARENT, false), Some(Fault::Forbidden));
    }

    #[test]
    fn a_plan_holds_nothing_but_progress() {
        let with = |name: &str, value: Value| {
            let mut chunk = task("complete");
            chunk[name] = value;
            chunk
        };
        for chunk in [
            json!({ "type": "markdown_text", "text": "hi" }),
            json!({ "type": "blocks", "blocks": [] }),
            json!({ "type": "plan_update", "title": " " }),
            json!({ "type": "plan_update", "title": "a", "text": "b" }),
            json!("Working"),
            with("status", json!("done")),
            with("id", json!("../x")),
            with("title", json!("a\nb")),
            with("title", json!("a".repeat(MAX_TITLE_CHARS + 1))),
            with("title", json!(format!("ghp_{}", "a1".repeat(18)))),
            with("details", json!("why")),
            with("icon", json!({ "type": "icon", "name": "x" })),
            with("sources", json!([])),
        ] {
            let chunks = [plan(), chunk.clone()];
            for action in [
                start(Some(TEAM), &chunks),
                Action::Append {
                    ts: TS,
                    chunks: &chunks,
                },
                Action::Finish {
                    ts: TS,
                    chunks: &chunks,
                    text: None,
                },
            ] {
                assert_eq!(refused(action), Some(Fault::Invalid), "{chunk}");
            }
        }
        let many = vec![plan(); MAX_CHUNKS + 1];
        assert_eq!(refused(start(Some(TEAM), &many)), Some(Fault::Invalid));
        assert_eq!(refused(start(Some(TEAM), &[])), Some(Fault::Invalid));
        assert_eq!(
            refused(start(Some("E0OTHERORG"), &[plan()])),
            Some(Fault::Invalid)
        );
        let to_app = Action::Start {
            user: "B0SENTRY0",
            team: Some(TEAM),
            chunks: &[plan()],
        };
        assert_eq!(refused(to_app), Some(Fault::Invalid));
    }

    #[test]
    fn an_answer_a_stream_cannot_show_is_refused() {
        let shaped = format!("it is ghp_{}", "a1".repeat(18));
        let long = "a".repeat(MAX_SAY_CHARS + 1);
        for text in [" \n", "see https://example.com", &shaped, &long] {
            assert_eq!(refused(finish(text)), Some(Fault::Invalid), "{text}");
        }
        assert_eq!(refused(finish(&"\u{ac00}".repeat(MAX_SAY_CHARS))), None);
        let elsewhere = Action::Finish {
            ts: "../x",
            chunks: &[],
            text: None,
        };
        assert_eq!(refused(elsewhere), Some(Fault::Invalid));
    }

    #[test]
    fn long_answers_are_cut_between_lines_or_words() {
        let line = "\u{ac00}".repeat(1999);
        let word = "b".repeat(1999);
        for (text, expected) in [
            ("hi \n".to_owned(), vec!["hi".to_owned()]),
            (
                format!("{line}\n{line}"),
                vec![format!("{line}\n"), line.clone()],
            ),
            (
                format!("{word} {word}"),
                vec![format!("{word} "), word.clone()],
            ),
            (
                "c".repeat(MAX_SECTION_CHARS + 1),
                vec!["c".repeat(MAX_SECTION_CHARS), "c".to_owned()],
            ),
            (
                format!("\n{}", "d".repeat(MAX_SECTION_CHARS)),
                vec![
                    format!("\n{}", "d".repeat(MAX_SECTION_CHARS - 1)),
                    "d".to_owned(),
                ],
            ),
        ] {
            assert_eq!(sections(&text), expected);
        }
    }

    #[tokio::test]
    async fn a_changed_or_disabled_connection_sends_nothing() {
        let db = Database::create().await;
        let sponsor = db.pair().await;
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('owner', $1) RETURNING id",
        )
        .bind(sponsor)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot");
        let config = Config {
            owner,
            ..connection().config
        };
        let tokens = secrets("xoxb-fake", "xapp-fake");
        let c = registry::insert(&db.pool, sponsor, config, tokens, "U0TESTBOT")
            .await
            .expect("add a connection");
        let (mock, slack) = serve(opened(), json!({ "ok": true }), Vec::new()).await;
        let active = async |c: &Connection| {
            let sent = send(&db.pool, c, ROOM, PARENT, false, Action::Active);
            TEST_API.scope(slack.api.url.clone(), sent).await
        };
        assert_eq!(active(&c).await.as_deref(), Ok("active"));
        let stale = Connection {
            revision: c.revision + 1,
            ..c.clone()
        };
        assert_eq!(active(&stale).await, Err(Fault::Conflict));
        sqlx::query(
            "UPDATE croffle.channel_connections \
             SET config = jsonb_set(config, '{enabled}', 'false') WHERE id = $1",
        )
        .bind(&c.id)
        .execute(&db.pool)
        .await
        .expect("turn it off");
        assert_eq!(active(&c).await, Err(Fault::Forbidden));
        assert_eq!(mock.calls().len(), 1);
        db.drop().await;
    }
}
