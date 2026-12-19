//! HTTP/1.1 listener with explicit connection and header bounds.
//!
//! The engine sits behind the reverse proxy, which speaks HTTP/1.1 to it, so
//! only HTTP/1.1 is served. Header size and count, header read time, and the
//! number of open connections are bounded here because the stock axum server
//! does not expose those limits.
//!
//! Every request passes the [`IngressPolicy`] with the connection's peer
//! address before it reaches the router; admitted requests carry a
//! [`ClientAddr`](crate::ingress::ClientAddr) extension.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::{Service as _, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::http;
use crate::ingress::IngressPolicy;

/// Maximum number of simultaneously open client connections. Further
/// connections wait in the kernel backlog until one closes.
pub const MAX_CONNECTIONS: usize = 512;
/// Upper bound for the request line plus all headers, in bytes.
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum number of request headers.
pub const MAX_HEADERS: usize = 64;
/// Time a client has to send a complete request head.
pub const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Time open connections get to finish after shutdown starts.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

/// Serves `app` on `listener` until `shutdown` resolves, then stops
/// accepting and drains open connections for up to [`SHUTDOWN_GRACE`].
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
    let graceful = GracefulShutdown::new();
    let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut shutdown = std::pin::pin!(shutdown);

    loop {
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
        let connection = graceful.watch(builder.serve_connection(
            TokioIo::new(stream),
            admitting(service.clone(), Arc::clone(&ingress), peer),
        ));
        tokio::spawn(async move {
            if let Err(err) = connection.await {
                // Client-side protocol errors and resets are routine.
                tracing::debug!(error = %err, "connection closed with error");
            }
            drop(permit);
        });
    }

    drop(listener);
    if tokio::time::timeout(SHUTDOWN_GRACE, graceful.shutdown())
        .await
        .is_err()
    {
        tracing::warn!("shutdown grace period elapsed with connections still open");
    }
    Ok(())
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
    service_fn(move |mut request: Request<Incoming>| {
        let admitted = match ingress.admit(peer, request.headers_mut()) {
            Ok(client) => {
                request.extensions_mut().insert(client);
                Ok(inner.call(request))
            }
            Err(denial) => {
                // Same fields as the access log, plus the reason category;
                // never addresses or header values.
                tracing::info!(
                    http.method = http::method_label(request.method()),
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
