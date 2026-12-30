//! Typed screen streams at `/rpc/media`, relayed through a mock
//! node connected to `/node` over real loopback TCP.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use croffle_engine::auth::{Auth, Credentials, Kind};
use croffle_engine::node_wire::{self, ALL, FILES, Frame, SCREEN, SHELL};
use croffle_engine::nodes;
use croffle_engine::viewer::{PROTOCOL, READY};
use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{self, RpcMediaOpen, rpc_media_open::Stream as MediaStream};
use croffle_proto::{decode_envelope, encode_media};
use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::{HeaderName, SEC_WEBSOCKET_PROTOCOL};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::support::Harness;

#[path = "browser_viewer.rs"]
mod browser_viewer;

/// Longest wait for one frame; covers the revocation poll.
const WAIT: Duration = Duration::from_secs(15);
const NORMAL: u16 = 1000;
const POLICY: u16 = 1008;
const INVALID: u16 = 1007;
const GREETING: &[u8] = b"RFB 003.008\n";

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn handshake(
    addr: SocketAddr,
    path: &str,
    headers: &[(HeaderName, &str)],
) -> Result<Ws, u16> {
    let mut request = format!("ws://{addr}{path}")
        .into_client_request()
        .expect("valid client request");
    for (name, value) in headers {
        request.headers_mut().insert(
            name.clone(),
            HeaderValue::from_str(value).expect("valid header value"),
        );
    }
    match connect_async(request).await {
        Ok((ws, _)) => Ok(ws),
        Err(WsError::Http(response)) => Err(response.status().as_u16()),
        Err(other) => panic!("handshake failed without a response: {other}"),
    }
}

async fn pair(auth: &Auth, kind: Kind, host: u8) -> Credentials {
    let token = auth.issue(kind).await.expect("issue pairing token");
    auth.redeem(&token, kind, IpAddr::from([127, 0, 0, host]))
        .await
        .expect("redeem pairing token")
}

fn media_open(key: &str, stream: MediaStream) -> Message {
    let open = RpcMediaOpen {
        key: key.to_owned(),
        stream: Some(stream),
    };
    Message::Binary(encode_media(&open).expect("valid media opening").into())
}

/// Deliberately bypasses validation to exercise the server's decoder.
fn unchecked_open(key: &str, stream: Option<MediaStream>) -> Message {
    Message::Binary(
        RpcMediaOpen {
            key: key.to_owned(),
            stream,
        }
        .encode_to_vec()
        .into(),
    )
}

fn browser_open(key: &str, target: nodes::browser::Target, bot: i64) -> Message {
    let node = match target {
        nodes::browser::Target::Default => 0,
        nodes::browser::Target::Node(node) => node,
    };
    media_open(key, MediaStream::Browser(v1::RpcBrowserOpen { bot, node }))
}

async fn frame(ws: &mut Ws) -> Option<Message> {
    loop {
        match tokio::time::timeout(WAIT, ws.next())
            .await
            .expect("frame arrives in time")
        {
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(message)) => return Some(message),
            Some(Err(_)) | None => return None,
        }
    }
}

fn control(kind: &str, id: u64) -> Frame {
    Frame {
        kind: kind.to_owned(),
        id,
        ..Frame::default()
    }
}

fn rfb(id: u64, data: &[u8]) -> Frame {
    Frame {
        kind: "rfb".to_owned(),
        id,
        data: data.to_vec(),
        ..Frame::default()
    }
}

/// A node speaking the node link by hand.
struct MockNode(Ws);

impl MockNode {
    /// Connects, authenticates offering every scope, and returns the
    /// effective scopes from `ready`.
    async fn connect(addr: SocketAddr, key: &str) -> (Self, u32) {
        let ws = handshake(addr, "/node", &[]).await.expect("node upgrade");
        let mut node = Self(ws);
        node.send(Frame {
            kind: "auth".to_owned(),
            text: key.to_owned(),
            scopes: ALL,
            ..Frame::default()
        })
        .await;
        let ready = node.next().await.expect("ready");
        assert_eq!(ready.kind, "ready", "{ready:?}");
        (node, ready.scopes)
    }

    async fn send(&mut self, frame: Frame) {
        let bytes = node_wire::encode(&frame).expect("valid frame");
        self.0
            .send(Message::Binary(bytes.into()))
            .await
            .expect("send node frame");
    }

