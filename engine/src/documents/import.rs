//! Reviewed text for a new bot. Validate the whole selection before taking
//! the roster and event locks, then use the normal versioned document store.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use super::{MAX_CONTENT_BYTES, guarded, store, write_device_document};
use crate::ai::tools::skill::{self, Origin};
use crate::{Fault, api, guard};

const MAX_SKILLS: usize = 64;
const MAX_NOTES: usize = 512;

#[derive(Deserialize)]
pub(crate) struct Note(#[serde(deserialize_with = "api::object")] NoteFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteFields {
    title: String,
    content: String,
}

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
    notes: Vec<store::NewNote>,
}

impl BotImport {
    pub(crate) fn new(
        soul: Option<String>,
        memory: Option<String>,
        skills: &[Skill],
        notes: Vec<Note>,
        has_chats: bool,
    ) -> Result<Self, Fault> {
        if (soul.is_none()
            && memory.is_none()
            && skills.is_empty()
            && notes.is_empty()
            && !has_chats)
            || skills.len() > MAX_SKILLS
            || notes.len() > MAX_NOTES
        {
            return Err(Fault::Invalid);
        }
        let mut checked = Vec::with_capacity(notes.len());
        for Note(note) in notes {
            checked.push(store::NewNote::checked(note.title, note.content)?);
        }
        for text in soul.iter().chain(&memory) {
            store::text(text, MAX_CONTENT_BYTES)?;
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
            let draft = skill::imported_draft(&skill.title, &skill.summary, &skill.content)?;
            guarded(&draft)?;
            drafts.push(draft);
        }
        Ok(Self {
            soul,
            memory,
            drafts,
            notes: checked,
        })
    }

    /// Do the potentially large indexing work before taking the tree and
    /// event locks. Only these new IDs need announcements after that.
    pub(crate) async fn insert_notes(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
    ) -> Result<Vec<i64>, Fault> {
        let mut ids = Vec::with_capacity(self.notes.len());
        for note in self.notes.drain(..) {
            ids.push(note.insert(tx, bot).await?);
        }
        Ok(ids)
    }

    /// Only the insert trigger's two fresh version-1 documents are targets.
    /// The request cannot supply an ID or address the shared USER profile.
    /// The skills are enabled in `tx` too, with approvals in the bot's new
    /// `session`: the user's selection approves exactly these versions,
    /// whatever the bot's approval policy. The caller holds the lock on
    /// `device`, taken before the event log.
    pub(crate) async fn write(
        self,
        tx: &mut Transaction<'_, Postgres>,
        bot: i64,
        session: i64,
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
            let id = write_device_document(tx, bot, device, draft).await?;
            let new = (id, 1);
            match skill::activate_new(tx, bot, session, device, new, Origin::Imported).await {
                // Too long to enable: it stays a draft, as the review said.
                Ok(()) | Err(Fault::Limited) => {}
                Err(fault) => return Err(fault),
            }
        }
        Ok(())
    }
}
