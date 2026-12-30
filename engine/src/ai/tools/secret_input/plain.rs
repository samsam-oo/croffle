//! `/secrets {"op":"read"}`: the values of one saved item that are no
//! secrets, such as an email, for the bot to type itself (ADR 0292). They
//! reach the AI provider like any tool answer.
//!
//! It never asks. The kind of a field decides, and no other field is taken
//! from the item or asked of its provider. What still looks like a
//! credential is left to the secure form, named without its value.

use serde::Serialize;
use serde_json::json;

use super::super::{Context, answer, schedule};
use super::{Caller, can_auto};
use crate::auth::Auth;
use crate::config::ApprovalMode;
use crate::vault::{self, Field, Values};
use crate::{Fault, guard, settings};

const KINDS: [&str; 3] = ["email", "text", "url"];
/// Longest value the bot gets, in bytes. Longer text is a note, and an item's
/// values must fit one answer together.
const MAX_VALUE: usize = 1024;

#[derive(Serialize)]
struct Shown<'a> {
    #[serde(flatten)]
    field: &'a Field,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    withheld: bool,
}

impl<'a> Shown<'a> {
    fn new(field: &'a Field, value: &'a str) -> Self {
        let value = plain(field, value).then_some(value);
        Self {
            field,
            value,
            withheld: value.is_none(),
        }
    }
}

/// Whether the guard takes `value` for a credential neither alone nor after
/// what the user calls it.
fn plain(field: &Field, value: &str) -> bool {
    value.len() <= MAX_VALUE
        && guard::check(value).is_ok()
        && [&field.id, &field.label]
            .iter()
            .all(|name| guard::check(&format!("{name}: {value}")).is_ok())
}

pub(super) async fn read(
    context: &Context<'_>,
    caller: Caller,
    origin: &str,
    item_id: &str,
) -> Result<String, Fault> {
    vault::validate_origin(origin)?;
    let outcome = values(context, caller, origin, item_id).await;
    if let Err(fault) = &outcome {
        let outcome = match fault {
            Fault::Unavailable => "failed",
            _ => "denied",
        };
        vault::audit(context.pool, caller.bot, origin, outcome).await?;
    }
    outcome
}

async fn values(
    context: &Context<'_>,
    caller: Caller,
    origin: &str,
    item_id: &str,
) -> Result<String, Fault> {
    if !can_auto(context).await? {
        return Err(Fault::Forbidden);
    }
    let pool = context.pool;
    let mut fields = vault::eligible(pool, caller.bot, origin, caller.epoch)
        .await?
        .into_iter()
        .find(|item| item.id == item_id && item.approval == "auto")
        .ok_or(Fault::Forbidden)?
        .fields;
    fields.retain(|field| KINDS.contains(&field.kind.as_str()));
    if fields.is_empty() {
        return answer(json!({"fields":[]}));
    }
    let values = Values(
        vault::resolve_auto(
            pool,
            context.nodes,
            (caller.device, caller.epoch),
            caller.bot,
            origin,
            item_id,
            &fields,
        )
        .await?,
    );
    let mut shown = Vec::with_capacity(fields.len());
    for field in &fields {
        let value = values.0.get(&field.id).ok_or(Fault::Unavailable)?;
        shown.push(Shown::new(field, value));
    }
    let text = answer(json!({"fields":shown}))?;
    // Nothing is locked across provider I/O. Reauthorize after it, and
    // release nothing unless its record is stored.
    Auth::new(pool.clone()).active().await?;
    let mut tx = pool.begin().await?;
    settings::lock_learning(&mut tx, caller.bot).await?;
    if settings::approvals_in(&mut tx, caller.bot, context.approval_mode)
        .await?
        .computer
        != ApprovalMode::Auto
    {
        return Err(Fault::Forbidden);
    }
    schedule::lock_devices(&mut tx, &[caller.device]).await?;
    let expires_at = vault::recheck(&mut tx, item_id).await?;
    vault::require_unlocked(&mut tx, caller.epoch).await?;
    vault::record_read(&mut tx, caller.bot, origin).await?;
    caller.lock_turn(&mut tx).await?;
    vault::check_expiry(expires_at)?;
    tx.commit().await?;
    crate::rpc::changes::publish(context.pool, croffle_proto::v1::RpcMethod::VaultGet);
    crate::rpc::changes::publish(context.pool, croffle_proto::v1::RpcMethod::InboxGet);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(id: &str, label: &str) -> Field {
        Field {
            id: id.into(),
            label: label.into(),
            kind: "text".into(),
        }
    }

    #[test]
    fn a_value_shaped_or_named_like_a_credential_is_withheld() {
        let key = format!("sk-proj-{}", "Ab1".repeat(14));
        let long = "a ".repeat(MAX_VALUE / 2 + 1);
        for (id, label, value, given) in [
            ("username", "Username", "alex@example.com", true),
            ("address", "Address", "1 Example Street\nSeoul 04524", true),
            ("site", "Site", "https://example.com/start?tab=2", true),
            ("username", "Username", key.as_str(), false),
            ("site", "Site", "https://alex:hunter2x9@example.com/", false),
            ("extra", "Password", "Tr0ub4dor-3x", false),
            ("api_key", "Extra", "Tr0ub4dor-3x", false),
            ("note", "Note", long.as_str(), false),
        ] {
            let mut expected = json!({"id":id, "label":label, "kind":"text"});
            if given {
                expected["value"] = json!(value);
            } else {
                expected["withheld"] = json!(true);
            }
            let field = field(id, label);
            assert_eq!(json!(Shown::new(&field, value)), expected);
        }
    }
}