    /// Next frame, or `None` once the engine ended the link.
    async fn next(&mut self) -> Option<Frame> {
        match frame(&mut self.0).await? {
            Message::Binary(bytes) => Some(node_wire::decode(&bytes).expect("valid frame")),
            Message::Close(_) => None,
            other => panic!("unexpected node message {other:?}"),
        }
    }

    /// Waits for `open` and answers `opened`; returns the stream id.
    async fn accept(&mut self) -> u64 {
        let open = self.next().await.expect("open");
        assert_eq!((open.kind.as_str(), open.text.as_str()), ("open", ""));
        assert!(open.id > 0 && open.data.is_empty(), "{open:?}");
        self.send(control("opened", open.id)).await;
        open.id
    }
}

/// A browser on the screen route.
struct Viewer(Ws);

impl Viewer {
    async fn open(addr: SocketAddr, node: i64, key: &str) -> Self {
        let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
            .await
            .expect("upgrade accepted");
        ws.send(media_open(key, MediaStream::Screen(node)))
            .await
            .expect("send opening");
        Self(ws)
    }

    async fn bytes(&mut self) -> Vec<u8> {
        match frame(&mut self.0).await {
            Some(Message::Binary(bytes)) => bytes.into(),
            other => panic!("expected bytes, got {other:?}"),
        }
    }

    async fn ready(&mut self) {
        assert_eq!(self.bytes().await, READY);
    }

    async fn send(&mut self, bytes: &[u8]) {
        self.0
            .send(Message::Binary(bytes.to_vec().into()))
            .await
            .expect("send bytes");
    }

    /// Expects an `Error` envelope with `code`, then a close frame.
    async fn refused(mut self, code: &str, close: u16) {
        let envelope = decode_envelope(&self.bytes().await).expect("valid envelope");
        assert_eq!(
            envelope.payload,
            Some(Payload::Error(v1::Error {
                code: code.to_owned()
            }))
        );
        self.closed(Some(close)).await;
    }

    /// Expects the connection to end, with close code `close` if given.
    async fn closed(mut self, close: Option<u16>) {
        match (frame(&mut self.0).await, close) {
            (Some(Message::Close(Some(frame))), Some(code)) => {
                assert_eq!(u16::from(frame.code), code);
            }
            (None | Some(Message::Close(_)), None) => {}
            (other, _) => panic!("expected a close, got {other:?}"),
        }
    }
}

/// A paired device and a paired node granted `scopes`.
async fn setup(harness: &Harness, scopes: u32) -> (Auth, Credentials, Credentials) {
    let auth = Auth::new(harness.pool.clone());
    let device = pair(&auth, Kind::Device, 1).await;
    let node = pair(&auth, Kind::Node, 2).await;
    nodes::grant(&harness.pool, node.id, scopes)
        .await
        .expect("grant scopes");
    (auth, device, node)
}

#[tokio::test]
async fn bytes_relay_between_viewer_and_node() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let (_auth, device, node) = setup(&harness, SCREEN).await;
    let (mut link, scopes) = MockNode::connect(addr, &node.key).await;
    assert_eq!(scopes, SCREEN);

    let mut viewer = Viewer::open(addr, node.id, &device.key).await;
    let id = link.accept().await;
    viewer.ready().await;

    link.send(rfb(id, GREETING)).await;
    assert_eq!(viewer.bytes().await, GREETING);
    viewer.send(GREETING).await;
    assert_eq!(link.next().await, Some(rfb(id, GREETING)));
    let big: Vec<u8> = (0..65_536_u32).map(|i| i.to_le_bytes()[0]).collect();
    viewer.send(&big).await;
    assert_eq!(link.next().await, Some(rfb(id, &big)));

    // Leaving the page closes the node stream.
    viewer.0.close(None).await.expect("close handshake");
    assert_eq!(link.next().await, Some(control("close", id)));

    // A new viewer gets a new stream; the node ending it closes the page.
    let mut viewer = Viewer::open(addr, node.id, &device.key).await;
    let next = link.accept().await;
    assert_ne!(next, id);
    viewer.ready().await;
    link.send(control("close", next)).await;
    viewer.closed(Some(NORMAL)).await;

    harness.finish().await;
}

