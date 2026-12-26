use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{BOT, Failure, MAX_ANSWER, MAX_REQUEST, SESSION, SOCKET, TOKEN};

#[derive(Serialize)]
struct Command<'a> {
    bot: i64,
    session: i64,
    args: &'a [String],
    token: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Reply {
    Ok(String),
    Error(String),
}

pub(super) fn exchange(
    args: &[String],
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<String, Failure> {
    let socket = env(SOCKET).ok_or(Failure::Outside)?;
    let id = |name| {
        env(name)
            .and_then(|value| value.to_str()?.parse().ok())
            .ok_or(Failure::Outside)
    };
    let bot = id(BOT)?;
    let session = id(SESSION)?;
    let stream = {
        let secret = Zeroizing::new(env(TOKEN).ok_or(Failure::Outside)?.into_vec());
        let request = Command {
            bot,
            session,
            args,
            token: std::str::from_utf8(&secret).map_err(|_| Failure::Outside)?,
        };
        // A fixed buffer bounds JSON escaping and never leaves a credential
        // behind in a freed allocation. Erase it before waiting for approval.
        let mut frame = Zeroizing::new([0; MAX_REQUEST]);
        let mut rest = &mut frame[..];
        serde_json::to_writer(&mut rest, &request).map_err(|_| Failure::Usage)?;
        rest.write_all(b"\n").map_err(|_| Failure::Usage)?;
        let len = MAX_REQUEST - rest.len();
        send(socket, &frame[..len]).map_err(|_| Failure::Ended)?
    };
    answer(stream)
}

fn send(socket: OsString, frame: &[u8]) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    // A manual approval can take the rest of the turn.
    stream.set_read_timeout(Some(Duration::from_secs(3600)))?;
    stream.write_all(frame)?;
    stream.shutdown(Shutdown::Write)?;
    Ok(stream)
}

fn answer(stream: impl Read) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    let result = stream.take(MAX_ANSWER as u64 + 1).read_to_end(&mut bytes);
    // A peer closing a rejected request can reset after a complete reply.
    if bytes.len() > MAX_ANSWER || (result.is_err() && bytes.last() != Some(&b'\n')) {
        return Err(Failure::Ended);
    }
    match serde_json::from_slice(&bytes).map_err(|_| Failure::Ended)? {
        Reply::Ok(text) => Ok(text),
        Reply::Error(code) => {
            // Never print arbitrary error text from a socket, even a local one.
            const KNOWN: [&str; 6] = [
                "conflict",
                "forbidden",
                "invalid",
                "limited",
                "runaway",
                "unauthorized",
            ];
            let safe = KNOWN
                .into_iter()
                .find(|&s| s == code)
                .unwrap_or("unavailable");
            Err(Failure::Refused(safe))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_faults_and_ambiguous_replies_never_reach_output() {
        assert_eq!(
            answer(&br#"{"error":"forbidden\nprivate"}"#[..]),
            Err(Failure::Refused("unavailable"))
        );
        assert_eq!(
            answer(&br#"{"ok":"private","error":"forbidden"}"#[..]),
            Err(Failure::Ended)
        );
        assert_eq!(
            answer(&br#"{"error":"runaway"}"#[..]),
            Err(Failure::Refused("runaway"))
        );
    }
}
