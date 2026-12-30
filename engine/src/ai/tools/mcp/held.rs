//! The whole results of calls whose answers were cut, for `/mcp query`
//! (ADR 0315).
//!
//! They live in this process alone: never on disk, in an event, or in a log,
//! and gone after a restart. Only what already passed the projection of
//! [`super`] is held. A result belongs to one bot in one chat of one
//! workspace; for anything else its handle names nothing. It goes after
//! [`LIFE`], or earlier when all of them together would pass [`MAX_HELD`],
//! the oldest first.

use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::Destination;
use crate::ai::tools::Context;

/// How long a result is held.
const LIFE: Duration = Duration::from_secs(60 * 60);
/// Most bytes held for all bots together.
const MAX_HELD: usize = 64 * 1024 * 1024;
/// Most bytes of one held result, or of what a query selects.
pub(super) const MAX_RESULT: usize = 4 * 1024 * 1024;
/// Counted for each result beside its text.
const OVERHEAD: usize = 1024;

static STORE: LazyLock<Store> = LazyLock::new(|| Store::new(MAX_HELD));

/// Whose a result is.
#[derive(Clone, Debug)]
pub(super) struct Scope {
    /// Retain the backing pool identity as well as the workspace ID. Equal
    /// object numbers on another scope or installation never name this result.
    workspace: crate::db::PgPool,
    bot: i64,
    session: i64,
}

impl Scope {
    pub(super) fn of(context: &Context<'_>) -> Self {
        Self {
            workspace: context.pool.clone(),
            bot: context.bot,
            session: context.session,
        }
    }
}

impl PartialEq for Scope {
    fn eq(&self, other: &Self) -> bool {
        self.workspace.same_workspace(&other.workspace)
            && self.bot == other.bot
            && self.session == other.session
    }
}

impl Eq for Scope {}

/// A held result.
pub(super) struct Held {
    /// The result as compact JSON.
    pub(super) whole: Arc<str>,
    /// Whether it is an object of several content blocks.
    pub(super) parts: bool,
    /// What answered it.
    pub(super) source: Destination,
}

struct Entry {
    number: u64,
    scope: Scope,
    held: Arc<Held>,
    until: Instant,
}

impl Entry {
    fn cost(&self) -> usize {
        self.held.whole.len() + OVERHEAD
    }
}

#[derive(Default)]
struct Entries {
    /// The oldest first.
    list: VecDeque<Entry>,
    bytes: usize,
    last: u64,
}

impl Entries {
    fn drop_oldest(&mut self) {
        if let Some(entry) = self.list.pop_front() {
            self.bytes -= entry.cost();
        }
    }

    fn expire(&mut self, now: Instant) {
        while self.list.front().is_some_and(|entry| entry.until <= now) {
            self.drop_oldest();
        }
    }
}

struct Store {
    entries: Mutex<Entries>,
    /// Ends every handle, so that one from before a restart, still in a
    /// chat, does not name a later result.
    mark: u16,
    room: usize,
}

impl Store {
    fn new(room: usize) -> Self {
        Self {
            entries: Mutex::default(),
            mark: RandomState::new().hash_one(room) as u16,
            room,
        }
    }

