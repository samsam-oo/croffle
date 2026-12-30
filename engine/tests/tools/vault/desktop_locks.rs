//! Revoking a typing that is already on its way. Every step waits for the
//! PostgreSQL lock that the other side is seen to wait for, never for a time.

use sqlx::{Postgres, Transaction};

use super::*;

/// Connections of the test's own, so that what it blocks never waits for one.
async fn control(setup: &Setup) -> PgPool {
    setup.harness.db.pool().await
}

/// Waits until `count` backends are blocked in a statement with `text`, or
/// with `idle` until they ended it and wait inside their transaction.
async fn backends(control: &PgPool, text: &str, idle: bool) {
    tokio::time::timeout(WAIT, async {
        loop {
            let found: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                 WHERE datname = current_database() AND pid <> pg_backend_pid() \
                   AND strpos(query, $1) > 0 \
                   AND CASE WHEN $2 THEN state = 'idle in transaction' \
                       ELSE wait_event_type = 'Lock' END)",
            )
            .bind(text)
            .bind(idle)
            .fetch_one(control)
            .await
            .expect("backends");
            if found {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no backend in {text}"));
}

async fn blocked(control: &PgPool, text: &str) {
    backends(control, text, false).await;
}

/// Holds what `statement` locks until rolled back.
async fn hold(control: &PgPool, statement: &'static str) -> Transaction<'static, Postgres> {
    let mut tx = control.begin().await.expect("begin");
    sqlx::query(statement)
        .execute(&mut *tx)
        .await
        .expect("lock");
    tx
}

/// Lets the turn type on the desktop, which needs a screenshot each time.
async fn look(setup: &Setup, link: &mut Node) {
    let task = setup.spawn(setup.turn, r#"/computer {"type":"screenshot"}"#);
    let (id, name, _) = link.task().await;
    assert_eq!(name, "computer_observe");
    link.answer_with(id, "{}", false, png()).await;
    finished(task).await.expect("the desktop");
}

/// The next call the node gets is this one, so none came before it.
async fn nothing_sent(setup: &Setup, link: &mut Node) {
    let task = setup.spawn(setup.turn, "/run echo probe");
    let (id, name, _) = link.task().await;
    assert_eq!(name, "shell", "nothing else reached the node");
    link.answer(id, "probe", false).await;
    finished(task).await.expect("probe");
}

/// What a device does to stop the typing of `item`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Revocation {
    /// Turns the item's setting off.
    Item,
    /// Closes the node to the bot.
    Node,
    Lock,
}

impl Revocation {
    /// The statement of it that waits for a typing that is under way.
    fn waits_in(self) -> &'static str {
        match self {
            Self::Item => "SELECT pg_advisory_xact_lock($1)",
            Self::Node => unreachable!("a node's grant is read, not locked"),
            Self::Lock => "UPDATE croffle.vault_control SET locked = true",
        }
    }

    /// Ends once the engine answered that it is done.
    fn send(self, setup: &Setup, item: &Value) -> impl Future<Output = ()> + Send + use<> {
        let (addr, key) = (setup.harness.addr(), setup.device.key.clone());
        let mut item = item.clone();
        for (field, value) in [
            ("desktop", json!(false)),
            ("bots", json!([])),
            ("approval", json!("ask")),
        ] {
            item[field] = value;
        }
        let (method, target, body) = match self {
            Self::Item => (
                v1::RpcMethod::VaultChange,
                0,
                json!({"op":"save_item", "epoch":0, "item":item, "values":{}}),
            ),
            Self::Node => (
                v1::RpcMethod::NodeSetScopes,
                setup.node.id,
                json!({"scopes": SHELL | FILES | SCREEN, "bot_ids": []}),
            ),
            Self::Lock => (v1::RpcMethod::VaultChange, 0, json!({"op":"lock"})),
        };
        async move {
            // A fresh device connection must be able to revoke in-flight
            // work, even while its dispatch transaction holds device locks.
            let input = croffle_proto::encode_value(body.to_string().as_bytes())
                .expect("revocation arguments");
            let response = support::domain::invoke(
                addr,
                &key,
                v1::RpcInvoke {
                    method: method as i32,
                    target,
                    ..Default::default()
                },
                &input,
            )
            .await;
            private_free(&response.body);
            assert!(response.is_rpc());
            assert_eq!(response.status, 200, "{self:?}: {}", response.body);
        }
    }
}

/// A typing that waits where it has every lock but has not been sent.
struct Paused {
    call: JoinHandle<Result<String, Fault>>,
    activity: Transaction<'static, Postgres>,
}

impl Paused {
    async fn start(setup: &Setup, control: &PgPool, item: &Value) -> Self {
        let activity = hold(control, "LOCK TABLE croffle.vault_activity IN SHARE MODE").await;
        let call = setup.spawn(setup.turn, &format!("/secrets {}", typing(&item["id"])));
        blocked(control, "LOCK TABLE croffle.vault_activity").await;
        Self { call, activity }
    }

    /// Stops the node's link, then lets the typing go on until it is queued
    /// there.
    async fn queue(self, control: &PgPool) -> (JoinHandle<Result<String, Fault>>, StoppedLink) {
        let link = StoppedLink::start(control).await;
        self.activity.rollback().await.expect("release activity");
        // Its last statement before it is sent.
        let turn = "FROM croffle.sessions s JOIN croffle.events t ON t.session_id = s.id";
        backends(control, turn, true).await;
        (self.call, link)
    }
}

/// The engine's end of the node's link, held at its regular look at the
/// node's grant, so that it writes nothing. The typing has read the grants
/// in its transaction, so an exclusive lock on them waits for it, and the
/// link's next read waits behind that one.
struct StoppedLink {
    pid: i32,
    release: tokio::sync::oneshot::Sender<()>,
    held: JoinHandle<()>,
}

impl StoppedLink {
    async fn start(control: &PgPool) -> Self {
        let mut tx = control.begin().await.expect("begin");
        let pid = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *tx)
            .await
            .expect("backend");
        let (release, released) = tokio::sync::oneshot::channel();
        let held = tokio::spawn(async move {
            // Cancelled while it waits, or granted once the typing ended.
            let _ = sqlx::query("LOCK TABLE croffle.node_grants IN ACCESS EXCLUSIVE MODE")
                .execute(&mut *tx)
                .await;
            released.await.expect("released");
            tx.rollback().await.expect("release grants");
        });
        blocked(control, "LOCK TABLE croffle.node_grants").await;
        blocked(control, "SELECT CASE WHEN $2::bigint IS NULL OR g.bot_ids").await;
        Self { pid, release, held }
    }

    async fn resume(self, control: &PgPool) {
        sqlx::query("SELECT pg_cancel_backend($1)")
            .bind(self.pid)
            .execute(control)
            .await
            .expect("cancel the exclusive lock");
        self.release.send(()).expect("held");
        self.held.await.expect("released");
    }
}

#[tokio::test]
async fn what_is_revoked_after_the_lookup_is_never_typed() {
    isolated(
        "desktop::locks::what_is_revoked_after_the_lookup_is_never_typed",
        async |setup| {
            let mut link = link(setup).await;
            let control = control(setup).await;
            for revocation in [Revocation::Item, Revocation::Node, Revocation::Lock] {
                let name = format!("{revocation:?}");
                let item = save(setup, &typed_item(setup.bot, &name, SAVED)).await;
                look(setup, &mut link).await;
                // The first lock it takes once it has the value.
                let mut learning = control.begin().await.expect("begin");
                croffle_engine::settings::lock_learning(&mut learning, setup.bot)
                    .await
                    .expect("hold the approvals");
                let call = setup.spawn(setup.turn, &format!("/secrets {}", typing(&item["id"])));
                blocked(&control, "hashtextextended('learning '").await;
                revocation.send(setup, &item).await;
                learning.rollback().await.expect("release the approvals");
                assert_eq!(status(call).await, "failed", "{name}");
                assert!(activity(setup).await.0.is_empty(), "{name}");
                sqlx::query("UPDATE croffle.node_grants SET bot_ids = NULL")
                    .execute(setup.pool())
                    .await
                    .expect("open the node again");
                nothing_sent(setup, &mut link).await;
            }
            control.close().await;
        },
    )
    .await;
}

#[tokio::test]
async fn a_revocation_waits_until_a_queued_value_is_written() {
    isolated(
        "desktop::locks::a_revocation_waits_until_a_queued_value_is_written",
        async |setup| {
            let mut link = link(setup).await;
            let control = control(setup).await;
            for revocation in [Revocation::Item, Revocation::Lock] {
                let name = format!("{revocation:?}");
                let item = save(setup, &typed_item(setup.bot, &name, SAVED)).await;
                look(setup, &mut link).await;
                let paused = Paused::start(setup, &control, &item).await;
                let revoked = tokio::spawn(revocation.send(setup, &item));
                blocked(&control, revocation.waits_in()).await;
                let (call, stopped) = paused.queue(&control).await;
                blocked(&control, revocation.waits_in()).await;
                assert!(!revoked.is_finished() && !call.is_finished(), "{name}");
                stopped.resume(&control).await;
                revoked.await.expect("revoked");
                // It ended only after the value was on the node's socket.
                assert_eq!(
                    activity(setup).await.0.last().map(String::as_str),
                    Some("dispatched")
                );
                let (id, name, arguments) = link.task().await;
                assert_eq!(name, "computer");
                assert_eq!(arguments, json!({"action":{"type":"type", "text":SAVED}}));
                link.answer(id, SAVED, false).await;
                assert_eq!(status(call).await, "typed");
                look(setup, &mut link).await;
                assert_eq!(call_again(setup, &item).await, Err(Fault::Forbidden));
                nothing_sent(setup, &mut link).await;
            }
            assert_eq!(activity(setup).await.0, ["submitted", "submitted"]);
            control.close().await;
        },
    )
    .await;
}

async fn call_again(setup: &Setup, item: &Value) -> Result<Value, Fault> {
    call(setup, &typing(&item["id"])).await
}

/// An emergency lock is a request with a limit of its own: it must not fail
/// because a node's link hangs.
#[tokio::test]
async fn a_lock_outlasts_a_link_that_hangs_and_its_value_is_never_written() {
    isolated(
        "desktop::locks::a_lock_outlasts_a_link_that_hangs_and_its_value_is_never_written",
        async |setup| {
            let mut link = link(setup).await;
            let control = control(setup).await;
            let item = save(setup, &typed_item(setup.bot, "Hangs", SAVED)).await;
            look(setup, &mut link).await;
            let paused = Paused::start(setup, &control, &item).await;
            let revoked = tokio::spawn(Revocation::Lock.send(setup, &item));
            blocked(&control, Revocation::Lock.waits_in()).await;
            let (call, stopped) = paused.queue(&control).await;
            // The link still hangs when both end.
            revoked.await.expect("locked");
            assert_eq!(status(call).await, "failed");
            stopped.resume(&control).await;
            nothing_sent(setup, &mut link).await;
            let (used, all) = activity(setup).await;
            assert!(used.is_empty());
            assert_eq!(all, ["failed"]);
            control.close().await;
        },
    )
    .await;
}

/// Stop ends the turn's row and drops its call. What was queued by then is
/// either written with its alert, or taken back and never written.
#[tokio::test]
async fn a_cancelled_turn_leaves_no_queued_value_unaccounted() {
    isolated(
        "desktop::locks::a_cancelled_turn_leaves_no_queued_value_unaccounted",
        async |setup| {
            let mut link = link(setup).await;
            let control = control(setup).await;
            let item = save(setup, &typed_item(setup.bot, "Stopped", SAVED)).await;
            for hangs in [true, false] {
                look(setup, &mut link).await;
                let paused = Paused::start(setup, &control, &item).await;
                let (call, stopped) = paused.queue(&control).await;
                let cancel = tokio::spawn({
                    let (pool, session) = (setup.pool().clone(), setup.session);
                    async move {
                        sqlx::query(
                            "UPDATE croffle.sessions SET cancel_requested = true WHERE id = $1",
                        )
                        .bind(session)
                        .execute(&pool)
                        .await
                        .expect("cancel")
                    }
                });
                blocked(&control, "UPDATE croffle.sessions SET cancel_requested").await;
                call.abort();
                assert!(call.await.is_err_and(|error| error.is_cancelled()));
                assert!(!cancel.is_finished());
                if hangs {
                    cancel.await.expect("cancelled");
                    stopped.resume(&control).await;
                } else {
                    stopped.resume(&control).await;
                    let (_, name, arguments) = link.task().await;
                    assert_eq!(name, "computer");
                    assert_eq!(arguments["action"]["text"], SAVED);
                    cancel.await.expect("cancelled");
                }
                let expected: &[&str] = if hangs { &[] } else { &["dispatched"] };
                assert_eq!(activity(setup).await.0, expected);
                setup.update(setup.turn, false, HOUR).await;
                nothing_sent(setup, &mut link).await;
            }
            control.close().await;
        },
    )
    .await;
}
