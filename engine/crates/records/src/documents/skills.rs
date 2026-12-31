//! Skills as stored: documents with `metadata.kind` "skill", the approval
//! that binds one version of each, and [`index`], what every chat prompt of a
//! bot says of them. `ai::tools::skill` has the rules.

use serde_json::{Value, json};
use sqlx::{PgExecutor, Postgres, Transaction};

use crate::Fault;
use crate::auth::lock_devices;
use crate::db::PgPool;
pub use crate::{audience, overridden, skill, skills};

/// Most characters of a skill title, as of any document title.
pub const MAX_TITLE_CHARS: usize = 180;
/// Most bytes of a skill summary.
pub const MAX_SUMMARY_BYTES: usize = 512;
/// Most bytes of a skill body, so the approval text shows it whole within
/// [`croffle_proto::MAX_CHAT_TEXT_BYTES`].
pub const MAX_CONTENT_BYTES: usize = 8 * 1024;
/// Most skills in [`index`].
pub const MAX_INDEXED: i64 = 32;
/// Most bytes of [`index`].
pub const MAX_INDEX_BYTES: usize = 8 * 1024;

/// SQL condition that document `d` is a skill: marked as one and neither
/// SOUL nor MEMORY.
#[macro_export]
macro_rules! skill {
    () => {
        "d.metadata @> '{\"kind\":\"skill\"}'::jsonb AND d.status <> 'archived' AND NOT EXISTS (\
         SELECT 1 FROM croffle.bot_contexts x WHERE x.bot_id = d.bot_id \
         AND d.id IN (x.soul_document_id, x.memory_document_id))"
    };
}

/// SQL condition that `$bot` uses an enabled skill of its own instead of the
/// shared skill `d` of the same name.
#[macro_export]
macro_rules! overridden {
    ($bot:literal) => {
        concat!(
            "((d.shared OR d.skill_bot_ids IS NOT NULL) AND EXISTS (SELECT 1 FROM croffle.documents o \
             JOIN croffle.skill_activations oa ON oa.bot_id = o.bot_id \
             AND oa.document_id = o.id AND oa.version = o.version \
             WHERE o.bot_id = ",
            $bot,
            " AND NOT o.shared AND o.skill_bot_ids IS NULL AND o.status <> 'archived' \
             AND o.metadata @> '{\"kind\":\"skill\"}'::jsonb AND lower(o.title) = lower(d.title)))"
        )
    };
}

/// The [`Skill`]s `d` that bot `$1` reaches, with `$content` and `$updated`
/// for what a list leaves out.
#[macro_export]
macro_rules! skills {
    ($content:literal, $updated:literal) => {
        concat!(
            "SELECT d.id, d.bot_id AS bot, (d.shared OR d.skill_bot_ids IS NOT NULL) AS shared, d.skill_bot_ids, ",
            $crate::overridden!("$1"),
            " AS overridden, d.version, d.title, d.summary, ",
            $content,
            " AS content, a.version AS approved, ",
            $updated,
            " AS updated_at FROM croffle.documents d \
             LEFT JOIN croffle.skill_activations a \
             ON a.bot_id = d.bot_id AND a.document_id = d.id \
             WHERE croffle.document_reachable(d, $1) AND ",
            $crate::skill!()
        )
    };
}

/// Skill `$2`, whole, as bot `$1` reaches it.
#[macro_export]
macro_rules! one_skill {
    () => {
        concat!(
            $crate::skills!(
                "d.content",
                "to_char(d.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
            ),
            " AND d.id = $2"
        )
    };
}

/// Skills API/profile answers describe the actual audience. The API boolean
/// is true for selected too; its stored boolean is false so old engines fail closed.
#[macro_export]
macro_rules! audience {
    ($d:literal) => {
        concat!(
            "'visibility', CASE WHEN ",
            $d,
            ".skill_bot_ids IS NOT NULL THEN 'selected' WHEN ",
            $d,
            ".shared THEN 'all' ELSE 'owner' END, 'bot_ids', ",
            $d,
            ".skill_bot_ids"
        )
    };
}

