//! HTTP/1.1 listener with explicit connection and header bounds.
//!
//! The engine sits behind the reverse proxy, which speaks HTTP/1.1 to it, so
//! only HTTP/1.1 is served. Header size and count, header read time, and the
//! number of open connections are bounded here because the stock axum server
//! does not expose those limits.
//!
//! Every request passes the [`IngressPolicy`] with the connection's peer
//! address before it reaches the router; admitted requests carry a
//! [`ClientAddr`](crate::ingress::ClientAddr) extension. Connections may be
//! upgraded (`GET /ws`); an upgraded connection keeps counting toward
//! [`MAX_CONNECTIONS`] until it closes.

use std::io;
use std::net::IpAddr;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::{Service as _, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;

use crate::http;
use crate::ingress::IngressPolicy;

/// Maximum number of simultaneously open client connections, including
/// upgraded WebSocket connections. Further connections wait in the kernel
/// backlog until one closes.
pub const MAX_CONNECTIONS: usize = 512;
/// Upper bound for the request line plus all headers, in bytes.
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum number of request headers.
pub const MAX_HEADERS: usize = 64;
/// Time a client has to send a complete request head.
pub const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Shared bound for finishing HTTP and reconnecting upgraded connections.
pub const SHUTDOWN_GRACE: Duration = crate::drain::CLOSE_GRACE;

const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

/// Serves `app` on `listener` until `shutdown` resolves, then stops
/// accepting and drains open HTTP connections for up to [`SHUTDOWN_GRACE`].
/// Requests `ingress` denies get a fixed `403` and never reach `app`.
pub async fn serve(
    listener: TcpListener,
    app: Router,
    ingress: IngressPolicy,
    shutdown: impl Future<Output = ()> + Send,
) -> io::Result<()> {
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_READ_TIMEOUT)
        .max_header_size(MAX_HEADER_BYTES)
        .max_headers(MAX_HEADERS)
        .max_buf_size(MAX_HEADER_BYTES.max(8192));
    let service = TowerToHyperService::new(app);
    let ingress = Arc::new(ingress);
    let (stopping, stop) = watch::channel(false);
    let mut connections = JoinSet::new();
    let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut shutdown = pin!(shutdown);

    loop {
        while connections.try_join_next().is_some() {}
        let permit = tokio::select! {
            () = &mut shutdown => break,
            permit = Arc::clone(&permits).acquire_owned() => {
                permit.map_err(|_| io::Error::other("connection limiter closed"))?
            }
        };
        let (stream, peer) = tokio::select! {
            () = &mut shutdown => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => (stream, peer.ip()),
                Err(err) => {
                    // Typically descriptor exhaustion; back off instead of
                    // spinning. The peer address is not logged.
                    tracing::warn!(error.kind = %err.kind(), "accept failed");
                    tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await;
                    continue;
                }
            },
        };
        if let Err(err) = stream.set_nodelay(true) {
            tracing::debug!(error.kind = %err.kind(), "set_nodelay failed");
        }
        // The permit travels with the stream, so it is released only when
        // the connection, or the WebSocket it was upgraded to, is closed.
        let connection = builder
            .serve_connection(
                TokioIo::new(Counted {
                    stream,
                    _permit: permit,
                }),
                admitting(service.clone(), Arc::clone(&ingress), peer),
            )
            .with_upgrades();
        let mut stop = stop.clone();
        connections.spawn(async move {
            let mut connection = pin!(connection);
            let finished = tokio::select! {
                result = connection.as_mut() => Some(result),
                _ = stop.wait_for(|stopping| *stopping) => None,
            };
            let result = match finished {
                Some(result) => result,
                None => {
                    connection.as_mut().graceful_shutdown();
                    connection.await
                }
            };
            if let Err(err) = result {
                // Client-side protocol errors and resets are routine.
                tracing::debug!(error = %err, "connection closed with error");
            }
        });
    }

    drop(listener);
    stopping.send_replace(true);
    let drained = async {
        while connections.join_next().await.is_some() {}
        // Upgrades leave the JoinSet, but retain their connection permits.
        // Wait for their close frames under the same deadline as HTTP.
        let _ = permits.acquire_many(MAX_CONNECTIONS as u32).await;
    };
    if tokio::time::timeout(SHUTDOWN_GRACE, drained).await.is_err() {
        tracing::warn!("shutdown grace period elapsed with connections still open");
    }
    // Dropping the set aborts connections that outlived the grace period.
    Ok(())
}

/// A client connection that holds one of the [`MAX_CONNECTIONS`] permits
/// for as long as it is open.
struct Counted {
    stream: TcpStream,
    _permit: OwnedSemaphorePermit,
}

impl AsyncRead for Counted {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write(cx, buf)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().stream).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }
}

/// Wraps one connection's service: each request is admitted by `ingress`
/// for `peer` and gets its [`ClientAddr`](crate::ingress::ClientAddr)
/// extension, or is answered with `403` without reaching `inner`.
fn admitting(
    inner: TowerToHyperService<Router>,
    ingress: Arc<IngressPolicy>,
    peer: IpAddr,
) -> impl hyper::service::Service<
    Request<Incoming>,
    Response = axum::response::Response,
    Error = std::convert::Infallible,
    Future: Send + 'static,
> {
    service_fn(move |request: Request<Incoming>| {
        let (mut parts, body) = request.into_parts();
        let admitted = match ingress.admit(peer, &parts.method, &parts.uri, &mut parts.headers) {
            Ok(client) => {
                parts.extensions.insert(client);
                Ok(inner.call(Request::from_parts(parts, body)))
            }
            Err(denial) => {
                // Same fields as the access log, plus the reason category;
                // never addresses or header values.
                tracing::info!(
                    http.method = http::method_label(&parts.method),
                    http.route = "<denied>",
                    http.status = 403_u16,
                    ingress.denial = denial.as_str(),
                    latency_ms = 0_u64,
                    "request"
                );
                Err(())
            }
        };
        async move {
            match admitted {
                Ok(routed) => routed.await,
                Err(()) => Ok(http::forbidden()),
            }
        }
    })
}
