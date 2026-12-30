//! Conservative first-message filing, not a small invocation of Organize.
//! Runs under the tree lock in the title transaction. Only the new chat can
//! move; no sorting, undo record, message sampling, or additional model call.

use sqlx::{Postgres, Transaction};

use super::{CATCH_ALLS, PLACEHOLDERS};
use crate::chat::tree;
use crate::{Fault, keywords};

/// Bounded title-only evidence; never inspect another chat's messages.
const READ_CHATS: i64 = 64;
const MEMBER_TITLES: i32 = 5;

#[derive(sqlx::FromRow)]
struct Folder {
    ids: Vec<i64>,
    titles: Vec<String>,
    members: Vec<String>,
}

const FOLDERS: &str = "\
    WITH RECURSIVE visible(id, ids, titles) AS ( \
        SELECT id, ARRAY[id], ARRAY[title] FROM croffle.chat_folders \
        WHERE parent_id IS NULL AND NOT archived \
        UNION ALL \
        SELECT f.id, v.ids || f.id, v.titles || f.title FROM croffle.chat_folders f \
        JOIN visible v ON f.parent_id = v.id \
        WHERE NOT f.archived AND cardinality(v.ids) < 8 \
    ) SELECT v.ids, v.titles, ARRAY( \
        SELECT s.title FROM croffle.sessions s WHERE s.folder_id = v.id \
            AND NOT s.archived AND NOT s.hidden AND NOT s.pinned \
            AND NOT s.connected_app AND NOT s.channel_only \
            AND lower(s.title) <> ALL ($1) ORDER BY s.id DESC LIMIT $2 \
    ) AS members FROM visible v ORDER BY v.id";

/// The caller holds the tree lock and session row. Keep any placement,
/// including root moves and order changes committed while the helper ran.
pub(in crate::chat) async fn file(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    title: &str,
) -> Result<(), Fault> {
    let eligible: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM croffle.sessions s WHERE s.id = $1 \
            AND s.auto_title AND NOT s.is_primary AND NOT s.connected_app \
            AND s.folder_id IS NULL AND NOT s.placed_by_hand \
            AND NOT s.pinned AND NOT s.archived AND NOT s.hidden AND NOT s.channel_only \
            AND NOT EXISTS (SELECT 1 FROM croffle.chat_order o WHERE o.chat_id = s.id))",
    )
    .bind(session)
    .fetch_one(&mut **tx)
    .await?;
    let subject = terms(title);
    if !eligible || subject.is_empty() {
        return Ok(());
    }
    let folders: Vec<Folder> = sqlx::query_as(FOLDERS)
        .bind(PLACEHOLDERS)
        .bind(MEMBER_TITLES)
        .fetch_all(&mut **tx)
        .await?;
    let matching: Vec<&Folder> = folders
        .iter()
        .filter(|folder| fits(&subject, folder))
        .collect();
    let folder = if matching.is_empty() {
        recurring(tx, session, &subject).await?
    } else {
        // Prefer a matching descendant, never guess between sibling paths.
        matching
            .iter()
            .find(|candidate| {
                matching
                    .iter()
                    .all(|other| candidate.ids.starts_with(&other.ids))
            })
            .and_then(|folder| folder.ids.last().copied())
    };
    if let Some(folder) = folder {
        sqlx::query("UPDATE croffle.sessions SET folder_id = $2 WHERE id = $1")
            .bind(session)
            .bind(folder)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

fn terms(title: &str) -> Vec<String> {
    if tree::checked(title).is_err() || title.starts_with(['/', '@']) {
        return Vec::new();
    }
    keywords::terms(title)
        .into_iter()
        .filter(|term| {
            !CATCH_ALLS.contains(&term.as_str())
                && term.chars().all(char::is_alphabetic)
                && term.chars().count() >= if term.is_ascii() { 3 } else { 2 }
        })
        .collect()
}

fn fits(subject: &[String], folder: &Folder) -> bool {
    if folder
        .titles
        .iter()
        .any(|title| tree::checked(title).is_err())
    {
        return false;
    }
    let leaf = terms(folder.titles.last().expect("a folder path"));
    if CATCH_ALLS.contains(
        &folder
            .titles
            .last()
            .expect("a folder path")
            .to_lowercase()
            .as_str(),
    ) {
        return false;
    }
    (!leaf.is_empty() && leaf.iter().all(|term| subject.contains(term)))
        || folder.members.iter().any(|title| {
            terms(title)
                .iter()
                .filter(|term| subject.contains(term))
                .take(2)
                .count()
                == 2
        })
}

/// A new root needs the same telling word in this title and two recent,
/// eligible saved titles. Those chats stay exactly where they were.
async fn recurring(
    tx: &mut Transaction<'_, Postgres>,
    session: i64,
    subject: &[String],
) -> Result<Option<i64>, Fault> {
    let titles: Vec<String> = sqlx::query_scalar(
        "SELECT s.title FROM croffle.sessions s WHERE s.id <> $1 \
            AND s.folder_id IS NULL AND NOT s.is_primary AND NOT s.auto_title \
            AND NOT s.placed_by_hand AND NOT s.pinned AND NOT s.archived AND NOT s.hidden \
            AND NOT s.channel_only AND NOT s.connected_app AND lower(s.title) <> ALL ($2) \
        ORDER BY s.id DESC LIMIT $3",
    )
    .bind(session)
    .bind(PLACEHOLDERS)
    .bind(READ_CHATS)
    .fetch_all(&mut **tx)
    .await?;
    let evidence: Vec<Vec<String>> = titles.iter().map(|title| terms(title)).collect();
    let Some(topic) = subject.iter().find(|topic| {
        evidence
            .iter()
            .filter(|words| words.contains(topic))
            .take(2)
            .count()
            == 2
    }) else {
        return Ok(None);
    };
    // Never duplicate even an archived folder; a full folder list must not
    // stop an otherwise valid automatic title from being stored.
    let can_create: bool = sqlx::query_scalar(
        "SELECT count(*) < $2 AND NOT coalesce(bool_or(lower(title) = lower($1)), false) \
         FROM croffle.chat_folders",
    )
    .bind(topic)
    .bind(tree::MAX_FOLDERS)
    .fetch_one(&mut **tx)
    .await?;
    if !can_create {
        return Ok(None);
    }
    Ok(Some(tree::create_folder(tx, topic).await?))
}
