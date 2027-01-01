//! What rooms show without storing it, between linked servers: who hears a
//! signal of ours, and which signals of a peer count. A signal that may not
//! be sent is dropped without a word; it never ends the link.

use serde_json::Value;
use tokio::time::Instant;

use crate::Fault;
use crate::db::PgPool;
use crate::people::live::{Live, Signal};
use crate::people::{reads, valid_id};

/// The feature a server announces that takes these signals.
pub(super) const FEATURE: &str = "live";
/// Signals one link may bring at once, and per second after that.
const BURST: f64 = 80.0;
const RATE: f64 = 40.0;

/// The servers that may hear `signal`: those with someone active in its open
/// room, if its author is an active member from here and they take signals.
/// Nobody else in a private chat with a friend's bot sees typing or marks.
pub(super) async fn audience(pool: &PgPool, signal: &Signal) -> Result<Vec<String>, Fault> {
    let (Signal::Typing { room, author } | Signal::Read { room, author, .. }) = signal else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT p.domain FROM croffle.local_rooms r \
         JOIN croffle.local_members a ON a.room = r.id AND a.user_id = $2 AND NOT a.departed \
         JOIN croffle.users u ON u.id = a.user_id AND NOT u.suspended \
         JOIN croffle.local_members m ON m.room = r.id AND NOT m.departed \
         JOIN croffle.remote_people p ON p.id = m.user_id \
         JOIN croffle.federation_sent s ON s.domain = p.domain AND $3 = ANY(s.features) \
         WHERE r.id = $1 AND r.status = 'active' AND r.timeline->>'direct' IS NULL",
    )
    .bind(room)
    .bind(author)
    .bind(FEATURE)
    .fetch_all(pool)
    .await?)
}

/// How many more signals a link may bring now.
pub(super) struct Shown {
    allowance: f64,
    counted: Instant,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            allowance: BURST,
            counted: Instant::now(),
        }
    }
}

impl Shown {
    fn allowed(&mut self) -> bool {
        let passed = self.counted.elapsed().as_secs_f64();
        self.counted = Instant::now();
        self.allowance = (self.allowance + passed * RATE).min(BURST);
        if self.allowance < 1.0 {
            return false;
        }
        self.allowance -= 1.0;
        true
    }

    /// Passes a signal of `peer` to the pages here if it may send it.
    pub(super) async fn take(
        &mut self,
        pool: &PgPool,
        live: &Live,
        peer: &str,
        signal: Value,
    ) -> Result<(), Fault> {
        // A newer peer may have kinds this version does not know.
        let Ok(signal) = serde_json::from_value::<Signal>(signal) else {
            return Ok(());
        };
        if !self.allowed() {
            return Ok(());
        }
        match &signal {
            Signal::Typing { room, author } => {
                if speaks(pool, peer, room, author).await? {
                    live.receive(signal);
                }
            }
            Signal::Read { room, author, seq } => {
                if *seq > 0 && speaks(pool, peer, room, author).await? {
                    reads::hear(pool, live, room.clone(), author.clone(), *seq).await?;
                }
            }
            // Older engines may still send partial answers. Ignore them.
            Signal::Part { .. } | Signal::Work { .. } | Signal::Gone { .. } => {}
        }
        Ok(())
    }
}

/// The active seat belongs to this peer and is not a private Ask.
async fn speaks(pool: &PgPool, peer: &str, room: &str, author: &str) -> Result<bool, Fault> {
    if !valid_id(room) || !valid_id(author) {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM croffle.local_rooms r \
         JOIN croffle.local_members m ON m.room = r.id AND m.user_id = $2 AND NOT m.departed \
         JOIN croffle.remote_people p ON p.id = m.user_id AND p.domain = $3 \
         WHERE r.id = $1 AND r.status = 'active' AND r.timeline->>'direct' IS NULL)",
    )
    .bind(room)
    .bind(author)
    .bind(peer)
    .fetch_one(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[tokio::test]
    async fn bot_progress_never_has_peer_destinations_or_reaches_pages_from_a_peer() {
        // Even if the live bus misroutes a signal, there must be no peer
        // lookup or delivery, regardless of the room's membership.
        let pool = crate::db::connect_lazy(Default::default());
        pool.close().await;
        let live = Live::default();
        let mut pages = live.subscribe();
        let mut shown = Shown::default();
        for mut frame in [
            serde_json::json!({"kind":"part", "at":0, "text":"Not finished"}),
            serde_json::json!({"kind":"work", "call":1, "tool":"/doc", "status":"running"}),
            serde_json::json!({"kind":"gone"}),
        ] {
            frame["room"] = "ab".repeat(16).into();
            frame["question"] = "cd".repeat(16).into();
            frame["author"] = "ef".repeat(16).into();
            frame["bot"] = 1.into();
            let signal = Signal::deserialize(&frame).expect("valid signal");
            assert!(
                audience(&pool, &signal)
                    .await
                    .expect("destinations")
                    .is_empty()
            );
            shown
                .take(&pool, &live, "peer.example.com", frame)
                .await
                .expect("link remains open");
        }
        assert!(pages.try_recv().is_err());
    }

    #[test]
    fn one_link_brings_a_bounded_number_of_signals() {
        let mut shown = Shown::default();
        let taken = (0..1000).filter(|_| shown.allowed()).count();
        assert!((80..120).contains(&taken), "{taken}");
    }
}