/// A skill that a bot reaches, as stored now.
#[derive(sqlx::FromRow)]
pub struct Skill {
    pub id: i64,
    /// The bot it belongs to; of a shared one, the bot it came from.
    pub bot: i64,
    pub shared: bool,
    /// A closed recipient set; NULL on a shared skill means all future bots too.
    pub skill_bot_ids: Option<Vec<i64>>,
    /// Whether the asking bot uses a skill of its own instead.
    pub overridden: bool,
    pub version: i64,
    pub title: String,
    pub summary: String,
    pub content: String,
    /// The version bound by the latest approval, if any.
    pub approved: Option<i64>,
    pub updated_at: String,
}

impl Skill {
    pub fn enabled(&self) -> bool {
        self.approved == Some(self.version)
    }

    pub fn at(self, version: i64) -> Result<Self, Fault> {
        if self.version == version {
            Ok(self)
        } else {
            Err(Fault::Conflict)
        }
    }

    /// The Skill answer, without content.
    pub fn view(&self) -> Value {
        let mut view = json!({
            "id": self.id,
            "version": self.version,
            "title": self.title,
            "summary": self.summary,
            "enabled": self.enabled(),
            "approved_version": self.approved,
            "visibility": if !self.shared { "owner" } else if self.skill_bot_ids.is_some() {
                "selected"
            } else { "all" },
            "bot_ids": self.skill_bot_ids,
        });
        for (name, holds) in [("shared", self.shared), ("overridden", self.overridden)] {
            if holds {
                view[name] = true.into();
            }
        }
        view
    }
}

/// A disabled skill drafted in a chat or saved from a Dream idea.
pub fn draft(name: &str, description: &str, body: &str) -> Result<Value, Fault> {
    draft_with_limit(name, description, body, MAX_CONTENT_BYTES)
}

/// A skill selected in a bot import, kept whole. [`activate_new`] refuses
/// one whose complete text does not fit the approval.
pub fn imported_draft(name: &str, description: &str, body: &str) -> Result<Value, Fault> {
    draft_with_limit(name, description, body, super::MAX_CONTENT_BYTES)
}

pub fn draft_with_limit(
    name: &str,
    description: &str,
    body: &str,
    max_bytes: usize,
) -> Result<Value, Fault> {
    let title = title(name)?;
    summary(description)?;
    bounded(body, max_bytes)?;
    Ok(json!({
        "op": "create",
        "title": title,
        "summary": description,
        "content": body,
        "metadata": {"kind": "skill"},
    }))
}

