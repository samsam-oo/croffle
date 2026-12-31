//! Real typed RPC log client shared by the integration fixtures.
//!
//! Envelope payloads are only a convenient test-facing event/action union;
//! every byte sent to the engine uses the RPC frame codec.

use std::net::SocketAddr;
use std::time::Duration;

use croffle_engine::rpc::PROTOCOL;
use croffle_proto::v1::{self, RpcFrame, envelope::Payload, rpc_frame};
use croffle_proto::{decode_rpc, encode_rpc};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const WAIT: Duration = Duration::from_secs(30);
const CALL_MS: u32 = 180_000;
pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct Client {
    socket: Ws,
    next_id: u32,
    replay: Option<i64>,
    subscription: Option<u32>,
    device: Option<i64>,
    rooms: bool,
}

impl Client {
    pub fn from_ws(socket: Ws) -> Self {
        Self {
            socket,
            next_id: 1,
            replay: None,
            subscription: None,
            device: None,
            rooms: false,
        }
    }

    /// Subscribes to the entries of friend and group chats too.
    pub fn with_rooms(mut self) -> Self {
        self.rooms = true;
        self
    }

    pub async fn open(addr: SocketAddr) -> Self {
        let mut request = format!("ws://{addr}/rpc")
            .into_client_request()
            .expect("RPC request");
        request.headers_mut().insert(
            "sec-websocket-protocol",
            PROTOCOL.parse().expect("protocol"),
        );
        let (socket, _) = connect_async(request).await.expect("RPC upgrade");
        Self::from_ws(socket)
    }

    pub async fn connect(
        addr: SocketAddr,
        key: &str,
        cursor: i64,
    ) -> (Self, Vec<v1::Event>, v1::Ready) {
        Self::open(addr).await.authenticated(key, cursor).await
    }

    pub async fn authenticated(
        mut self,
        key: &str,
        cursor: i64,
    ) -> (Self, Vec<v1::Event>, v1::Ready) {
        self.send(Payload::Authenticate(v1::Authenticate {
            key: key.to_owned(),
            cursor,
        }))
        .await;
        let mut events = Vec::new();
        loop {
            match self.next().await {
                Payload::Event(event) => events.push(event),
                Payload::Ready(ready) => return (self, events, ready),
                other => panic!("unexpected replay response: {other:?}"),
            }
        }
    }

    pub async fn send(&mut self, payload: Payload) {
        let (id, timeout_ms, payload) = match payload {
            Payload::Authenticate(mut auth) => {
                self.replay = Some(auth.cursor);
                auth.cursor = 0;
                (0, 0, rpc_frame::Payload::Authenticate(auth))
            }
            Payload::Ping(ping) => (0, 0, rpc_frame::Payload::Ping(ping)),
            action @ (Payload::SendChat(_) | Payload::Decide(_)) => {
                self.start(action).await;
                return;
            }
            other => panic!("unsupported client action: {other:?}"),
        };
        self.send_rpc(id, timeout_ms, payload).await;
    }

    /// Starts a non-retriable action, returning its ID for transport cancellation.
    pub async fn start(&mut self, payload: Payload) -> u32 {
        let payload = match payload {
            Payload::SendChat(chat) => rpc_frame::Payload::SendChat(chat),
            Payload::Decide(decide) => rpc_frame::Payload::Decide(decide),
            other => panic!("unsupported action: {other:?}"),
        };
        let id = self.allocate();
        self.send_rpc(id, CALL_MS, payload).await;
        id
    }

    /// Cancels only the RPC waiter, not work already accepted by the engine.
    pub async fn cancel(&mut self, id: u32) {
        self.send_rpc(id, 0, rpc_frame::Payload::Cancel(v1::RpcCancel {}))
            .await;
    }

    /// Bypasses the canonical encoder to test malformed typed action fields.
    pub async fn send_unchecked(&mut self, payload: Payload) {
        let payload = match payload {
            Payload::SendChat(chat) => rpc_frame::Payload::SendChat(chat),
            Payload::Decide(decide) => rpc_frame::Payload::Decide(decide),
            other => panic!("unsupported unchecked action: {other:?}"),
        };
        let frame = RpcFrame {
            id: self.allocate(),
            timeout_ms: CALL_MS,
            payload: Some(payload),
        };
        self.raw(Message::Binary(
            prost::Message::encode_to_vec(&frame).into(),
        ))
        .await;
    }

