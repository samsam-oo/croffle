//! `croffle-engine healthcheck`: a minimal client for container health
//! checks in images without curl. It sends `GET /healthz` to the engine on
//! loopback and succeeds only on status 200.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Upper bound for the whole check.
pub const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_STATUS_LINE: usize = 256;
const REQUEST: &[u8] =
    b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nUser-Agent: croffle-engine-healthcheck\r\n\r\n";

/// Address to probe for a given listen address: wildcard listen addresses
/// are probed on the loopback address of the same family.
pub fn probe_addr(bind_addr: SocketAddr) -> SocketAddr {
    let ip = match bind_addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bind_addr.port())
}

/// Probes `/healthz` on `addr`.
pub async fn check(addr: SocketAddr) -> Result<(), HealthcheckError> {
    let status = tokio::time::timeout(TIMEOUT, fetch_status(addr))
        .await
        .map_err(|_| HealthcheckError::Timeout)??;
    if status == 200 {
        Ok(())
    } else {
        Err(HealthcheckError::Status(status))
    }
}

async fn fetch_status(addr: SocketAddr) -> Result<u16, HealthcheckError> {
    let mut stream = TcpStream::connect(addr)
        .await
        .map_err(|err| HealthcheckError::Connect(err.kind()))?;
    stream
        .write_all(REQUEST)
        .await
        .map_err(HealthcheckError::io)?;
    let mut buf = Vec::with_capacity(MAX_STATUS_LINE);
    let mut chunk = [0_u8; 128];
    while !buf.windows(2).any(|w| w == b"\r\n") && buf.len() < MAX_STATUS_LINE {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(HealthcheckError::io)?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read]);
    }
    parse_status_line(&buf).ok_or(HealthcheckError::Malformed)
}

/// Extracts the status code from `HTTP/1.1 NNN ...\r\n`.
fn parse_status_line(response: &[u8]) -> Option<u16> {
    let line_end = response.windows(2).position(|w| w == b"\r\n")?;
    let rest = response[..line_end].strip_prefix(b"HTTP/1.1 ")?;
    let (code, tail) = rest.split_at_checked(3)?;
    if !(tail.is_empty() || tail.starts_with(b" ")) || !code.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(code).ok()?.parse().ok()
}

/// Why a health check failed.
#[derive(Debug)]
pub enum HealthcheckError {
    Connect(io::ErrorKind),
    Io(io::ErrorKind),
    Timeout,
    Malformed,
    Status(u16),
}

impl HealthcheckError {
    fn io(err: io::Error) -> Self {
        Self::Io(err.kind())
    }
}

impl fmt::Display for HealthcheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(kind) => write!(f, "cannot connect to the engine: {kind}"),
            Self::Io(kind) => write!(f, "connection error: {kind}"),
            Self::Timeout => write!(f, "no response within {}s", TIMEOUT.as_secs()),
            Self::Malformed => write!(f, "malformed response"),
            Self::Status(status) => write!(f, "unhealthy: HTTP status {status}"),
        }
    }
}

impl std::error::Error for HealthcheckError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_addresses_probe_loopback() {
        let cases = [
            ("0.0.0.0:3000", "127.0.0.1:3000"),
            ("[::]:3000", "[::1]:3000"),
            ("127.0.0.1:4000", "127.0.0.1:4000"),
            ("192.0.2.10:3000", "192.0.2.10:3000"),
        ];
        for (bind, probe) in cases {
            let bind: SocketAddr = bind.parse().expect("test address literal is valid");
            let probe: SocketAddr = probe.parse().expect("test address literal is valid");
            assert_eq!(probe_addr(bind), probe);
        }
    }

    #[test]
    fn parses_status_lines() {
        assert_eq!(parse_status_line(b"HTTP/1.1 200 OK\r\n"), Some(200));
        assert_eq!(
            parse_status_line(b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n"),
            Some(503)
        );
        assert_eq!(parse_status_line(b"HTTP/1.1 204\r\n"), Some(204));
        assert_eq!(parse_status_line(b"HTTP/1.1 200 OK"), None);
        assert_eq!(parse_status_line(b"HTTP/1.0 200 OK\r\n"), None);
        assert_eq!(parse_status_line(b"HTTP/1.1 2x0 OK\r\n"), None);
        assert_eq!(parse_status_line(b"HTTP/1.1 2000 OK\r\n"), None);
        assert_eq!(parse_status_line(b"HTTP/1.1 20\r\n"), None);
        assert_eq!(parse_status_line(b""), None);
    }
}