/// Whether the approval of `skill` can show it whole: `Limited` for a too
/// long summary or body, `Invalid` for a blank one.
pub fn enableable(skill: &Skill) -> Result<(), Fault> {
    if skill.summary.len() > MAX_SUMMARY_BYTES || skill.content.len() > MAX_CONTENT_BYTES {
        return Err(Fault::Limited);
    }
    if skill.summary.trim().is_empty() || skill.content.trim().is_empty() {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// Why [`activate_new`] enables a skill that no `/skill enable` asked for.
#[derive(Clone, Copy)]
pub enum Origin {
    /// Skill learning wrote it. Nobody has seen its text.
    Learned,
    /// The user selected it in the review of a bot import.
    Imported,
}

/// Enables exactly `version` of skill `id`, which the caller wrote for `bot`
/// in this `tx`, whatever the bot's approval policy: stores a decided
/// approval of its exact text, in `session` without an AI turn, and binds
/// it. Its columns can name only `device`, for which the engine acts, so its
/// text says who decided ([`record_text`]). The caller has authorized the
/// write in `tx` and commits; on a fault it rolls back or keeps the skill
/// disabled. `Unauthorized` once `device` is no longer active, `Conflict` for
/// another version, `Limited` or `Invalid` for a skill `enable` refuses too.
/// None of these has written anything or spoils `tx`.
pub async fn activate_new(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    session: i64,
    device: i64,
    (id, version): (i64, i64),
    origin: Origin,
) -> Result<(), Fault> {
    lock_devices(tx, &[device]).await?;
    let skill = lock_skill(tx, bot, id, version).await?;
    enableable(&skill)?;
    let text = record_text(&skill, origin);
    let approval = crate::approvals::preapproved(tx, session, device, None, &text).await?;
    bind(tx, (skill.bot, id, version), Some(approval), device).await
}

/// Makes `approval`, decided by `decider`, the binding of the skill `id` of
/// `bot` at `version`; without one, `decider` enabled it itself. The caller
/// holds the locks on both.
pub async fn bind(
    tx: &mut Transaction<'_, Postgres>,
    (bot, id, version): (i64, i64, i64),
    approval: Option<i64>,
    decider: i64,
) -> Result<(), Fault> {
    // Older engines approve selected storage as owner-only. The database
    // refuses their binding; this transaction has checked the actual scope.
    sqlx::query("SELECT set_config('croffle.skill_scope_aware', 'on', true)")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO croffle.skill_activations \
         (bot_id, document_id, version, approval_id, approved_by) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (workspace_id, bot_id, document_id) DO UPDATE SET version = EXCLUDED.version, \
         approval_id = EXCLUDED.approval_id, approved_by = EXCLUDED.approved_by, \
         created_at = now()",
    )
    .bind(bot)
    .bind(id)
    .bind(version)
    .bind(approval)
    .bind(decider)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Keeps skill `id` that `bot` reaches at version `expected` until `tx` ends.
/// The caller has locked the devices, which come first. `Invalid` for no
/// skill, `Conflict` for another version.
pub async fn lock_skill(
    tx: &mut Transaction<'_, Postgres>,
    bot: i64,
    id: i64,
    expected: i64,
) -> Result<Skill, Fault> {
    let skill: Skill = sqlx::query_as(concat!(crate::one_skill!(), " FOR NO KEY UPDATE OF d"))
        .bind(bot)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Fault::Invalid)?;
    skill.at(expected)
}

/// What the stored approval of a skill enabled by [`activate_new`] says.
pub fn record_text(skill: &Skill, origin: Origin) -> String {
    let (action, decision) = match origin {
        Origin::Learned => (
            "Skill learning enabled",
            "This was automatic, by the bot's learning settings: no user has reviewed or \
             approved this text.",
        ),
        Origin::Imported => (
            "Bot import enabled",
            "The user selected this exact text in the import and confirmed the selection.",
        ),
    };
    let Skill { id, version, .. } = skill;
    with_text(
        skill,
        &format!("{action} skill {id} version {version} of this bot. {decision}"),
    )
}

/// `head`, then the exact title, summary, and body of `skill`, each
/// multi-line field preceded by its byte length so no field can fake the next
/// one.
pub fn with_text(skill: &Skill, head: &str) -> String {
    format!(
        "{head}\n\
         title: {title}\n\
         summary ({summary_bytes} bytes):\n{summary}\n\
         body ({content_bytes} bytes):\n{content}",
        title = skill.title,
        summary_bytes = skill.summary.len(),
        summary = skill.summary,
        content_bytes = skill.content.len(),
        content = skill.content,
    )
}

/// Skill `id` that `bot` reaches, as `db` sees it; `Invalid` when there is no
/// such skill.
pub async fn stored(db: impl PgExecutor<'_>, bot: i64, id: i64) -> Result<Skill, Fault> {
    sqlx::query_as(crate::one_skill!())
        .bind(bot)
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Fault::Invalid)
}

