//! Social activity and unresolved failures have no delivery cursor. Watch
//! their occurrence IDs, not display text, unread flags, or position in the
//! list. The initial snapshot is never delivered.

use std::collections::HashSet;
use std::sync::Arc;

use super::content::Alert;
use super::language::Language;
use super::policy::{self, Category, Topic};
use super::{Due, MAX_PENDING, Service};
use crate::Fault;
use crate::http::AppState;
use crate::inbox::{self, Item};
use crate::people::log;

#[derive(Default)]
pub(super) struct Watch {
    stamp: Option<[u8; 32]>,
    known: HashSet<String>,
    /// The newest failure seen. An older one that shows again, once messages
    /// after it or its own are taken back or restored, is no news.
    failed: i64,
    initialized: bool,
    /// Whether rooms were read from the log.
    in_log: bool,
}

/// Whether an item alerts from here at all: a post in the log has an alert of
/// its own.
fn alerts(item: &Item) -> bool {
    !item.logged
}

/// The position in the log of a failure, `None` for any other item.
fn failure(item: &Item) -> Option<i64> {
    let cursor = item.cursor.as_deref().filter(|_| item.kind == "failure")?;
    cursor.parse().ok()
}

#[derive(sqlx::FromRow)]
struct Destination {
    #[sqlx(flatten)]
    due: Due,
    enabled_at_ms: i64,
}

/// All destinations for an occurrence share its policy key and validator.
/// Never keep or send the name, message, draft, request or failure details.
pub(super) struct Occurrence {
    pub(super) id: String,
    stamp: Option<[u8; 32]>,
    pub(super) topic: Topic,
}

impl Watch {
    pub(super) async fn poll(
        &mut self,
        state: &AppState,
        service: &Service,
    ) -> Result<Vec<(Due, Arc<Occurrence>)>, Fault> {
        let gateway = service
            .gateway
            .as_ref()
            .map(|gateway| gateway.origin.as_str());
        let web = service.web.public_key();
        let subscribed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM croffle.notifications \
             WHERE scope = CASE WHEN web_push THEN $2::text ELSE $1::text END)",
        )
        .bind(gateway)
        .bind(web)
        .fetch_one(&state.pool)
        .await?;
        if !subscribed {
            // No per-account social queries until an opt-in. The first
            // subsequent poll uses each registration's own start time.
            self.known.clear();
            self.stamp = None;
            self.initialized = true;
            return Ok(Vec::new());
        }
        // Read once for the stamp and the items: when it changes in between, the
        // next poll sees that. The Inbox then has other posts, which are not new.
        let in_log = log::in_log(state.accounts.control()).await?;
        let switched = self.in_log != in_log;
        // Sample before the projection, so a concurrent change causes
        // another poll. Never advance past an unsuccessful snapshot.
        let stamp = inbox::extra_stamp(state, in_log).await?;
        if self.stamp == Some(stamp) {
            return Ok(Vec::new());
        }
        let items = inbox::extra(state, in_log).await?;
        let mut deliveries = Vec::new();
        let is_news = |item: &Item| {
            alerts(item)
                && !(switched && item.room.is_some() && item.kind != "request")
                && !self.known.contains(&item.id)
                && failure(item).is_none_or(|cursor| cursor > self.failed)
        };
        if self.initialized && items.iter().any(is_news) {
            let devices: Vec<Destination> = sqlx::query_as(
                "SELECT device_id, web_push, generation, push_only, enabled_at_ms \
                 FROM croffle.notifications \
                 WHERE scope = CASE WHEN web_push THEN $2::text ELSE $1::text END \
                 ORDER BY device_id, web_push LIMIT $3",
            )
            .bind(gateway)
            .bind(web)
            .bind((MAX_PENDING + 1) as i64)
            .fetch_all(&state.pool)
            .await?;
            if !devices.is_empty() {
                for item in &items {
                    if !is_news(item) {
                        continue;
                    }
                    let occurrence = Arc::new(Occurrence {
                        id: item.id.clone(),
                        // A direct review can appear after sampling and be
                        // decided before delivery, restoring the old stamp.
                        stamp: (item.kind != "request").then_some(stamp),
                        topic: topic(item),
                    });
                    for device in &devices {
                        if item.at < device.enabled_at_ms {
                            continue;
                        }
                        deliveries.push((device.due.clone(), Arc::clone(&occurrence)));
                    }
                }
            }
        }
        self.failed = items.iter().filter_map(failure).fold(self.failed, i64::max);
        self.known.clear();
        self.known.extend(items.into_iter().map(|item| item.id));
        self.stamp = Some(stamp);
        self.in_log = in_log;
        self.initialized = true;
        Ok(deliveries)
    }
}

fn topic(item: &Item) -> Topic {
    Topic {
        chat: item
            .room
            .as_ref()
            .map(|room| format!("room:{room}"))
            .or_else(|| {
                item.session
                    .as_ref()
                    .map(|session| format!("chat:{session}"))
            }),
        category: if item.kind == "reply" {
            Category::Replies
        } else {
            Category::Important
        },
        at_ms: item.at,
    }
}

impl Occurrence {
    /// One that was withheld, so any earlier snapshot is out of date.
    pub(super) fn held(id: String, topic: Topic) -> Self {
        Self {
            id,
            stamp: None,
            topic,
        }
    }

    pub(super) async fn eligible(&self, state: &AppState, device: i64) -> Result<bool, Fault> {
        // A request can be decided, or a newer occurrence can supersede
        // this one, during the grace period or between retries.
        let in_log = log::in_log(state.accounts.control()).await?;
        if let Some(stamp) = self.stamp
            && inbox::extra_stamp(state, in_log).await? == stamp
        {
            return policy::allows(&state.pool, device, &self.topic).await;
        }
        current(state, device, &self.id).await
    }
}

pub(super) async fn current(state: &AppState, device: i64, id: &str) -> Result<bool, Fault> {
    let in_log = log::in_log(state.accounts.control()).await?;
    let Some(item) = inbox::extra(state, in_log)
        .await?
        .into_iter()
        .find(|item| item.id == id && alerts(item))
    else {
        return Ok(false);
    };
    policy::allows(&state.pool, device, &topic(&item)).await
}

/// Reuse the gateway's open-only kind. An Inbox target never accepts an
/// inline reply or answer, even when the activity was a direct message.
pub(super) const KIND: &str = "answer_needed";

pub(super) fn alert(binding: String, language: Language) -> Alert {
    Alert {
        kind: KIND,
        session_id: "inbox".into(),
        binding,
        title: "Croffle".into(),
        body: language.texts().open_inbox.into(),
        scheduled: false,
        approval: false,
        question: None,
    }
}
