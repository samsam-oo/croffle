//! `POST /api/ai/dreams`: only a paired device may act on a visible idea.
//! The suggestion identifies the item, never the work. `schedule` and
//! `skill` require the complete, separately confirmed fields. `later` hides
//! one suggestion for an hour; `dismiss` also suppresses future matches.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ai::tools::schedule;
use crate::api::{device, read_json_within, respond};
use crate::documents::{self, Unique};
use crate::http::{self, AppState};
use crate::{Fault, settings};

#[derive(Deserialize)]
struct Action {
    bot_id: i64,
    idea: String,
    expires_at_ms: i64,
    #[serde(flatten)]
    choice: Choice,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Choice {
    Later {},
    Dismiss {},
    Schedule {
        text: String,
        cron: String,
        zone: String,
        #[serde(default)]
        new_chat: bool,
    },
    Skill {
        title: String,
        summary: String,
        content: String,
    },
}

#[derive(Serialize)]
struct Applied {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i64>,
}

pub(crate) async fn handle(State(state): State<AppState>, request: Request) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Unique(body) = match read_json_within(request, http::MAX_IDEA_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match apply(&state, device, body).await {
        Ok(id) => respond(StatusCode::OK, &Applied { ok: true, id }),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(state: &AppState, device: i64, body: Value) -> Result<Option<i64>, Fault> {
    documents::guarded(&body)?;
    let Action {
        bot_id: bot,
        idea,
        expires_at_ms,
        choice,
    } = serde_json::from_value(body).map_err(|_| Fault::Invalid)?;
    if bot <= 0 || idea.trim().is_empty() || idea.contains('\0') || expires_at_ms <= 0 {
        return Err(Fault::Invalid);
    }
    let mut tx = state.pool.begin().await?;
    // The same lock serializes a competing action, a switch and publication
    // of a new batch. Check visibility by the database clock after waiting.
    settings::lock_learning(&mut tx, bot).await?;
    schedule::lock_devices(&mut tx, &[device]).await?;
    if !settings::learning(&mut *tx, bot).await?.dream_enabled() {
        return Err(Fault::Conflict);
    }
    let later = matches!(choice, Choice::Later {});
    // Consume every spelling of this suggestion, or keep it for later.
    // In the latter case rotate the batch token by one millisecond so the
    // same request can't be replayed when it reappears. Never extend the
    // original lifetime, and leave at least 15 minutes after the snooze.
    let consumed = sqlx::query(
        "UPDATE croffle.dream_reviews r SET \
            ideas = CASE WHEN $4 THEN r.ideas ELSE ARRAY( \
                SELECT item FROM unnest(r.ideas) item \
                WHERE croffle.dream_idea_key(item) <> croffle.dream_idea_key($2)) END, \
            ideas_until = CASE WHEN $4 THEN r.ideas_until - interval '1 millisecond' \
                               ELSE r.ideas_until END \
         FROM croffle.current_dream_ideas v \
         WHERE r.bot_id = $1 AND v.bot_id = r.bot_id AND $2 = ANY(v.ideas) \
           AND v.expires_at_ms = $3 AND (NOT $4 OR \
                r.ideas_until - interval '1 millisecond' >= statement_timestamp() + interval '75 minutes')",
    )
    .bind(bot)
    .bind(&idea)
    .bind(expires_at_ms)
    .bind(later)
    .execute(&mut *tx)
    .await?;
    if consumed.rows_affected() == 0 {
        return Err(Fault::Conflict);
    }
    let draft = matches!(choice, Choice::Skill { .. });
    let id = match choice {
        Choice::Later {} | Choice::Dismiss {} => {
            sqlx::query(
                "DELETE FROM croffle.dream_idea_choices \
                 WHERE bot_id = $1 AND hidden_until <= statement_timestamp()",
            )
            .bind(bot)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO croffle.dream_idea_choices (bot_id, idea_key, hidden_until) \
                 VALUES ($1, croffle.dream_idea_key($2), \
                         CASE WHEN $3 THEN statement_timestamp() + interval '1 hour' END)",
            )
            .bind(bot)
            .bind(&idea)
            .bind(later)
            .execute(&mut *tx)
            .await?;
            None
        }
        Choice::Schedule {
            text,
            cron,
            zone,
            new_chat,
        } => {
            if cron.contains('\0') || zone.contains('\0') {
                return Err(Fault::Invalid);
            }
            let id = schedule::confirmed_prompt(&mut tx, bot, device, text, cron, zone, new_chat);
            Some(id.await?)
        }
        Choice::Skill {
            title,
            summary,
            content,
        } => Some(documents::draft_skill(&mut tx, bot, device, &title, &summary, &content).await?),
    };
    tx.commit().await?;
    if draft {
        state.events.notify();
    }
    Ok(id)
}