/// The active skills of `bot` for its chat prompts: an empty string when
/// there are none, else one line of compact JSON, an array of `{name,
/// summary}` for each of the built-in `guides` of its managed channels, then `{id,
/// version, title, summary}` of the bot's own skills ordered by id and of the
/// shared ones it uses, ordered by id too, with every `<` written as
/// `\u003c` so no text can close or fake an enclosing block. At most
/// [`MAX_INDEXED`] skills and [`MAX_INDEX_BYTES`]; the skills after the
/// first that does not fit are left out.
pub async fn index(pool: &PgPool, bot: i64, guides: Vec<Value>) -> Result<String, Fault> {
    let rows: Vec<(i64, i64, String, String)> = sqlx::query_as(concat!(
        "SELECT d.id, d.version, d.title, d.summary \
         FROM croffle.skill_activations a \
         JOIN croffle.documents d \
         ON d.bot_id = a.bot_id AND d.id = a.document_id AND d.version = a.version \
         WHERE croffle.document_reachable(d, $1) AND ",
        skill!(),
        " AND NOT ",
        overridden!("$1"),
        " ORDER BY (d.shared OR d.skill_bot_ids IS NOT NULL), d.id LIMIT $2"
    ))
    .bind(bot)
    .bind(MAX_INDEXED)
    .fetch_all(pool)
    .await?;
    Ok(render(guides, rows))
}

/// The [`index`] text of the built-in `guides` and `skills`.
pub fn render(guides: Vec<Value>, skills: Vec<(i64, i64, String, String)>) -> String {
    let mut text = String::new();
    let skills = skills.into_iter().map(|(id, version, title, summary)| {
        json!({"id": id, "version": version, "title": title, "summary": summary})
    });
    for entry in guides.into_iter().chain(skills) {
        let entry = entry.to_string().replace('<', "\\u003c");
        // An opening bracket or comma before, a closing bracket after.
        if text.len() + entry.len() + 2 > MAX_INDEX_BYTES {
            break;
        }
        text.push(if text.is_empty() { '[' } else { ',' });
        text.push_str(&entry);
    }
    if !text.is_empty() {
        text.push(']');
    }
    text
}

/// A trimmed one-line title of 1 to [`MAX_TITLE_CHARS`] characters.
pub fn title(value: &str) -> Result<&str, Fault> {
    let value = value.trim();
    let chars = value.chars().count();
    if chars == 0 || chars > MAX_TITLE_CHARS || value.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    Ok(value)
}

pub fn summary(value: &str) -> Result<(), Fault> {
    bounded(value, MAX_SUMMARY_BYTES)
}

pub fn content(value: &str) -> Result<(), Fault> {
    bounded(value, MAX_CONTENT_BYTES)
}