    fn entries(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The handle of `number`, such as `r3-4f1a`.
    fn handle(&self, number: u64) -> String {
        format!("r{number}-{:04x}", self.mark)
    }

    fn hold(&self, scope: Scope, held: Held, now: Instant) -> Option<String> {
        if held.whole.len() > MAX_RESULT {
            return None;
        }
        let mut entries = self.entries();
        entries.expire(now);
        entries.last += 1;
        let entry = Entry {
            number: entries.last,
            scope,
            held: Arc::new(held),
            until: now + LIFE,
        };
        let handle = self.handle(entry.number);
        entries.bytes += entry.cost();
        entries.list.push_back(entry);
        while entries.bytes > self.room {
            entries.drop_oldest();
        }
        Some(handle)
    }

    fn find(&self, scope: &Scope, handle: &str, now: Instant) -> Option<Arc<Held>> {
        let mut entries = self.entries();
        entries.expire(now);
        entries
            .list
            .iter()
            .find(|entry| entry.scope == *scope && self.handle(entry.number) == handle)
            .map(|entry| Arc::clone(&entry.held))
    }
}

/// Holds a result of `scope` and answers its handle, or `None` for one over
/// [`MAX_RESULT`].
pub(super) fn hold(scope: Scope, held: Held) -> Option<String> {
    let handle = STORE.hold(scope, held, Instant::now())?;
    // Also where no later request looks, nothing outlives its time.
    tokio::spawn(async {
        tokio::time::sleep(LIFE).await;
        STORE.entries().expire(Instant::now());
    });
    Some(handle)
}

/// The result `handle` names for `scope`, while it is held.
pub(super) fn find(scope: &Scope, handle: &str) -> Option<Arc<Held>> {
    STORE.find(scope, handle, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::Server;

    fn scope(workspace: &crate::db::PgPool, bot: i64, session: i64) -> Scope {
        Scope {
            workspace: workspace.clone(),
            bot,
            session,
        }
    }

    fn result(text: &str) -> Held {
        let server = Server {
            id: "0123abcd".to_owned(),
            name: "Tickets".to_owned(),
            url: "https://mcp.example.com/mcp".to_owned(),
            stdio: None,
            node_id: None,
        };
        Held {
            whole: text.into(),
            parts: false,
            source: Destination::Server(server, None),
        }
    }

    #[tokio::test]
    async fn a_handle_names_a_result_only_for_its_bot_and_chat() {
        let pool = crate::db::connect_lazy(sqlx::postgres::PgConnectOptions::new());
        let one = pool.workspace(&"1".repeat(32));
        let two = pool.workspace(&"2".repeat(32));
        let separate = crate::db::connect_lazy(sqlx::postgres::PgConnectOptions::new());
        let store = Store::new(MAX_HELD);
        let now = Instant::now();
        let own = scope(&one, 1, 2);
        let handle = store.hold(own.clone(), result("[1]"), now).expect("held");
        let find = |scope: &Scope, handle: &str| {
            store
                .find(scope, handle, now)
                .map(|held| held.whole.to_string())
        };
        assert_eq!(find(&own, &handle).as_deref(), Some("[1]"));
        assert_eq!(
            find(&scope(&pool.workspace(&"1".repeat(32)), 1, 2), &handle).as_deref(),
            Some("[1]")
        );
        for other in [
            scope(&one, 2, 2),
            scope(&one, 1, 3),
            scope(&two, 1, 2),
            scope(&separate.workspace(&"1".repeat(32)), 1, 2),
        ] {
            assert_eq!(find(&other, &handle), None, "{other:?}");
        }
        for unknown in ["", "r1", "r2-0000", &format!("{handle} "), &handle[1..]] {
            assert_eq!(find(&own, unknown), None, "{unknown:?}");
        }
        // Another process gives the same number another handle.
        let marks: std::collections::HashSet<u16> =
            (0..16).map(|_| Store::new(MAX_HELD).mark).collect();
        assert!(marks.len() > 1);
    }

    #[tokio::test]
    async fn results_expire_and_the_oldest_give_way() {
        let pool = crate::db::connect_lazy(sqlx::postgres::PgConnectOptions::new());
        let one = pool.workspace(&"1".repeat(32));
        let two = pool.workspace(&"2".repeat(32));
        let store = Store::new(3 * (OVERHEAD + 4));
        let now = Instant::now();
        let own = scope(&one, 1, 2);
        let held = |handle: &str, now| store.find(&own, handle, now).is_some();
        let mut handles = Vec::new();
        for (index, text) in ["[1]", "[2]", "[3]", "[4]"].into_iter().enumerate() {
            let at = now + Duration::from_secs(index as u64);
            let scope = if index == 3 {
                scope(&two, 9, 9)
            } else {
                own.clone()
            };
            handles.push(store.hold(scope, result(text), at).expect("held"));
        }
        // One of another bot counts as well.
        let known: Vec<bool> = handles.iter().map(|handle| held(handle, now)).collect();
        assert_eq!(known, [false, true, true, false]);

        let first = now + LIFE + Duration::from_secs(1);
        assert!(held(&handles[1], first - Duration::from_millis(1)));
        assert!(!held(&handles[1], first));
        assert!(held(&handles[2], first));
        assert!(!held(&handles[2], first + LIFE));
        let entries = store.entries();
        assert_eq!((entries.list.len(), entries.bytes), (0, 0));
    }

    #[tokio::test]
    async fn a_result_over_the_limit_is_not_held() {
        let pool = crate::db::connect_lazy(sqlx::postgres::PgConnectOptions::new());
        let one = pool.workspace(&"1".repeat(32));
        let store = Store::new(MAX_HELD);
        let largest = " ".repeat(MAX_RESULT);
        let own = scope(&one, 1, 2);
        let hold = |text: &str| store.hold(own.clone(), result(text), Instant::now());
        assert!(hold(&largest).is_some());
        assert!(hold(&format!("{largest} ")).is_none());
        for _ in 0..MAX_HELD / MAX_RESULT {
            assert!(hold(&largest).is_some());
        }
        assert!(store.entries().bytes <= MAX_HELD);
    }
}
