//! Workspace-owned coding sessions. Only the node worker drives ACP; callers
//! commit intents, never execute a command or replay a lost response.
mod driver;
mod read;
mod wake;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use croffle_proto::v1::RpcMethod;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use super::{branch, chain, job, turn_runs};
use crate::config::ApprovalMode;
use crate::db::PgPool;
use crate::node_wire::{FILES, SHELL};
use crate::nodes::{Hub, commands};
use crate::services::Services;
use crate::{Fault, api, changes, guard, http, settings, text};

pub use driver::{pass, recover, worker};
pub use wake::{claim, pending, started};

pub const MAX_BYTES: usize = 24 * 1024;
const SCOPES: u32 = SHELL | FILES;

#[derive(Clone, Copy)]
pub struct Origin {
    pub bot: i64,
    pub chat: i64,
    pub turn: i64,
    pub mode: ApprovalMode,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Start {
        node: i64,
        folder: String,
        task: String,
        title: Option<String>,
    },
    List {
        chat_id: Option<i64>,
        offset: Option<i64>,
    },
    Detail {
        id: i64,
        before: Option<i64>,
        limit: Option<i64>,
        files: Option<i64>,
    },
    Body {
        id: i64,
        step: i64,
    },
    Link {
        id: i64,
        chat_id: Option<i64>,
    },
    Instruct {
        id: i64,
        text: String,
    },
    Answer {
        id: i64,
        request_id: i64,
        text: String,
        reason: Option<String>,
    },
    Escalate {
        id: i64,
        request_id: i64,
    },
    Delegate {
        id: i64,
        request_id: i64,
    },
    Decide {
        id: i64,
        request_id: i64,
        allow: bool,
    },
    Stop {
        id: i64,
    },
}

pub async fn post(State(state): State<Services>, method: RpcMethod, request: Request) -> Response {
    use RpcMethod::*;
    let mut op = match method {
        AcpList => "list",
        AcpDetail => "detail",
        AcpBody => "body",
        AcpLink => "link",
        AcpInstruct => "instruct",
        AcpAnswer => "answer",
        AcpDecide => "decide",
        AcpStop => "stop",
        _ => return http::fault(Fault::Invalid),
    };
    let device = match api::device(&state, request.headers()).await {
        Ok(d) => d,
        Err(e) => return http::fault(e),
    };
    let mut value: Value = match api::read_json_within(request, MAX_BYTES).await {
        Ok(v) => v,
        Err(response) => return response,
    };
    // The user's answer may be that the bot answers.
    if op == "answer"
        && let Some(fields) = value.as_object_mut()
        && fields.remove("delegate").is_some_and(|v| v == true)
    {
        op = "delegate";
    }
    match execute(&state.pool, &state.nodes, device, None, op, value).await {
        Ok(body) => api::respond(StatusCode::OK, &body),
        Err(e) => http::fault(e),
    }
}

fn checked(value: &str, max: usize) -> Result<(), Fault> {
    if value.trim().is_empty() || value.len() > max || value.contains('\0') {
        return Err(Fault::Invalid);
    }
    guard::check_shown(value)
}

fn changed(pool: &PgPool) {
    changes::publish(pool, RpcMethod::AcpList);
}

async fn eligible(tx: &mut Transaction<'_, Postgres>, chat: i64, bot: i64) -> Result<(), Fault> {
    sqlx::query(concat!("SELECT s.id FROM croffle.sessions s WHERE s.id=$1 AND ($2::bigint=0 OR s.bot_id=$2 OR $2=ANY(s.members)) AND ",branch::own_chat!()," FOR SHARE OF s"))
        .bind(chat).bind(bot).fetch_optional(&mut **tx).await?.ok_or(Fault::Forbidden)?;
    Ok(())
}

