//! Channel authority is retained by delayed answers and their descendants.

use serde_json::{Map, Value, json};
use sqlx::types::Json;

use super::Context;
use crate::auth::{Auth, Kind};
use crate::chat::chain::{self, Origin};
use crate::nodes::ToolOutput;
use crate::{Fault, guard};

/// Apply the same private-read policy to the channel driver and ordinary
/// chat dispatch. The provenance is engine-written, never model input.
pub async fn check(context: &Context<'_>, action: &str) -> Result<Option<ToolOutput>, Fault> {
    let row: Option<(Option<Json<Origin>>, bool)> = sqlx::query_as(concat!(
        "SELECT k.origin, ",
        chain::origin_live!("k.origin"),
        " FROM croffle.turn_chains k WHERE k.turn = $1",
    ))
    .bind(context.turn)
    .fetch_optional(context.pool)
    .await?;
    let Some((origin, live)) = row else {
        return Ok(None);
    };
    if !live {
        return Err(Fault::Forbidden);
    }
    let Some(Json(Origin::Channel {
        memory,
        profile,
        documents,
        ..
    })) = origin
    else {
        return Ok(None);
    };
    if memory && profile {
        return Ok(None);
    }
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return Ok(None);
    };
    let Ok(Value::Object(request)) = serde_json::from_str(body) else {
        return Ok(None);
    };
    let Some(op) = request.get("op").and_then(Value::as_str) else {
        return Ok(None);
    };
    let private: &[&str] = match verb {
        "/history" => &["recall"],
        "/manage" => &["chats", "history"],
        "/notify" => &["list"],
        _ => &[],
    };
    if private.contains(&op) {
        return Err(Fault::Forbidden);
    }
    if verb != "/doc" {
        return Ok(None);
    }
    if !documents {
        return Err(Fault::Forbidden);
    }
    guard::check(action)?;
    let (soul, memory_id): (i64, i64) = sqlx::query_as(
        "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts WHERE bot_id = $1",
    )
    .bind(context.bot)
    .fetch_one(context.pool)
    .await?;
    let memory = memory.then_some(memory_id);
    let user = if profile {
        sqlx::query_scalar::<_, i64>("SELECT id FROM croffle.documents WHERE bot_id IS NULL")
            .fetch_optional(context.pool)
            .await?
    } else {
        None
    };
    match op {
        "context" => {
            if request
                .keys()
                .any(|key| !matches!(key.as_str(), "op" | "scope"))
                || request
                    .get("scope")
                    .is_some_and(|scope| scope.as_str() != Some("context"))
            {
                return Err(Fault::Invalid);
            }
            let auth = Auth::new(context.pool.clone());
            auth.check(context.device, Kind::Device).await?;
            let mut docs = Map::new();
            let mut ids = vec![("soul", soul)];
            if let Some(memory) = memory {
                ids.push(("memory", memory));
            }
            if let Some(user) = user {
                ids.push(("user", user));
            }
            for (role, id) in ids {
                let request = json!({"op":"read", "id":id});
                let action = format!("/doc {request}");
                let Value::Object(request) = request else {
                    return Err(Fault::Invalid);
                };
                let text = super::doc(context, &auth, &action, "read", request).await?;
                let document = serde_json::from_str(&text).map_err(|_| Fault::Invalid)?;
                docs.insert(role.to_owned(), document);
            }
            let text = Value::Object(docs).to_string();
            guard::check(&text)?;
            Ok(Some(text.into()))
        }
        "read" | "edit" => {
            let id = request
                .get("id")
                .and_then(Value::as_i64)
                .ok_or(Fault::Invalid)?;
            if id != soul && memory != Some(id) && user != Some(id) {
                return Err(Fault::Forbidden);
            }
            Ok(None)
        }
        _ => Err(Fault::Forbidden),
    }
}
