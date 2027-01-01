//! An account's Inbox is projected from its activity. Reading an
//! occurrence on any device is permanent for that occurrence only. It is
//! never a decision on a question, approval, or request. What the engine
//! writes itself is in the language of the asking device; IDs and what counts
//! as new do not depend on it.

macro_rules! cutoff {
    () => {
        "floor(extract(epoch FROM now() - interval '168 hours') * 1000)::bigint"
    };
}

mod chats;
mod social;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::future::{BoxFuture, Shared, WeakShared};
use futures_util::{FutureExt as _, TryStreamExt as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::notifications::Language;
use crate::people::log;
use crate::{Fault, api};

/// Space for 100 occurrence IDs of up to 128 ASCII bytes each.
pub(crate) const MAX_BYTES: usize = 16 * 1024;

type Load = BoxFuture<'static, Result<Bytes, Fault>>;

/// The feeds being read for this account, by what their entity tag hashes.
/// Only their readers keep them: the last one to leave ends the work, and no
/// feed or fault is left for a later request.
#[derive(Clone, Default)]
pub(crate) struct Loads(Arc<Mutex<HashMap<[u8; 32], WeakShared<Load>>>>);

impl Loads {
    /// Joins the running read of `digest`, or starts `read`.
    fn join(
        &self,
        digest: [u8; 32],
        read: impl Future<Output = Result<Bytes, Fault>> + Send + 'static,
    ) -> Shared<Load> {
        let mut loads = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(load) = loads.get(&digest).and_then(WeakShared::upgrade)
            && load.peek().is_none()
        {
            return load;
        }
        loads.retain(|_, load| load.upgrade().is_some());
        let load = read.boxed().shared();
        loads.extend(load.downgrade().map(|weak| (digest, weak)));
        load
    }
}

#[derive(Serialize)]
pub(crate) struct Item {
    pub(crate) id: String,
    pub(crate) kind: &'static str,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) at: i64,
    pub(crate) count: i64,
    pub(crate) read: bool,
    pub(crate) pending: bool,
    pub(crate) session: Option<String>,
    pub(crate) cursor: Option<String>,
    pub(crate) room: Option<String>,
    pub(crate) target: Option<String>,
    // Only for the feed. Notifications also read items, but these fields
    // are out of their reach: no alert may name or quote them.
    sender: Option<Sender>,
    chat: Option<String>,
    unread: i64,
    action: Option<String>,
    /// It is about a post in the log, whose own cursor alerts.
    #[serde(skip)]
    pub(crate) logged: bool,
}

#[derive(Serialize)]
struct Sender {
    kind: &'static str,
    id: Option<String>,
    name: String,
}

#[derive(Serialize)]
struct Feed {
    items: Vec<Item>,
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match snapshot(&state, &headers).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

// Sample every validator before projecting the items. A change racing the
// projection will thus invalidate the next poll, even across engines. The
// source stamps include time-based transitions without new events.
// Requests that sampled the same validators share one read, so devices that
// ask together or again before it ends do not multiply its work.
async fn snapshot(state: &AppState, headers: &HeaderMap) -> Result<Response, Fault> {
    let device = api::device(state, headers).await?;
    let language = Language::of(&state.pool, device).await?;
    let in_log = log::in_log(state.accounts.control()).await?;
    let (stamp, cutoff) = stamp(state, false, in_log).await?;
    let digest: [u8; 32] = stamp
        .chain_update(chats::stamp(state).await?)
        .chain_update([language as u8])
        .finalize()
        .into();
    let tag = HeaderValue::from_str(&format!("W/\"{}\"", hex::encode(digest)))
        .map_err(|_| Fault::Unavailable)?;
    let mut response = if headers.get(header::IF_NONE_MATCH) == Some(&tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let reader = state.clone();
        let feed = state.inbox_loads.join(digest, async move {
            let mut items = items(&reader, language, in_log).await?;
            apply_reads(&reader, &mut items).await?;
            // The failure source cannot know about an explicit resolution.
            items.retain(|item| item.pending || item.at >= cutoff);
            serde_json::to_vec(&Feed { items })
                .map(Bytes::from)
                .map_err(|_| Fault::Unavailable)
        });
        http::json(StatusCode::OK, feed.await?)
    };
    response.headers_mut().insert(header::ETAG, tag);
    Ok(response)
}

// An opted-in dispatch is visible before the browser answers. Its position is
// immutable, so a later outcome changes nothing here. Include the whole
// bounded set so both pruning and expiry invalidate the snapshot.
// A turn that answers a friend is no activity of the owner: of its hidden
// chat only what a device decides or answers counts.
// Taking messages back can remove a failure without adding one, so the extra
// stamp also has the newest event that did so.
// `in_log`, whether rooms are read from the log, is read once for the stamp and
// the items, so that both are of the same Inbox when it changes in between.
async fn stamp(state: &AppState, extra: bool, in_log: bool) -> Result<(Sha256, i64), Fault> {
    let (revision, head, cutoff, dispatches, security): (i64, i64, i64, Vec<u8>, String) =
        sqlx::query_as(concat!(
        "SELECT revision, coalesce(CASE WHEN $1 THEN \
             greatest((SELECT cursor FROM croffle.events WHERE kind IN ('assistant', 'ai_failed') \
                  AND session_id <> ALL (ARRAY (SELECT session_id FROM croffle.people_sessions)) \
              ORDER BY cursor DESC LIMIT 1), \
              (SELECT max(hidden_by) FROM croffle.event_records WHERE hidden_by <> 0)) \
             ELSE (SELECT cursor FROM croffle.events \
              WHERE kind IN ('approval_requested', 'approval_approved', 'approval_denied', \
                             'ask_requested', 'ask_resolved') \
                  OR session_id <> ALL (ARRAY (SELECT session_id FROM croffle.people_sessions)) \
              ORDER BY cursor DESC LIMIT 1) END, 0), ",
        cutoff!(),
        ", coalesce((SELECT sha256(string_agg(int8send(position), ''::bytea ORDER BY position)) \
              FROM croffle.vault_activity v JOIN croffle.settings s \
                  ON s.key = 'notifications.security' AND s.value = 'true' \
              WHERE notice_at >= now() - interval '168 hours' \
              AND (NOT $1 OR (outcome = 'read' AND notice_at >= s.updated_at))), ''::bytea), \
         coalesce((SELECT value::text || updated_at::text FROM croffle.settings \
             WHERE key = 'notifications.security'), '') \
         FROM croffle.inbox_version"
    ))
    .bind(extra)
    .fetch_one(&state.pool)
    .await?;
    let digest = Sha256::new()
        .chain_update(state.accounts.id().await?)
        .chain_update(revision.to_be_bytes())
        .chain_update(head.to_be_bytes())
        .chain_update(dispatches)
        .chain_update(security)
        .chain_update(social::stamp(state, in_log).await?);
    Ok((digest, cutoff))
}

/// The notification worker watches the sources without regular event-based
/// delivery. Only a failure or a successful retry can change that chat set;
/// streaming and tool events must not keep rebuilding it. Sent Vault values
/// never alert; only reads made during the current opt-in can alert.
pub(crate) async fn extra_stamp(state: &AppState, in_log: bool) -> Result<[u8; 32], Fault> {
    let (stamp, _) = stamp(state, true, in_log).await?;
    Ok(stamp.finalize().into())
}

/// Its callers use no text of these items, so the language does not matter.
pub(crate) async fn extra(state: &AppState, in_log: bool) -> Result<Vec<Item>, Fault> {
    let mut items = chats::failures(state, Language::En).await?;
    items.extend(social::items(state, Language::En, in_log).await?);
    dispatches(state, Language::En, &mut items, true).await?;
    apply_reads(state, &mut items).await?;
    items.retain(|item| item.kind != "failure" || item.pending);
    Ok(items)
}

async fn items(state: &AppState, language: Language, in_log: bool) -> Result<Vec<Item>, Fault> {
    let mut items = chats::items(state, language).await?;
    items.extend(social::items(state, language, in_log).await?);
    dispatches(state, language, &mut items, false).await?;
    Ok(items)
}

async fn dispatches(
    state: &AppState,
    language: Language,
    items: &mut Vec<Item>,
    alerts: bool,
) -> Result<(), Fault> {
    let texts = language.texts();
    // No conversation, bot, site, account or credential identifiers. Only
    // the secure Vault endpoint can supply the details behind these rows.
    let mut rows = sqlx::query_as::<_, (i64, i64, bool, bool, bool)>(
        "SELECT position, coalesce(dispatched_at_ms, floor(extract(epoch FROM notice_at) * 1000)::bigint), \
             automatic, origin = $1, outcome = 'read' \
         FROM croffle.vault_activity v JOIN croffle.settings s \
             ON s.key = 'notifications.security' AND s.value = 'true' \
         WHERE notice_at >= now() - interval '168 hours' \
             AND (NOT $2 OR (outcome = 'read' AND notice_at >= s.updated_at))",
    )
    .bind(crate::vault::DESKTOP)
    .bind(alerts)
    .fetch(&state.pool);
    while let Some((position, at, automatic, desktop, read)) = rows.try_next().await? {
        let [title, body] = if read {
            texts.vault_read
        } else {
            match (desktop, automatic) {
                (true, _) => texts.vault_desktop,
                (false, true) => texts.vault_automatic,
                (false, false) => texts.vault_form,
            }
        };
        items.push(Item {
            id: format!("vault:{position}"),
            kind: "vault",
            title: title.into(),
            body: body.into(),
            at,
            count: 1,
            read: false,
            pending: false,
            session: None,
            cursor: None,
            room: None,
            target: None,
            sender: None,
            chat: None,
            unread: 1,
            action: None,
            logged: false,
        });
    }
    Ok(())
}

async fn apply_reads(state: &AppState, items: &mut [Item]) -> Result<(), Fault> {
    if items.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = items.iter().map(|item| item.id.as_str()).collect();
    // Match flags in the same order without bringing the IDs back over the wire.
    let reads: Vec<Option<bool>> = sqlx::query_scalar(
        "SELECT r.resolved FROM unnest($1::text[]) WITH ORDINALITY AS i(id, position) \
         LEFT JOIN croffle.inbox_reads r USING (id) ORDER BY i.position",
    )
    .bind(ids)
    .fetch_all(&state.pool)
    .await?;
    for (item, read) in items.iter_mut().zip(reads) {
        if let Some(resolved) = read {
            item.read = true;
            item.unread = 0;
            item.pending &= !resolved;
        }
    }
    items.sort_unstable_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Change {
    Read(Vec<String>),
    Resolve(String),
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change = match api::read_json_within(request, MAX_BYTES).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    match record(&state, device, change).await {
        Ok(()) => http::json(StatusCode::OK, r#"{"ok":true}"#),
        Err(fault) => http::fault(fault),
    }
}

/// Resolves the failure of the last run (`last_turn`) of the schedule
/// `schedule`, as its next run starts, when that run had a chat of its own:
/// no later reply in that chat would clear it, so every failed run would stay
/// pending. The caller appends events in `tx`, which invalidates the feed.
pub(crate) async fn supersede(
    tx: &mut Transaction<'_, Postgres>,
    schedule: i64,
) -> Result<(), Fault> {
    sqlx::query(
        "INSERT INTO croffle.inbox_reads (id, resolved) \
         SELECT 'failure:' || e.cursor, true FROM croffle.schedules sc \
         JOIN croffle.events t ON t.cursor = sc.last_turn \
         CROSS JOIN LATERAL ( \
             SELECT o.cursor, o.kind FROM croffle.events o \
             WHERE o.session_id = t.session_id AND o.bot_id = t.bot_id AND o.cursor > t.cursor \
                 AND o.kind IN ('assistant', 'ai_failed', 'ai_cancelled') \
             ORDER BY o.cursor LIMIT 1 \
         ) e \
         WHERE sc.id = $1 AND (sc.new_chat OR t.session_id <> sc.session_id) AND e.kind = 'ai_failed' \
         ON CONFLICT (workspace_id, id) DO UPDATE SET resolved = true",
    )
    .bind(schedule)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn record(state: &AppState, device: i64, change: Change) -> Result<(), Fault> {
    let (ids, resolve) = match &change {
        Change::Read(ids) => (ids.as_slice(), false),
        Change::Resolve(id) if id.starts_with("failure:") => (std::slice::from_ref(id), true),
        Change::Resolve(_) => return Err(Fault::Invalid),
    };
    if !(1..=100).contains(&ids.len())
        || ids.iter().any(|id| {
            !(1..=128).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b':' | b'_' | b'-'))
        })
    {
        return Err(Fault::Invalid);
    }
    // Never persist arbitrary strings or acknowledge a guessed future ID.
    // A superseded occurrence is a successful no-op, not a read of its group.
    let requested: HashSet<_> = ids.iter().map(String::as_str).collect();
    let in_log = log::in_log(state.accounts.control()).await?;
    let current = items(state, Language::En, in_log).await?;
    let visible: Vec<_> = current.iter().map(|item| item.id.as_str()).collect();
    let selected: Vec<_> = visible
        .iter()
        .copied()
        .filter(|id| requested.contains(id))
        .collect();
    if selected.is_empty() {
        return Ok(());
    }
    state.auth.check(device, Kind::Device).await?;
    // Expire superseded reads on writes. Keep even an old acknowledgment
    // while its source can still project it (including resolved failures).
    sqlx::query(
        "WITH marked AS ( \
            INSERT INTO croffle.inbox_reads AS r (id, resolved) \
            SELECT id, $2 FROM unnest($1::text[]) AS ids(id) ORDER BY id \
            ON CONFLICT (workspace_id, id) DO UPDATE SET resolved = true \
                WHERE EXCLUDED.resolved AND NOT r.resolved RETURNING 1 \
         ), retired AS ( \
            DELETE FROM croffle.inbox_reads WHERE read_at < now() - interval '168 hours' \
                AND NOT (id = ANY($3)) RETURNING 1 \
         ) UPDATE croffle.inbox_version SET revision = revision + 1 \
            WHERE EXISTS (SELECT FROM marked) OR EXISTS (SELECT FROM retired)",
    )
    .bind(selected)
    .bind(resolve)
    .bind(visible)
    .execute(&state.pool)
    .await?;
    Ok(())
}