/// Text that is not blank, holds no NUL, and has at most `max` bytes.
pub fn bounded(value: &str, max: usize) -> Result<(), Fault> {
    if value.trim().is_empty() || value.len() > max || value.contains('\0') {
        return Err(Fault::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Auth;
    use crate::testing::Database;

    /// The audit row of a learned skill names the real chat and device but
    /// no turn; a stale version or a revoked device enables nothing and
    /// leaves the transaction usable.
    #[tokio::test]
    async fn a_new_skill_is_enabled_without_a_turn() {
        let db = Database::create().await;
        let device = db.pair().await;
        let bot: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(&db.pool)
        .await
        .expect("add a bot");
        let session: i64 =
            sqlx::query_scalar("INSERT INTO croffle.sessions (bot_id) VALUES ($1) RETURNING id")
                .bind(bot)
                .fetch_one(&db.pool)
                .await
                .expect("add its chat");
        let mut tx = db.pool.begin().await.expect("begin");
        let mut ids = Vec::new();
        for title in ["Deploy", "Review"] {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.documents (bot_id, title, summary, metadata, content) \
                 VALUES ($1, $2, 'When asked', '{\"kind\":\"skill\",\"learned\":true}', '1. Test') \
                 RETURNING id",
            )
            .bind(bot)
            .bind(title)
            .fetch_one(&mut *tx)
            .await
            .expect("a draft");
            ids.push(id);
        }
        let learned = Origin::Learned;
        let stale = activate_new(&mut tx, bot, session, device, (ids[0], 2), learned).await;
        assert_eq!(stale, Err(Fault::Conflict));
        let enabled = activate_new(&mut tx, bot, session, device, (ids[0], 1), learned).await;
        assert_eq!(enabled, Ok(()));
        tx.commit().await.expect("commit");

        let rows: Vec<(i64, i64, i64, Option<i64>, String)> = sqlx::query_as(
            "SELECT s.document_id, s.approved_by, a.session_id, a.ai_turn, a.action \
             FROM croffle.skill_activations s \
             JOIN croffle.approvals a ON a.id = s.approval_id AND a.state = 'approved' \
                 AND a.requested_by = s.approved_by AND a.decided_by = s.approved_by",
        )
        .fetch_all(&db.pool)
        .await
        .expect("the binding");
        let draft = stored(&db.pool, bot, ids[0]).await.expect("the skill");
        assert!(draft.enabled());
        let text = record_text(&draft, learned);
        assert_eq!(rows, [(ids[0], device, session, None, text)]);

        Auth::new(db.pool.clone())
            .revoke(device)
            .await
            .expect("revoke");
        let mut tx = db.pool.begin().await.expect("begin");
        let revoked = activate_new(&mut tx, bot, session, device, (ids[1], 1), learned).await;
        assert_eq!(revoked, Err(Fault::Unauthorized));
        tx.commit().await.expect("commit");
        let left = stored(&db.pool, bot, ids[1]).await.expect("the draft");
        assert!(!left.enabled());
        db.drop().await;
    }

    /// The index lists the bot's own skills first, and an own one of the same
    /// name instead of the shared one, for that bot alone.
    #[tokio::test]
    async fn the_index_of_every_bot_has_the_shared_skills_it_uses() {
        let db = Database::create().await;
        let device = db.pair().await;
        let mut bots = Vec::new();
        for name in ["First", "Second"] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("add a bot");
            bots.push(bot);
        }
        let mut ids = Vec::new();
        for (bot, title, shared) in [
            (bots[0], "Deploy", true),
            (bots[0], "Review", true),
            (bots[1], "deploy", false),
        ] {
            let id: i64 = sqlx::query_scalar(
                "WITH d AS (INSERT INTO croffle.documents \
                 (bot_id, title, summary, metadata, content, shared) \
                 VALUES ($1, $2, 's', '{\"kind\":\"skill\"}', 'c', $3) RETURNING bot_id, id), \
                 a AS (INSERT INTO croffle.skill_activations \
                 (bot_id, document_id, version, approved_by) SELECT bot_id, id, 1, $4 FROM d) \
                 SELECT id FROM d",
            )
            .bind(bot)
            .bind(title)
            .bind(shared)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("an enabled skill");
            ids.push(id);
        }
        let listed = async |bot: i64| {
            let text = index(&db.pool, bot, Vec::new()).await.expect("the index");
            let entries: Vec<Value> = serde_json::from_str(&text).expect("JSON index");
            entries
                .iter()
                .filter_map(|entry| entry["id"].as_i64())
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(bots[0]).await, [ids[0], ids[1]]);
        assert_eq!(listed(bots[1]).await, [ids[2], ids[1]]);
        // An own one that is not enabled hides nothing.
        sqlx::query("UPDATE croffle.documents SET version = 2 WHERE id = $1")
            .bind(ids[2])
            .execute(&db.pool)
            .await
            .expect("change it");
        assert_eq!(listed(bots[1]).await, [ids[0], ids[1]]);
        db.drop().await;
    }

    #[tokio::test]
    async fn selected_skill_visibility_filters_the_prompt_index_and_keeps_owner_access() {
        let db = Database::create().await;
        let device = db.pair().await;
        let mut bots = Vec::new();
        for name in ["Owner", "Chosen", "Future"] {
            let bot: i64 = sqlx::query_scalar(
                "INSERT INTO croffle.bots (name, created_by) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(device)
            .fetch_one(&db.pool)
            .await
            .expect("bot");
            bots.push(bot);
        }
        let id: i64 = sqlx::query_scalar(
            "WITH d AS (INSERT INTO croffle.documents \
             (bot_id, title, summary, content, metadata, skill_bot_ids) \
             SELECT $1, 'Selected', 's', 'c', '{\"kind\":\"skill\"}', $2 \
             WHERE set_config('croffle.skill_scope_aware', 'on', true) = 'on' RETURNING id, bot_id), \
             a AS (INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
             SELECT bot_id, id, 1, $3 FROM d) SELECT id FROM d")
            .bind(bots[0]).bind(vec![bots[1]]).bind(device)
            .fetch_one(&db.pool).await.expect("enabled selected");
        for bot in &bots[..2] {
            let text = index(&db.pool, *bot, Vec::new()).await.expect("index");
            let entries: Value = serde_json::from_str(&text).expect("entries");
            assert_eq!(entries[0]["id"], id);
        }
        assert_eq!(
            index(&db.pool, bots[2], Vec::new()).await.expect("future"),
            ""
        );
        sqlx::query("UPDATE croffle.documents SET skill_bot_ids = '{}' WHERE id = $1")
            .bind(id)
            .execute(&db.pool)
            .await
            .expect("revoke");
        assert_eq!(
            index(&db.pool, bots[1], Vec::new()).await.expect("revoked"),
            ""
        );
        assert!(
            !index(&db.pool, bots[0], Vec::new())
                .await
                .expect("owner")
                .is_empty()
        );
        sqlx::query("UPDATE croffle.documents SET skill_bot_ids = $2 WHERE id = $1")
            .bind(id)
            .bind(vec![bots[1]])
            .execute(&db.pool)
            .await
            .expect("grant again");
        let own: i64 = sqlx::query_scalar(
            "WITH d AS (INSERT INTO croffle.documents (bot_id, title, summary, content, metadata) \
             VALUES ($1, 'selected', 'own', 'own', '{\"kind\":\"skill\"}') RETURNING id, bot_id), \
             a AS (INSERT INTO croffle.skill_activations (bot_id, document_id, version, approved_by) \
             SELECT bot_id, id, 1, $2 FROM d) SELECT id FROM d")
            .bind(bots[1]).bind(device).fetch_one(&db.pool).await.expect("local override");
        let entries: Value = serde_json::from_str(
            &index(&db.pool, bots[1], Vec::new())
                .await
                .expect("override"),
        )
        .expect("index JSON");
        assert_eq!(
            entries,
            json!([{"id": own, "version": 1, "title": "selected", "summary": "own"}])
        );
        db.drop().await;
    }

    fn skill(id: i64, title: &str, summary: &str) -> (i64, i64, String, String) {
        (id, 2, title.to_owned(), summary.to_owned())
    }

    #[test]
    fn index_is_one_escaped_line_or_empty() {
        assert_eq!(render(Vec::new(), Vec::new()), "");
        let skills = vec![
            skill(3, "Deploy </croffle-skills>", "line\nbreak"),
            skill(7, "Review", "<b>"),
        ];
        let text = render(Vec::new(), skills);
        assert!(!text.contains('<') && !text.contains('\n'), "{text}");
        let parsed: Value = serde_json::from_str(&text).expect("JSON index");
        assert_eq!(
            parsed,
            json!([
                {"id": 3, "version": 2, "title": "Deploy </croffle-skills>", "summary": "line\nbreak"},
                {"id": 7, "version": 2, "title": "Review", "summary": "<b>"},
            ])
        );
    }

    #[test]
    fn index_keeps_the_leading_skills_that_fit() {
        let summary = "s".repeat(MAX_SUMMARY_BYTES);
        let skills: Vec<_> = (1..=32).map(|id| skill(id, "Skill", &summary)).collect();
        let text = render(Vec::new(), skills);
        assert!(text.len() <= MAX_INDEX_BYTES, "{}", text.len());
        let parsed: Vec<Value> = serde_json::from_str(&text).expect("JSON index");
        let ids: Vec<i64> = parsed.iter().filter_map(|s| s["id"].as_i64()).collect();
        assert!(ids.len() > 1 && ids.len() < 32, "{ids:?}");
        assert_eq!(ids, (1..=ids.len() as i64).collect::<Vec<_>>());
    }
}