#[tokio::test]
async fn screen_needs_a_device_and_the_screen_scope() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let (auth, device, node) = setup(&harness, SHELL | FILES).await;
    let (mut link, scopes) = MockNode::connect(addr, &node.key).await;
    assert_eq!(scopes, SHELL | FILES);

    assert_eq!(handshake(addr, "/rpc/media", &[]).await.err(), Some(400));
    assert_eq!(
        handshake(
            addr,
            "/rpc/media",
            &[(SEC_WEBSOCKET_PROTOCOL, "croffle.v1")]
        )
        .await
        .err(),
        Some(400)
    );

    Viewer::open(addr, node.id, &device.key)
        .await
        .refused("forbidden", POLICY)
        .await;
    Viewer::open(addr, node.id, &node.key)
        .await
        .refused("forbidden", POLICY)
        .await;
    Viewer::open(addr, node.id, &"0".repeat(64))
        .await
        .refused("unauthorized", POLICY)
        .await;
    // Only nodes have a screen.
    for target in [device.id, node.id + 1000] {
        Viewer::open(addr, target, &device.key)
            .await
            .refused("invalid", INVALID)
            .await;
    }

    for stream in [
        None,
        Some(MediaStream::Screen(0)),
        Some(MediaStream::Screen(-1)),
    ] {
        let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
            .await
            .expect("upgrade accepted");
        ws.send(unchecked_open(&device.key, stream))
            .await
            .expect("send");
        Viewer(ws).refused("invalid", INVALID).await;
    }
    // Legacy authentication cannot select a target on the new endpoint.
    let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
        .await
        .expect("upgrade accepted");
    let old = v1::Envelope {
        payload: Some(Payload::Authenticate(v1::Authenticate {
            key: device.key.clone(),
            cursor: 0,
        })),
    };
    ws.send(Message::Binary(
        croffle_proto::encode_envelope(&old)
            .expect("legacy frame")
            .into(),
    ))
    .await
    .expect("send");
    Viewer(ws).refused("invalid", INVALID).await;

    let valid = encode_media(&RpcMediaOpen {
        key: device.key.clone(),
        stream: Some(MediaStream::Screen(node.id)),
    })
    .expect("valid opening");
    // Unknown fields and a repeated stream selector are not canonical.
    for suffix in [[0x78, 0x01], [0x10, 0x01]] {
        let mut bytes = valid.clone();
        bytes.extend(suffix);
        let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
            .await
            .expect("upgrade accepted");
        ws.send(Message::Binary(bytes.into()))
            .await
            .expect("send malformed opening");
        Viewer(ws).refused("invalid", INVALID).await;
    }
    let mut ws = handshake(addr, "/rpc/media", &[(SEC_WEBSOCKET_PROTOCOL, PROTOCOL)])
        .await
        .expect("upgrade accepted");
    ws.send(Message::Text("not a typed opening".into()))
        .await
        .expect("send text");
    Viewer(ws).refused("invalid", INVALID).await;

    // The node never saw a request for its screen.
    assert!(
        tokio::time::timeout(Duration::from_millis(300), link.0.next())
            .await
            .is_err(),
        "no frame reached the node"
    );
    drop(link);

    // A granted node that is offline, or that refuses, cannot be watched.
    nodes::grant(&harness.pool, node.id, SCREEN)
        .await
        .expect("grant scopes");
    Viewer::open(addr, node.id, &device.key)
        .await
        .refused("unavailable", 1011)
        .await;
    let (mut link, _) = MockNode::connect(addr, &node.key).await;
    let viewer = Viewer::open(addr, node.id, &device.key).await;
    let open = link.next().await.expect("open");
    assert_eq!(open.kind, "open");
    link.send(control("close", open.id)).await;
    viewer.refused("unavailable", 1011).await;

    auth.revoke(device.id).await.expect("revoke device");
    Viewer::open(addr, node.id, &device.key)
        .await
        .refused("unauthorized", POLICY)
        .await;
    harness.finish().await;
}

#[tokio::test]
async fn revocation_and_withdrawn_grants_end_the_stream() {
    let harness = Harness::start().await;
    let addr = harness.addr();
    let (auth, device, node) = setup(&harness, SCREEN).await;

    let (mut link, _) = MockNode::connect(addr, &node.key).await;
    let mut viewer = Viewer::open(addr, node.id, &device.key).await;
    let id = link.accept().await;
    viewer.ready().await;
    auth.revoke(device.id).await.expect("revoke device");
    viewer.closed(Some(POLICY)).await;
    assert_eq!(link.next().await, Some(control("close", id)));

    let other = pair(&auth, Kind::Device, 3).await;
    let mut viewer = Viewer::open(addr, node.id, &other.key).await;
    link.accept().await;
    viewer.ready().await;
    nodes::grant(&harness.pool, node.id, SHELL)
        .await
        .expect("withdraw screen");
    // The engine drops the node link on a scope change; either way the
    // viewer ends promptly.
    viewer.closed(None).await;

    harness.finish().await;
}