/// `origin` is supplied by the turn, never by an RPC body. The paired
/// device alone may answer an escalated question or decide a permission.
pub async fn execute(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    origin: Option<Origin>,
    op: &str,
    mut value: Value,
) -> Result<Value, Fault> {
    if value
        .as_object_mut()
        .ok_or(Fault::Invalid)?
        .insert("op".into(), op.into())
        .is_some()
    {
        return Err(Fault::Invalid);
    }
    let action: Action = serde_json::from_value(value).map_err(|_| Fault::Invalid)?;
    // Development follow-ups may extend a reload; production stops refuse
    // new coding work. Existing worker controls remain usable in either case.
    let _admission = if matches!(action, Action::Start { .. } | Action::Instruct { .. }) {
        Some(nodes.drain().interactive()?)
    } else {
        None
    };
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT id FROM croffle.devices WHERE id=$1 AND kind='device' FOR SHARE")
        .bind(device)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Fault::Unauthorized)?;
    if let Some(o) = origin {
        if matches!(action, Action::Start { .. } | Action::Instruct { .. }) {
            sqlx::query("SELECT id FROM croffle.bots WHERE id=$1 FOR NO KEY UPDATE")
                .bind(o.bot)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Forbidden)?;
            chain::extend_command(&mut tx, o.turn).await?;
        }
        turn_runs(&mut *tx, o.chat, o.bot, o.turn).await?;
        eligible(&mut tx, o.chat, o.bot).await?;
    }
    let id = match action {
        Action::Start {
            node,
            folder,
            task,
            title,
        } => {
            let o = origin.ok_or(Fault::Forbidden)?;
            checked(&task, 8192)?;
            checked(&folder, 1024)?;
            if folder.chars().any(text::invisible)
                || folder.starts_with(['/', '\\'])
                || folder
                    .split(['/', '\\'])
                    .any(|part| part == ".." || part.contains(':'))
            {
                return Err(Fault::Invalid);
            }
            let title = job::name(title.as_deref().unwrap_or(&task))?.ok_or(Fault::Invalid)?;
            nodes.allowed_for(&mut *tx, node, SCOPES, o.bot).await?;
            if !nodes.linked(node) {
                return Err(Fault::Unavailable);
            }
            let active: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM croffle.acp_sessions WHERE bot_id=$1 AND ended_at IS NULL",
            )
            .bind(o.bot)
            .fetch_one(&mut *tx)
            .await?;
            if active >= 4 {
                return Err(Fault::Limited);
            }
            let manual = settings::approvals_in(&mut tx, o.bot, o.mode)
                .await?
                .commands
                == ApprovalMode::Manual;
            let id:i64=sqlx::query_scalar("INSERT INTO croffle.acp_sessions (bot_id,chat_id,turn,device_id,node_id,worker_key,title,folder,task,manual,state,dispatch) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'starting','{\"op\":\"start\"}') RETURNING id")
                .bind(o.bot).bind(o.chat).bind(o.turn).bind(device).bind(node).bind(commands::new_key()?).bind(title).bind(&folder).bind(&task).bind(o.mode==ApprovalMode::Manual).fetch_one(&mut *tx).await?;
            link(&mut tx, id, o.chat).await?;
            if manual {
                let command = format!("Claude Code · {folder}\n{task}");
                let step = Step::plain("approval", &command).save(&mut tx, id).await?;
                let pending = json!({"kind":"start","id":step,"text":command});
                sqlx::query("UPDATE croffle.acp_sessions SET state='approval',pending=$2,dispatch=NULL WHERE id=$1").bind(id).bind(pending).execute(&mut *tx).await?;
            }
            tx.commit().await?;
            changed(pool);
            return Ok(json!({"id":id,"state":if manual{"approval"}else{"starting"}}));
        }
        Action::List { chat_id, offset } => {
            return read::list(&mut tx, origin, chat_id, offset.unwrap_or(0)).await;
        }
        Action::Body { id, .. }
        | Action::Detail { id, .. }
        | Action::Answer { id, .. }
        | Action::Decide { id, .. }
        | Action::Stop { id }
        | Action::Link { id, .. }
        | Action::Instruct { id, .. }
        | Action::Escalate { id, .. }
        | Action::Delegate { id, .. } => id,
    };
    let row:Session=sqlx::query_as("SELECT bot_id,node_id,state,pending,bot_answers,cardinality(queued) AS queued, ended_at > now()-interval '9 minutes' AS warm FROM croffle.acp_sessions WHERE id=$1 FOR UPDATE")
        .bind(id).fetch_optional(&mut *tx).await?.ok_or(Fault::Invalid)?;
    if let Some(o) = origin {
        if row.bot_id != o.bot {
            return Err(Fault::Forbidden);
        }
        if !matches!(action, Action::Link { .. }) {
            sqlx::query("SELECT 1 FROM croffle.acp_links WHERE session_id=$1 AND chat_id=$2")
                .bind(id)
                .bind(o.chat)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(Fault::Forbidden)?;
        }
        if !matches!(action, Action::Stop { .. }) {
            nodes
                .allowed_for(&mut *tx, row.node_id, SCOPES, o.bot)
                .await?;
        }
    }
    if let Some(o) = origin
        && matches!(
            action,
            Action::Link { .. } | Action::Instruct { .. } | Action::Answer { .. }
        )
    {
        // Inputs and links share the worker's future wake source. Keep the
        // first restricted source, even after later owner or bot inputs.
        // The session row is locked, and a rejected action rolls this back.
        sqlx::query(concat!(
            "UPDATE croffle.acp_sessions a SET turn=$2 WHERE a.id=$1 AND ",
            crate::forbids_memory!("$2"),
            " AND NOT ",
            crate::forbids_memory!("a.turn"),
        ))
        .bind(id)
        .bind(o.turn)
        .execute(&mut *tx)
        .await?;
    }
    let result = match action {
        Action::Detail {
            files: Some(offset),
            before: None,
            limit: None,
            ..
        } if origin.is_none() => return read::files(&mut tx, id, offset).await,
        Action::Detail { files: Some(_), .. } => return Err(Fault::Invalid),
        Action::Detail { before, limit, .. } => {
            let answer = read::detail(&mut tx, id, before, limit, origin.is_some()).await?;
            if origin.is_some() && matches!(row.state.as_str(), "done" | "failed") {
                let rendered = answer.to_string();
                if rendered.len() > text::MAX_TOOL_ANSWER {
                    return Err(Fault::Limited);
                }
                guard::check(&rendered)?;
                sqlx::query("UPDATE croffle.acp_sessions SET wake=false WHERE id=$1 AND wake")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            return Ok(answer);
        }
        Action::Body { step, .. } => {
            let body = read::body(&mut tx, id, step).await?;
            if origin.is_some() && row.state == "done" {
                guard::check(&body.to_string())?;
                sqlx::query("UPDATE croffle.acp_sessions SET wake=false WHERE id=$1 AND wake AND $2=(SELECT max(id) FROM croffle.acp_steps WHERE session_id=$1 AND kind='done')").bind(id).bind(step).execute(&mut *tx).await?;
                tx.commit().await?;
            }
            return Ok(body);
        }
        Action::Link { chat_id, .. } => {
            let chat = chat_id.or(origin.map(|o| o.chat)).ok_or(Fault::Invalid)?;
            if origin.is_some_and(|o| o.chat != chat) {
                return Err(Fault::Forbidden);
            }
            eligible(&mut tx, chat, origin.map_or(0, |o| o.bot)).await?;
            link(&mut tx, id, chat).await?;
            json!({"ok":true})
        }
        Action::Instruct { text, .. } => {
            checked(&text, 8192)?;
            nodes
                .allowed_for(&mut *tx, row.node_id, SCOPES, row.bot_id)
                .await?;
            if row.queued >= 8 {
                return Err(Fault::Limited);
            }
            match row.state.as_str() {
                "done" if row.warm == Some(true) => {
                    sqlx::query("UPDATE croffle.acp_sessions SET dispatch=$2, state='running', result=NULL, ended_at=NULL,wake=false,updated_at=now() WHERE id=$1").bind(id).bind(json!({"op":"instruct","text":text})).execute(&mut *tx).await?;
                }
                "starting" | "running" | "approval" | "bot_question" | "question" => {
                    sqlx::query("UPDATE croffle.acp_sessions SET queued=array_append(queued,$2) WHERE id=$1").bind(id).bind(&text).execute(&mut *tx).await?;
                }
                _ => return Err(Fault::Conflict),
            }
            Step::plain("instruction", &text).save(&mut tx, id).await?;
            json!({"ok":true})
        }
        Action::Escalate { request_id, .. } => {
            if origin.is_none() {
                return Err(Fault::Forbidden);
            }
            row.request("bot_question", request_id)?;
            escalate(&mut tx, id).await?;
            json!({"ok":true})
        }
        Action::Delegate { request_id, .. } => {
            if origin.is_some() {
                return Err(Fault::Forbidden);
            }
            row.request("question", request_id)?;
            sqlx::query("UPDATE croffle.acp_sessions SET state='bot_question',pending=pending||'{\"delegated\":true}',wake=true,wake_turn=NULL,updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
            json!({"ok":true})
        }
        Action::Answer {
            request_id,
            text,
            reason,
            ..
        } => {
            checked(&text, 4096)?;
            let by_bot = origin.is_some();
            let request =
                row.request(if by_bot { "bot_question" } else { "question" }, request_id)?;
            // The user left this one to the bot, whatever it is about.
            let delegated = request["delegated"] == true;
            let mut step = Step::plain(if by_bot { "bot_answer" } else { "user_answer" }, &text);
            if by_bot {
                let why = reason.as_deref().ok_or(Fault::Invalid)?;
                checked(why, 512)?;
                if !delegated
                    && (row.bot_answers >= 3 || driver::protected(&text) || driver::protected(why))
                {
                    return Err(Fault::Forbidden);
                }
                step.reason = reason;
            } else if reason.is_some() {
                return Err(Fault::Invalid);
            }
            step.save(&mut tx, id).await?;
            dispatch(
                &mut tx,
                id,
                json!({"op":"answer","text":text}),
                by_bot && !delegated,
            )
            .await?;
            json!({"ok":true})
        }
        Action::Decide {
            request_id, allow, ..
        } => {
            if origin.is_some() {
                return Err(Fault::Forbidden);
            }
            let start = row.request("approval", request_id)?["kind"] == "start";
            Step::plain(if allow { "approved" } else { "denied" }, "")
                .save(&mut tx, id)
                .await?;
            if start && !allow {
                driver::end(&mut tx, id, "stopped", "denied").await?;
            } else {
                dispatch(
                    &mut tx,
                    id,
                    if start {
                        json!({"op":"start"})
                    } else {
                        json!({"op":"decide","allow":allow})
                    },
                    false,
                )
                .await?;
            }
            json!({"ok":true})
        }
        Action::Stop { .. } => {
            if matches!(row.state.as_str(), "failed" | "stopped" | "done") {
                return Err(Fault::Conflict);
            }
            if row.pending.as_ref().is_some_and(|p| p["kind"] == "start") {
                driver::end(&mut tx, id, "stopped", "request").await?;
            } else {
                sqlx::query("UPDATE croffle.acp_sessions SET state='stopping',pending=NULL,dispatch=NULL,wake=false,ended_at=NULL,queued='{}',updated_at=now() WHERE id=$1").bind(id).execute(&mut *tx).await?;
            }
            json!({"ok":true})
        }
        _ => return Err(Fault::Invalid),
    };
    tx.commit().await?;
    if origin.is_some() {
        changed(pool);
    }
    Ok(result)
}

#[derive(sqlx::FromRow)]
struct Session {
    bot_id: i64,
    node_id: i64,
    state: String,
    pending: Option<Value>,
    bot_answers: i32,
    queued: i32,
    warm: Option<bool>,
}
impl Session {
    fn request(&self, state: &str, id: i64) -> Result<&Value, Fault> {
        self.pending
            .as_ref()
            .filter(|p| self.state == state && p["id"] == id)
            .ok_or(Fault::Conflict)
    }
}
async fn link(tx: &mut Transaction<'_, Postgres>, id: i64, chat: i64) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.acp_links (session_id,chat_id) VALUES ($1,$2) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(chat)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
async fn escalate(tx: &mut Transaction<'_, Postgres>, id: i64) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.acp_sessions SET state='question',wake=false,updated_at=now() WHERE id=$1 AND state='bot_question'").bind(id).execute(&mut **tx).await?;
    Ok(())
}
async fn dispatch(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    args: Value,
    bot: bool,
) -> Result<(), Fault> {
    sqlx::query("UPDATE croffle.acp_sessions SET state='running',dispatch=$2,pending=NULL,wake=false,bot_answers=bot_answers+$3,updated_at=now() WHERE id=$1").bind(id).bind(args).bind(i32::from(bot)).execute(&mut **tx).await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    kind: String,
    text: String,
    file: Option<String>,
    added: Option<i32>,
    removed: Option<i32>,
    size: Option<i64>,
    #[serde(default)]
    cut: bool,
    #[serde(skip)]
    reason: Option<String>,
}
impl Step {
    fn plain(kind: &str, text: &str) -> Self {
        Self {
            kind: kind.into(),
            text: text.into(),
            file: None,
            added: None,
            removed: None,
            size: None,
            cut: false,
            reason: None,
        }
    }
    async fn save(&self, tx: &mut Transaction<'_, Postgres>, id: i64) -> Result<i64, Fault> {
        let summary = match self.kind.as_str() {
            "diff" | "output" => "",
            _ => text::cut(&self.text, 240),
        };
        Ok(sqlx::query_scalar("INSERT INTO croffle.acp_steps (session_id,kind,summary,body,file,added,removed,size,cut,reason) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id")
            .bind(id).bind(&self.kind).bind(summary).bind(&self.text).bind(&self.file).bind(self.added).bind(self.removed).bind(self.size.unwrap_or(self.text.len() as i64)).bind(self.cut).bind(&self.reason).fetch_one(&mut **tx).await?)
    }
}
