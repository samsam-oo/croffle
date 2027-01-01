//! One stop gate covers primary, existing member, and late transport sessions.

use super::*;

#[tokio::test]
async fn production_drain_blocks_new_turns_in_every_workspace_and_closes_rpc() {
    let db = TestDb::migrated().await;
    let admin = db.pool().await;
    let pool = croffle_engine::db::runtime(&admin)
        .await
        .expect("runtime pool");
    admin.close().await;
    let fakes = crate::fakes::Fakes::new();
    let ai = Ai::new(fakes.home()).with_bins(fakes.codex(), fakes.claude());
    let state = AppState::with_ai(pool.clone(), ai);
    let drain = state.drain().clone();
    let server = TestServer::serve(http::router(state), IngressPolicy::default()).await;
    let harness = Harness { db, pool, server };
    let owner = Device::owner(&harness).await;
    let member = owner.invite("drainmember").await;
    let owner_chat = owner.bot("Owner bot").await["session_id"]
        .as_i64()
        .expect("chat");
    let member_chat = member.bot("Member bot").await["session_id"]
        .as_i64()
        .expect("chat");
    let mut primary = Client::connect(&owner).await;
    let mut existing = Client::connect(&member).await;
    let accepted = drain.interactive().expect("existing running work");
    drain.stop();
    let mut late = Client::connect(&member).await;
    for (client, chat) in [
        (&mut primary, owner_chat),
        (&mut existing, member_chat),
        (&mut late, member_chat),
    ] {
        client
            .send(
                1,
                CALL_MS,
                Payload::SendChat(v1::SendChat {
                    session_id: chat,
                    text: "Must not be stored".into(),
                    ..Default::default()
                }),
            )
            .await;
        match client.next().await.payload {
            Some(Payload::Error(error)) => assert_eq!(error.code, "unavailable"),
            other => panic!("new turn was not refused: {other:?}"),
        }
    }
    for scope in [harness.pool.clone(), harness.pool.workspace(&member.user)] {
        let stored: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM croffle.events WHERE kind='user' AND text='Must not be stored')",
        ).fetch_one(&scope).await.expect("no accepted message");
        assert!(!stored);
    }
    drop(accepted);
    drain.finish().await;
    drain.reconnect();
    for client in [&mut primary, &mut existing, &mut late] {
        loop {
            match client
                .0
                .next()
                .await
                .expect("restart frame")
                .expect("valid websocket")
            {
                Message::Close(Some(close)) => {
                    assert_eq!(u16::from(close.code), 1012);
                    assert_eq!(close.reason, "reconnect");
                    break;
                }
                Message::Binary(_) | Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("expected restart close: {other:?}"),
            }
        }
    }
    drop((primary, existing, late));
    harness.finish().await;
}
