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
async fn one_source_leaves_callback_capacity_for_other_sources() {
    use std::sync::Arc;
    use std::time::Duration;

    use axum::routing::post;
    use tokio::sync::Semaphore;
    use tokio::task::JoinSet;

    let a = Engine::new("alice").await;
    let b = Engine::new("bob").await;
    a.enable().await;
    b.enable().await;
    let (entered, mut callbacks) = mpsc::unbounded_channel();
    let release = Arc::new(Semaphore::new(0));
    let held = Arc::clone(&release);
    let router = axum::Router::new().route(
        "/api/federation/exchange",
        post(move || {
            let entered = entered.clone();
            let held = Arc::clone(&held);
            async move {
                entered.send(()).expect("record callback");
                let _permit = held.acquire().await.expect("release callback");
                axum::http::StatusCode::UNAUTHORIZED
            }
        }),
    );
    let server = TestServer::serve(router, IngressPolicy::default()).await;
    let client = reqwest::Client::new();
    let mut requests = JoinSet::new();
    for seq in 1..=8 {
        let client = client.clone();
        let url = format!("http://{}{}/exchange", b.owner.addr, "/api/federation");
        let body = json!({"deliver":{"from":server.addr().to_string(),
                                    "to":b.owner.addr.to_string(), "seq":seq,
                                    "nonce":"a".repeat(64), "kind":"social", "body":{}}});
        requests.spawn(async move {
            client
                .post(url)
                .json(&body)
                .send()
                .await
                .expect("delivery response")
        });
    }
    let mut occupied = 0;
    let mut limited = 0;
    tokio::time::timeout(Duration::from_secs(2), async {
        while occupied + limited < 8 {
            tokio::select! {
                callback = callbacks.recv() => {
                    callback.expect("callback listener");
                    occupied += 1;
                }
                response = requests.join_next(), if !requests.is_empty() => {
                    assert_eq!(
                        response.expect("request task").expect("request").status(),
                        reqwest::StatusCode::TOO_MANY_REQUESTS
                    );
                    limited += 1;
                }
            }
        }
    })
    .await
    .expect("all callers either start verification or are limited");
    let honest = peer_social(&a, &b, remote_request(1, 1, "unknown")).await;
    release.add_permits(8);
    while let Some(response) = requests.join_next().await {
        let _ = response.expect("request");
    }
    server.stop().await;
    a.finish().await;
    b.finish().await;
    assert_eq!(honest, reqwest::StatusCode::OK);
    assert!(
        occupied <= 4,
        "one source occupied {occupied} verification slots"
    );
    assert!(limited >= 4);
}

#[tokio::test]
async fn one_source_leaves_exchange_capacity_while_reading_request_bodies() {
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::task::JoinSet;

    let b = Engine::new("bob").await;
    b.enable().await;
    let mut uploads = JoinSet::new();
    for _ in 0..32 {
        let addr = b.owner.addr;
        uploads.spawn(async move {
            let mut socket = tokio::net::TcpStream::connect(addr)
                .await
                .expect("upload socket");
            socket
                .write_all(
                    format!(
                        "POST /api/federation/exchange HTTP/1.1\r\nHost: {addr}\r\n\
                         Content-Type: application/json\r\nContent-Length: 100\r\n\r\n{{"
                    )
                    .as_bytes(),
                )
                .await
                .expect("partial body");
            let mut response = [0; 12];
            socket
                .read_exact(&mut response)
                .await
                .expect("admission response");
            assert_eq!(&response, b"HTTP/1.1 429");
        });
    }
    let mut refused = 0;
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let admitted: i32 = sqlx::query_scalar(
                "SELECT COALESCE((SELECT attempts FROM croffle.federation_attempts \
                 WHERE source = ''::bytea), 0)",
            )
            .fetch_one(&b.harness.pool)
            .await
            .expect("body readers admitted");
            if admitted + refused == 32 {
                break;
            }
            tokio::select! {
                result = uploads.join_next(), if !uploads.is_empty() => {
                    result.expect("upload task").expect("upload admission");
                    refused += 1;
                }
                () = tokio::time::sleep(Duration::from_millis(5)) => {}
            }
        }
    })
    .await
    .expect("each upload is admitted or limited");
    let status = reqwest::Client::builder()
        .local_address(std::net::IpAddr::from([127, 0, 0, 2]))
        .build()
        .expect("other source")
        .post(format!("http://{}/api/federation/exchange", b.owner.addr))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("independent exchange")
        .status();
    uploads.abort_all();
    while uploads.join_next().await.is_some() {}
    b.finish().await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
}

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