    fn allocate(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = id.checked_add(1).expect("test call ID");
        id
    }

    async fn send_rpc(&mut self, id: u32, timeout_ms: u32, payload: rpc_frame::Payload) {
        let bytes = encode_rpc(&RpcFrame {
            id,
            timeout_ms,
            payload: Some(payload),
        })
        .expect("RPC request");
        self.raw(Message::Binary(bytes.into())).await;
    }

    pub async fn raw(&mut self, message: Message) {
        self.socket.send(message).await.expect("send frame");
    }

    pub async fn frame(&mut self) -> Option<Message> {
        tokio::time::timeout(WAIT, self.socket.next())
            .await
            .expect("frame in time")
            .and_then(Result::ok)
    }

    pub async fn next(&mut self) -> Payload {
        loop {
            match self.frame().await {
                Some(Message::Binary(bytes)) => {
                    let frame = decode_rpc(&bytes).expect("canonical RPC response");
                    assert_eq!(frame.timeout_ms, 0);
                    match frame.payload.expect("RPC payload") {
                        rpc_frame::Payload::Ready(ready) => {
                            assert_eq!(frame.id, 0);
                            self.device = Some(ready.device_id);
                            let after = self.replay.take().expect("authentication pending");
                            let id = self.allocate();
                            self.subscription = Some(id);
                            self.send_rpc(
                                id,
                                CALL_MS,
                                rpc_frame::Payload::Subscribe(v1::RpcSubscribe {
                                    after,
                                    recent: after == 0,
                                    rooms: self.rooms,
                                }),
                            )
                            .await;
                        }
                        rpc_frame::Payload::Subscribed(subscribed) => {
                            assert_eq!(Some(frame.id), self.subscription);
                            let ready = subscribed.ready.expect("snapshot capabilities");
                            assert_eq!(ready.cursor, subscribed.through);
                            assert_eq!(Some(ready.device_id), self.device);
                            return Payload::Ready(ready);
                        }
                        rpc_frame::Payload::Event(event) => {
                            assert_eq!(Some(frame.id), self.subscription);
                            return Payload::Event(event);
                        }
                        rpc_frame::Payload::Ping(ping) => {
                            assert_eq!(frame.id, 0);
                            return Payload::Ping(ping);
                        }
                        rpc_frame::Payload::Error(error) => return Payload::Error(error),
                        rpc_frame::Payload::Ok(_) => {}
                        rpc_frame::Payload::Changed(_) => {
                            assert_eq!(Some(frame.id), self.subscription)
                        }
                        other => panic!("unexpected log response: {other:?}"),
                    }
                }
                Some(Message::Ping(bytes)) => self.raw(Message::Pong(bytes)).await,
                Some(Message::Pong(_)) => {}
                other => panic!("expected binary RPC frame: {other:?}"),
            }
        }
    }

    pub async fn until(&mut self, last: impl Fn(&Payload) -> bool) -> Vec<Payload> {
        let mut frames = Vec::new();
        loop {
            let payload = self.next().await;
            let done = last(&payload);
            frames.push(payload);
            if done {
                return frames;
            }
        }
    }

    pub async fn refused(mut self, code: &str, close: u16) {
        assert_eq!(
            self.next().await,
            Payload::Error(v1::Error {
                code: code.to_owned()
            })
        );
        match self.frame().await {
            Some(Message::Close(Some(frame))) => assert_eq!(u16::from(frame.code), close),
            other => panic!("expected close: {other:?}"),
        }
    }

    pub async fn ended(mut self) {
        match self.frame().await {
            None | Some(Message::Close(_)) => {}
            other => panic!("expected end: {other:?}"),
        }
    }

    pub async fn settle(&mut self, nonce: u64) -> Vec<Payload> {
        let ping = Payload::Ping(v1::Ping { nonce });
        self.send(ping.clone()).await;
        let mut frames = self.until(|payload| *payload == ping).await;
        frames.pop();
        frames
    }

    pub async fn close(mut self) {
        self.socket.close(None).await.expect("close RPC");
    }
}
