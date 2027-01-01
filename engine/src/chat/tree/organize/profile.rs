//! Descriptive bot context for the workspace's Organize helper, not a turn's
//! memory context. Read only the actual SOUL link, never a title-based lookup.

use std::collections::HashMap;

use crate::db::PgPool;
use crate::{Fault, guard};

/// Bytes per bot before JSON escaping, shared by naming and Organize. The
/// caller still budgets the actual encoded prompt.
const MAX_PROFILE: usize = 1536;

pub(in crate::chat) async fn load(
    pool: &PgPool,
    bot_ids: &[i64],
) -> Result<HashMap<i64, String>, Fault> {
    if bot_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT b.id, b.name, coalesce(d.summary, ''), coalesce(d.content, '') \
         FROM croffle.bots b \
         LEFT JOIN croffle.bot_contexts c ON c.bot_id = b.id \
         LEFT JOIN croffle.documents d ON d.bot_id = b.id AND d.id = c.soul_document_id \
         WHERE b.id = ANY ($1)",
    )
    .bind(bot_ids)
    .fetch_all(pool)
    .await?;
    let mut profiles = HashMap::with_capacity(rows.len());
    for (id, name, summary, soul) in rows {
        let mut text = String::new();
        append(&mut text, "Roster name: ", &name, 256);
        append(&mut text, "Description: ", &summary, 384);
        // SOUL is also where the profile editor stores identity and instructions;
        // an untouched roster name need not be the bot's actual identity.
        append(
            &mut text,
            "SOUL identity and instructions: ",
            &soul,
            MAX_PROFILE,
        );
        if !text.is_empty() {
            profiles.insert(id, text);
        }
    }
    Ok(profiles)
}

fn append(out: &mut String, label: &str, value: &str, field_bytes: usize) {
    // Check the whole field, even when a credential lies beyond the excerpt.
    if guard::check(value).is_err() || value.trim().is_empty() {
        return;
    }
    let separator = usize::from(!out.is_empty());
    let room = MAX_PROFILE.saturating_sub(out.len() + separator + label.len());
    let bytes = value.floor_char_boundary(room.min(field_bytes));
    if bytes == 0 {
        return;
    }
    if separator > 0 {
        out.push('\n');
    }
    out.push_str(label);
    out.extend(
        value[..bytes]
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c }),
    );
}
