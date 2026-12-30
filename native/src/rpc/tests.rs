use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread;

use croffle_proto::v1::{RpcInvoke, RpcMethod, RpcReply};
use serde_json::json;

use super::*;

const DEADLINE: Duration = Duration::from_secs(2);

fn fixture(run: impl FnOnce(TcpStream) + Send + 'static) -> (Client, thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let origin = EngineOrigin::parse(&format!(
        "http://{}",
        listener.local_addr().expect("address")
    ))
    .expect("origin");
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        run(stream);
    });
    (
        Client::new(&origin, Zeroizing::new("ab".repeat(32))),
        server,
    )
}

fn meta() -> RpcInvoke {
    RpcInvoke {
        method: RpcMethod::Manage as i32,
        ..Default::default()
    }
}

#[tokio::test]
async fn real_wire_preserves_large_arguments_reply_and_exact_ids() {
    let value = json!({"negative": i64::MIN, "positive": u64::MAX, "text": "한".repeat(40_000)});
    let expected = value.clone();
    let (client, server) = fixture(move |stream| {
        testing::serve(stream, |request| {
            assert_eq!(request.key, "ab".repeat(32));
            assert_eq!(request.meta.method, RpcMethod::Manage as i32);
            assert_eq!(request.meta.target, i64::MAX);
            assert_eq!(request.meta.scopes, 31);
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&request.body).expect("JSON"),
                expected
            );
            Some((
                RpcReply {
                    status: 403,
                    cookie: "flow=value; HttpOnly".into(),
                    ..Default::default()
                },
                request.body,
            ))
        })
    });
    let answer = client
        .invoke(
            RpcInvoke {
                target: i64::MAX,
                scopes: 31,
                ..meta()
            },
            value.to_string().as_bytes(),
            1024 * 1024,
            DEADLINE,
        )
        .await
        .expect("reply");
    assert_eq!(answer.status, 403);
    assert_eq!(answer.cookie.as_str(), "flow=value; HttpOnly");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&answer.body).expect("JSON"),
        value
    );
    server.join().expect("server");
}

#[tokio::test]
async fn refuses_reply_gaps_wrong_ids_changed_metadata_and_oversize_without_replay() {
    for bad in 0..6 {
        let (client, server) = fixture(move |stream| {
            let (mut socket, headers, key) = testing::accept(stream).expect("handshake");
            testing::invoke(&mut socket, headers, key).expect("invoke");
            let mut reply = RpcReply {
                status: 200,
                ..Default::default()
            };
            match bad {
                0 => {
                    reply.offset = 1;
                    reply.size = 2;
                    reply.data = vec![0];
                    testing::send(&mut socket, 1, Payload::Reply(reply));
                }
                1 => {
                    testing::send(&mut socket, 2, Payload::Reply(reply));
                }
                2 => {
                    reply.size = 1025;
                    reply.data = vec![0; 1025];
                    testing::send(&mut socket, 1, Payload::Reply(reply));
                }
                3 => {
                    reply.size = (RPC_CHUNK_BYTES + 1) as u32;
                    reply.data = vec![0; RPC_CHUNK_BYTES];
                    testing::send(&mut socket, 1, Payload::Reply(reply.clone()));
                    reply.status = 403;
                    reply.offset = RPC_CHUNK_BYTES as u32;
                    reply.data = vec![0];
                    testing::send(&mut socket, 1, Payload::Reply(reply));
                }
                4 => {
                    let _ = socket.send(Message::Text("{}".into()));
                }
                _ => {
                    let _ = socket.send(Message::Binary(vec![0; MAX_RPC_BYTES + 1].into()));
                }
            }
        });
        let cap = if bad == 2 { 128 } else { 128 * 1024 };
        assert_eq!(
            client.invoke(meta(), b"{}", cap, DEADLINE).await.err(),
            Some(UNAVAILABLE)
        );
        server.join().expect("server");
    }
}

#[tokio::test]
async fn a_sent_mutation_is_not_retried_after_its_deadline() {
    let (client, server) = fixture(|stream| {
        let (mut socket, headers, key) = testing::accept(stream).expect("handshake");
        testing::invoke(&mut socket, headers, key).expect("sent once");
        // The client must abandon this connection at its original deadline.
        assert!(socket.read().is_err());
    });
    assert_eq!(
        client
            .invoke(meta(), b"{}", 1024, Duration::from_millis(100))
            .await
            .err(),
        Some(UNAVAILABLE)
    );
    server.join().expect("server");
}

#[tokio::test]
async fn rejects_unearned_upload_credit_without_sending_argument_bytes() {
    let (client, server) = fixture(|stream| {
        let (mut socket, _, _) = testing::accept(stream).expect("handshake");
        let frame = testing::receive(&mut socket).expect("invoke");
        let Some(Payload::Invoke(invoke)) = frame.payload else {
            panic!("invoke");
        };
        assert!(invoke.size as usize > RPC_CHUNK_BYTES);
        assert!(invoke.data.is_empty());
        testing::send(&mut socket, 1, Payload::Credit(v1::RpcCredit { offset: 1 }));
        assert!(socket.read().is_err());
    });
    let body = json!({"text": "x".repeat(RPC_CHUNK_BYTES + 1)}).to_string();
    assert_eq!(
        client
            .invoke(meta(), body.as_bytes(), 1024, DEADLINE)
            .await
            .err(),
        Some(UNAVAILABLE)
    );
    server.join().expect("server");
}

#[tokio::test]
async fn rejects_redirect_handshakes_without_forwarding_credentials() {
    use std::io::{Read, Write};
    let (client, server) = fixture(|mut stream| {
        let mut received = Vec::new();
        let mut byte = [0];
        while !received.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).expect("handshake");
            received.push(byte[0]);
        }
        let received = String::from_utf8(received).expect("HTTP upgrade");
        assert!(received.starts_with("GET /rpc HTTP/1.1\r\n"));
        assert!(!received.contains(&"ab".repeat(32)));
        stream.write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: https://other.example.com/rpc\r\nContent-Length: 0\r\n\r\n").expect("redirect");
    });
    assert_eq!(
        client.invoke(meta(), b"{}", 1024, DEADLINE).await.err(),
        Some(UNAVAILABLE)
    );
    server.join().expect("server");
}
