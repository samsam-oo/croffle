//! Social activity, unresolved failures and Vault dispatches have no delivery
//! cursor. Watch their occurrence IDs, not display text, unread flags, or
//! position in the list. The initial snapshot is never delivered.

use std::collections::HashSet;
use std::sync::Arc;

use super::content::Alert;
use super::policy::{self, Category};
use super::{Due, MAX_PENDING, Service};
use crate::Fault;
use crate::http::AppState;
use crate::inbox::{self, Item};

#[derive(Default)]
pub(super) struct Watch {
    stamp: Option<[u8; 32]>,
    known: HashSet<String>,
    initialized: bool,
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
    chat: Option<String>,
    reply: bool,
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
        // Sample before the projection, so a concurrent change causes
        // another poll. Never advance past an unsuccessful snapshot.
        let stamp = inbox::extra_stamp(state).await?;
        if self.stamp == Some(stamp) {
            return Ok(Vec::new());
        }
        let items = inbox::extra(state).await?;
        let mut deliveries = Vec::new();
        if self.initialized && items.iter().any(|item| !self.known.contains(&item.id)) {
            let devices: Vec<Destination> = sqlx::query_as(
                "SELECT device_id, web_push, generation, enabled_at_ms FROM croffle.notifications \
                 WHERE scope = CASE WHEN web_push THEN $2::text ELSE $1::text END \
                 ORDER BY device_id, web_push LIMIT $3",
            )
            .bind(gateway)
            .bind(web)
            .bind((MAX_PENDING + 1) as i64)
            .fetch_all(&state.pool)
            .await?;
            if !devices.is_empty() {
                'items: for item in &items {
                    if self.known.contains(&item.id) {
                        continue;
                    }
                    let occurrence = Arc::new(Occurrence {
                        id: item.id.clone(),
                        // A direct review can appear after sampling and be
                        // decided before delivery, restoring the old stamp.
                        stamp: (item.kind != "request").then_some(stamp),
                        chat: chat(item),
                        reply: item.kind == "reply",
                    });
                    for device in &devices {
                        if item.at < device.enabled_at_ms {
                            continue;
                        }
                        deliveries.push((device.due.clone(), Arc::clone(&occurrence)));
                        if deliveries.len() > MAX_PENDING {
                            break 'items;
                        }
                    }
                }
            }
        }
        self.known.clear();
        self.known.extend(items.into_iter().map(|item| item.id));
        self.stamp = Some(stamp);
        self.initialized = true;
        Ok(deliveries)
    }
}

fn chat(item: &Item) -> Option<String> {
    item.room
        .as_ref()
        .map(|room| format!("room:{room}"))
        .or_else(|| {
            item.session
                .as_ref()
                .map(|session| format!("chat:{session}"))
        })
}

fn category(reply: bool) -> Category {
    if reply {
        Category::Replies
    } else {
        Category::Important
    }
}

impl Occurrence {
    pub(super) async fn eligible(&self, state: &AppState, device: i64) -> Result<bool, Fault> {
        // A request can be decided, or a newer occurrence can supersede
        // this one, during the grace period or between retries.
        if let Some(stamp) = self.stamp
            && inbox::extra_stamp(state).await? == stamp
        {
            return policy::allows(
                &state.pool,
                device,
                self.chat.as_deref(),
                category(self.reply),
            )
            .await;
        }
        current(state, device, &self.id).await
    }
}

pub(super) async fn current(state: &AppState, device: i64, id: &str) -> Result<bool, Fault> {
    let Some(item) = inbox::extra(state)
        .await?
        .into_iter()
        .find(|item| item.id == id)
    else {
        return Ok(false);
    };
    policy::allows(
        &state.pool,
        device,
        chat(&item).as_deref(),
        category(item.kind == "reply"),
    )
    .await
}

/// Reuse the gateway's open-only kind. An Inbox target never accepts an
/// inline reply or answer, even when the activity was a direct message.
pub(super) const KIND: &str = "answer_needed";

pub(super) fn alert(binding: String, id: &str) -> Alert {
    Alert {
        kind: KIND,
        session_id: "inbox".into(),
        binding,
        title: "Croffle".into(),
        body: if id.starts_with("vault:") {
            // A secure form or a value typed on a node's desktop.
            "A bot sent a private value. Review Vault activity."
        } else {
            "Open your Inbox to see what’s new."
        }
        .into(),
        scheduled: false,
        approval: false,
        question: None,
    }
}
