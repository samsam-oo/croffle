//! Reviewed text for a new bot. Validate the whole selection before taking
//! the roster and event locks, then use the normal versioned document store.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use super::{skill_draft, store, write_device_document};
use crate::{Fault, api, guard};

const MAX_SKILLS: usize = 64;

#[derive(Deserialize)]
pub(crate) struct Skill(#[serde(deserialize_with = "api::object")] Fields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    title: String,
    summary: String,
    content: String,
}

pub(crate) struct BotImport {
    soul: Option<String>,
    memory: Option<String>,
    drafts: Vec<Value>,
}

impl BotImport {
    pub(crate) fn new(
        soul: Option<String>,
        memory: Option<String>,
        skills: &[Skill],
    ) -> Result<Self, Fault> {
        if (soul.is_none() && memory.is_none() && skills.is_empty()) || skills.len() > MAX_SKILLS {
            return Err(Fault::Invalid);
        }
        for text in soul.iter().chain(&memory) {
            store::text(text, store::MAX_CONTEXT_BYTES)?;
            if text.trim().is_empty() {
                return Err(Fault::Invalid);
            }
            guard::check(text)?;
        }
        let mut titles = HashSet::with_capacity(skills.len());
        let mut drafts = Vec::with_capacity(skills.len());
        for Skill(skill) in skills {
            if !titles.insert(skill.title.trim()) {
                return Err(Fault::Invalid);
            }
            drafts.push(skill_draft(&skill.title, &skill.summary, &skill.content)?);
        }
        Ok(Self {
            soul,
            memory,
            drafts,
        })
    }

    /// Only the insert trigger's two fresh version-1 documents are targets.
    /// The request cannot supply an ID or address the shared USER profile.
    pub(crate) async fn write(
        self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        device: i64,
    ) -> Result<(), Fault> {
        if self.soul.is_some() || self.memory.is_some() {
            let (soul, memory): (i64, i64) = sqlx::query_as(
                "SELECT soul_document_id, memory_document_id FROM croffle.bot_contexts \
                 WHERE bot_id = $1",
            )
            .bind(bot)
            .fetch_one(&mut **tx)
            .await?;
            for (id, content) in [(soul, self.soul), (memory, self.memory)] {
                if let Some(content) = content {
                    let mut edit = json!({"op": "edit", "id": id, "version": 1});
                    edit["content"] = Value::String(content);
                    write_device_document(tx, bot, device, edit).await?;
                }
            }
        }
        for draft in self.drafts {
            write_device_document(tx, bot, device, draft).await?;
        }
        Ok(())
    }
}
