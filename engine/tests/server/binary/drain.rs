//! Real process shutdown and the non-serving upgrade candidate.

use std::time::{Duration, Instant};

use croffle_engine::auth::Kind;
use croffle_engine::node_wire::{FILES, SCREEN, SHELL};
use croffle_engine::{ai, nodes};
use futures_util::StreamExt;
use tokio_tungstenite::tungstenite::Message;

use crate::support::engine::EngineProcess;
use crate::support::node::{Node, pair};
use crate::support::{self, TestDb};

#[tokio::test(flavor = "multi_thread")]
async fn sigterm_waits_for_acp_then_closes_nodes_with_a_restart_indication() {
    let db = TestDb::create().await;
    let (url, _) = db.url_with_password();
    let mut engine = EngineProcess::start(&url, &[]).await;
    let pool = db.pool().await;
    let device = pair(&pool, Kind::Device, 1).await;
    let chat = support::create_bot(engine.addr, &device.key, "Coder").await;
    let bot: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id=$1")
        .bind(chat)
        .fetch_one(&pool)
        .await
        .expect("bot");
    let node = pair(&pool, Kind::Node, 2).await;
    nodes::grant(&pool, node.id, SHELL | FILES | SCREEN)
        .await
        .expect("grant node");
    let mut link = Node::connect(engine.addr, &node.key).await;
    // A valid worker waiting for its start approval remains active between
    // polling passes. It cannot finish without user input and must count
    // even though there is no active chat pass or node task.
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.acp_sessions
         (bot_id,chat_id,turn,device_id,node_id,worker_key,title,folder,task,manual,state,pending)
         VALUES ($1,$2,1,$3,$4,'drain-worker','Check','shop','Check',true,'approval',
                 '{\"kind\":\"start\",\"id\":1,\"text\":\"Check\"}') RETURNING id",
    )
    .bind(bot)
    .bind(chat)
    .bind(device.id)
    .bind(node.id)
    .fetch_one(&pool)
    .await
    .expect("pending coding session");
    let started = Instant::now();
    engine.signal("TERM");
    engine.wait_for_log("shutdown requested; draining").await;
    support::get(engine.addr, "/healthz")
        .await
        .assert_json(503, r#"{"status":"unavailable"}"#);
    loop {
        match tokio::time::timeout(Duration::from_secs(8), link.0.next())
            .await
            .expect("bounded node close")
            .expect("close frame")
            .expect("valid websocket")
        {
            Message::Close(Some(close)) => {
                assert_eq!(u16::from(close.code), 1012);
                assert_eq!(close.reason, "reconnect");
                break;
            }
            Message::Ping(_) | Message::Pong(_) | Message::Binary(_) => {}
            other => panic!("expected restart close: {other:?}"),
        }
    }
    let (output, log) = engine.exited().await;
    assert!(output.status.success(), "{output:?} {log:?}");
    assert!(
        started.elapsed() >= Duration::from_millis(4500),
        "ACP was waited for"
    );
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "bounded work and close"
    );
    assert!(
        log.iter()
            .any(|line| line.contains("shutdown work deadline elapsed"))
    );
    let ended: bool =
        sqlx::query_scalar("SELECT ended_at IS NOT NULL FROM croffle.acp_sessions WHERE id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("durable interrupted worker");
    assert!(!ended, "shutdown never invents an ACP completion");
    pool.close().await;
    db.drop_database().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upgrade_candidate_is_health_only_and_does_not_recover_or_start_workers() {
    let db = TestDb::create().await;
    let (url, _) = db.url_with_password();
    let home = tempfile::tempdir().expect("AI home");
    let profiles = home.path().join("ai");
    let env = [
        (ai::HOME, profiles.to_str().expect("UTF-8 path")),
        ("CROFFLE_AI", "claude"),
    ];
    let candidate = EngineProcess::start_command(&url, &env, &["upgrade-check"]).await;
    support::get(candidate.addr, "/healthz")
        .await
        .assert_json(200, r#"{"status":"ok"}"#);
    for path in ["/", "/rpc", "/rpc/media", "/node", "/api/app-versions"] {
        assert_eq!(
            support::get(candidate.addr, path).await.status,
            404,
            "{path}"
        );
    }
    let pool = db.pool().await;
    support::assert_migrated(&pool).await;
    let learning: i64 = sqlx::query_scalar("SELECT count(*) FROM croffle.skill_learning")
        .fetch_one(&pool)
        .await
        .expect("no learning initialization");
    assert_eq!(learning, 0);
    assert!(!profiles.exists(), "no CLI profile activity");
    let (output, log) = candidate.stop().await;
    assert!(output.status.success(), "{output:?} {log:?}");

    // Seed durable interrupted work without running background workers.
    let app = support::TestServer::start(pool.clone()).await;
    let device = pair(&pool, Kind::Device, 1).await;
    let chat = support::create_bot(app.addr(), &device.key, "Pending").await;
    let bot: i64 = sqlx::query_scalar("SELECT bot_id FROM croffle.sessions WHERE id=$1")
        .bind(chat)
        .fetch_one(&pool)
        .await
        .expect("bot");
    let turn = croffle_engine::events::Events::new(pool.clone())
        .append(
            device.id,
            croffle_proto::v1::Event {
                kind: "ai_started".into(),
                session_id: chat,
                bot_id: bot,
                ..Default::default()
            },
        )
        .await
        .expect("interrupted turn");
    sqlx::query("UPDATE croffle.sessions SET ai_turn=$2 WHERE id=$1")
        .bind(chat)
        .bind(turn.cursor)
        .execute(&pool)
        .await
        .expect("open turn");
    sqlx::query(
        "INSERT INTO croffle.acp_sessions
        (bot_id,chat_id,turn,device_id,node_id,worker_key,title,folder,task,manual,state)
        VALUES ($1,$2,$3,$4,1,'candidate-worker','Pending','shop','Check',true,'running')",
    )
    .bind(bot)
    .bind(chat)
    .bind(turn.cursor)
    .bind(device.id)
    .execute(&pool)
    .await
    .expect("interrupted coding session");
    app.stop().await;
    let candidate = EngineProcess::start_command(&url, &env, &["upgrade-check"]).await;
    let open: Option<i64> = sqlx::query_scalar("SELECT ai_turn FROM croffle.sessions WHERE id=$1")
        .bind(chat)
        .fetch_one(&pool)
        .await
        .expect("unchanged open turn");
    assert_eq!(open, Some(turn.cursor));
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM croffle.acp_sessions WHERE ended_at IS NULL)",
    )
    .fetch_one(&pool)
    .await
    .expect("unchanged worker");
    assert!(active);
    let started = Instant::now();
    let (output, log) = candidate.stop().await;
    assert!(output.status.success(), "{output:?} {log:?}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "candidate never waits for app work"
    );
    pool.close().await;
    db.drop_database().await;
}
