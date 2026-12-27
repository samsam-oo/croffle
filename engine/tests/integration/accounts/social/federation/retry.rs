//! Hold an ephemeral port without listening, then bring up the actual peer
//! router on that same port. No race to rebind and no wall-clock backoff.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::middleware::{self, Next};
use croffle_engine::http;
use croffle_engine::ingress::IngressPolicy;
use tokio::net::TcpSocket;
use tokio::sync::mpsc;

use super::*;
use crate::support::TestServer;

#[tokio::test]
async fn offline_request_retries_and_replaying_the_delivery_cannot_undo_rejection() {
    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    let (alice, bob) = (&a.owner, &b.owner);
    let socket = TcpSocket::new_v4().expect("socket");
    socket
        .bind(([127, 0, 0, 1], 0).into())
        .expect("reserve port");
    let domain = socket.local_addr().expect("reserved address").to_string();
    a.enable().await;
    bob.post(SETTINGS, &enabled(&domain)).await;
    alice.post(SOCIAL, &request(&format!("bob@{domain}"))).await;
    a.tick().await;
    assert_eq!(bob.get(SOCIAL).await["contacts"], json!([]));
    let retry = sqlx::query("UPDATE croffle.federation_outbox SET due = now() WHERE attempts > 0")
        .execute(&a.harness.pool)
        .await
        .expect("advance retry");
    assert_eq!(retry.rows_affected(), 1);

    // Retain the exact authenticated request in memory. The peer still does
    // its own verification, including the live callback to the other engine.
    let (sent, mut received) = mpsc::unbounded_channel();
    let router = http::router(b.state.clone()).layer(middleware::from_fn(
        move |req: Request, next: Next| {
            let sent = sent.clone();
            async move {
                let (parts, body) = req.into_parts();
                let bytes = to_bytes(body, 1024 * 1024).await.expect("request body");
                sent.send((parts.headers.clone(), bytes.clone()))
                    .expect("record envelope");
                next.run(Request::from_parts(parts, Body::from(bytes)))
                    .await
            }
        },
    ));
    let server = TestServer::on(
        socket.listen(16).expect("listen"),
        router,
        IngressPolicy::default(),
    );
    a.tick().await;
    let (headers, bytes) = received.try_recv().expect("delivery over HTTP");
    exchange(&b, &a).await;
    assert_eq!(
        contact(&bob.get(SOCIAL).await, alice)["relation"],
        "incoming"
    );
    assert_eq!(
        contact(&alice.get(SOCIAL).await, bob)["username"],
        format!("bob@{domain}")
    );
    bob.post(SOCIAL, &action("reject", alice)).await;
    exchange(&b, &a).await;
    let replay = reqwest::Client::new()
        .post(format!("http://{domain}/api/federation/exchange"))
        .headers(headers)
        .body(bytes)
        .send()
        .await
        .expect("replay answered");
    assert!(matches!(replay.status().as_u16(), 401 | 503));
    exchange(&a, &b).await;
    for viewer in [alice, bob] {
        assert_eq!(viewer.get(SOCIAL).await["contacts"], json!([]));
    }

    let mut policy = enabled(&domain);
    policy["blocked"] = json!([alice.addr.to_string()]);
    bob.post(SETTINGS, &policy).await;
    alice.post(SOCIAL, &request(&format!("bob@{domain}"))).await;
    exchange(&a, &b).await;
    assert_eq!(bob.get(SOCIAL).await["contacts"], json!([]));
    server.stop().await;
    a.finish().await;
    b.finish().await;
}
