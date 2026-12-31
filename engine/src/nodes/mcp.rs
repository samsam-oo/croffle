//! MCP servers that a paired node calls for the engine: a Streamable HTTP
//! endpoint only that computer reaches, or a program it starts for stdio.
//!
//! The engine names a server as a user registered it (see [`crate::mcp`]):
//! by its URL, `http(s)://…` or `stdio://<alias>`, or by the program and
//! arguments to start. Whether the node calls a URL is up to its own
//! operator's settings; which program an alias starts never crosses the
//! link. Every request needs an active node with the [`MCP`] scope, and for
//! a program and arguments with [`DIRECT`], granted and offered, and a
//! request of a bot also needs a node that this bot may use. Nothing here
//! falls back to the engine or another node, and nothing is sent twice.
//!
//! Three JSON-RPC methods of croffle's own run as ordinary `task` frames,
//! beside the node's tools and never among them:
//!
//! - `croffle/mcp.list` `{}` answers `{"stdio":["alias",…]}`.
//! - `croffle/mcp.open` `{"url"}` or `{"stdio":{"command","args"}}`
//!   connects, or starts the program, finishes the MCP handshake, and
//!   answers `{}`. The node keeps the session for a short time under the
//!   task's ID, on this link only.
//! - `croffle/mcp.request` `{"session","method","params"}` uses that session
//!   up for one `tools/list` or `tools/call` and answers the server's raw
//!   result object. Only this answer may come as an `mcp_result` frame.
//!
//! Error codes: -32602 is `Invalid`, -32001 `Forbidden`, -32002 `Limited`,
//! -32003 `Unauthorized`, any other `Unavailable`; messages are dropped.
//!
//! `GET /api/mcp/nodes/{id}` answers a device the aliases of one node as
//! `{"stdio":["alias",…]}`, whichever bots may use the node: a user reads
//! them to register a server.

use std::time::Duration;

use crate::db::PgPool;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Answer, Hub, Reply, TASK_TIMEOUT};
use crate::auth::{Auth, Kind};
use crate::http;
use crate::mcp::Server;
use crate::node_wire::{MCP, SHELL};
use crate::services::Services;
use crate::{Fault, api, guard, settings};

/// Time a node has to answer its aliases, which it knows without asking
/// anyone.
const CATALOG_TIMEOUT: Duration = Duration::from_secs(5);
/// Time for a `tools/list` answer.
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
/// Time for a `tools/call` answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(300);
/// Scopes a server registered with its program and arguments needs: any
/// device could otherwise run a program on a node without [`SHELL`].
const DIRECT: u32 = MCP | SHELL;
/// Most aliases a node may have.
const MAX_ALIASES: usize = 32;

/// The stdio servers of one node, by alias.
#[derive(Deserialize, Serialize)]
struct Catalog {
    stdio: Vec<String>,
}

/// `GET /api/mcp/nodes/{id}`.
pub(crate) async fn catalog(
    State(state): State<Services>,
    node: Result<Path<i64>, PathRejection>,
    headers: HeaderMap,
) -> Response {
    let read = async {
        let device = api::device(&state, &headers).await?;
        let Path(node) = node.map_err(|_| Fault::Invalid)?;
        state.nodes.mcp_stdio(&state.pool, device, node).await
    };
    match read.await {
        Ok(stdio) => api::respond(StatusCode::OK, &Catalog { stdio }),
        Err(fault) => http::fault(fault),
    }
}

impl Hub {
    /// The aliases of the stdio servers `node` offers, for the active
    /// `device`; both, and the link that answered, are confirmed again
    /// before this answers.
    ///
    /// Faults: `Unauthorized` for an inactive device, `Invalid` for an
    /// unknown, revoked, or non-node ID, `Forbidden` when the node's grant
    /// or link lacks [`MCP`], `Limited` at
    /// [`MAX_MCP_TASKS`](super::MAX_MCP_TASKS), and `Unavailable` when the
    /// node is offline, disconnects, does not answer in time, or answers
    /// anything but distinct, well-formed aliases.
    pub async fn mcp_stdio(
        &self,
        pool: &PgPool,
        device: i64,
        node: i64,
    ) -> Result<Vec<String>, Fault> {
        let auth = Auth::new(pool.clone());
        auth.check(device, Kind::Device).await?;
        self.allowed(pool, node, MCP).await?;
        let (sent, _) = self
            .send(node, MCP, "croffle/mcp.list", Some(json!({})))
            .await?;
        let answer = sent.answer(CATALOG_TIMEOUT).await?;
        let conn = answer.conn;
        let stdio = aliases(result(answer)?)?;
        auth.check(device, Kind::Device).await?;
        self.allowed(pool, node, MCP).await?;
        self.current(node, conn, MCP)?;
        Ok(stdio)
    }

    /// The raw result of `method` (`tools/list` or `tools/call`) with
    /// `params` (an object, or null for none) at `server`, called for `bot`
    /// by the node that `server` names, in a session of its own. `authorize`
    /// is awaited once, after the handshake and right before the request is
    /// sent; its error is returned and the request is not sent. The request
    /// goes only over the link that opened the session, and its result is
    /// released only while that is still the node's link. The scopes,
    /// [`MCP`] or [`DIRECT`], are checked in the grant and on the link, and
    /// `bot` against the bots the node is for, before the session is
    /// opened, before the request, and before the release. Nothing is ever
    /// retried.
    ///
    /// Faults: `Invalid` for a `server` without a node; `Forbidden` when the
    /// node was revoked or is not for `bot`, its grant or link lacks a
    /// scope, or the node does not allow `server`; `Limited` at
    /// [`MAX_MCP_TASKS`](super::MAX_MCP_TASKS) or the node's own limit of
    /// sessions; `Unavailable` when the node is offline, disconnects,
    /// answers malformed, or not in time; and what else the node reports of
    /// the server.
    pub(crate) async fn mcp_request(
        &self,
        pool: &PgPool,
        bot: i64,
        server: &Server,
        method: &str,
        params: Value,
        authorize: impl Future<Output = Result<(), Fault>> + Send,
    ) -> Result<Value, Fault> {
        let limit = match method {
            "tools/list" => LIST_TIMEOUT,
            "tools/call" => CALL_TIMEOUT,
            _ => return Err(Fault::Invalid),
        };
        let node = server.node_id.ok_or(Fault::Invalid)?;
        let (scope, target) = match &server.stdio {
            Some(stdio) => (DIRECT, json!({ "stdio": stdio })),
            None => (MCP, json!({ "url": server.url })),
        };
        self.calls_mcp(pool, node, scope, bot).await?;
        let (sent, _) = self
            .send(node, scope, "croffle/mcp.open", Some(target))
            .await?;
        let opened = sent.answer(TASK_TIMEOUT).await?;
        let (session, conn) = (opened.id, opened.conn);
        result(opened)?;
        authorize.await?;
        self.calls_mcp(pool, node, scope, bot).await?;
        let request = json!({ "session": session, "method": method, "params": params });
        let (sent, _) = self
            .send_on(
                node,
                Some(conn),
                scope,
                "croffle/mcp.request",
                Some(request),
            )
            .await?;
        let result = result(sent.answer(limit).await?)?;
        self.calls_mcp(pool, node, scope, bot).await?;
        self.current(node, conn, scope)?;
        Ok(result)
    }

    /// `Ok` while `node` is active, granted `scope`, and for `bot`, else
    /// `Forbidden`: a registration outlives its node, so the request naming
    /// it was valid.
    async fn calls_mcp(&self, pool: &PgPool, node: i64, scope: u32, bot: i64) -> Result<(), Fault> {
        self.allowed_for(pool, node, scope, bot)
            .await
            .map_err(|fault| match fault {
                Fault::Invalid => Fault::Forbidden,
                other => other,
            })
    }
}

/// The result object of `answer`, which must carry no data.
fn result(answer: Answer) -> Result<Value, Fault> {
    let (id, text) = answer.plain()?;
    let reply: Reply<Value> = serde_json::from_str(&text).map_err(|_| Fault::Unavailable)?;
    if reply.jsonrpc != "2.0" || reply.id != id {
        return Err(Fault::Unavailable);
    }
    match (reply.result, reply.error) {
        (Some(result @ Value::Object(_)), None) => Ok(result),
        (None, Some(error)) => Err(match error.code {
            -32602 => Fault::Invalid,
            -32001 => Fault::Forbidden,
            -32002 => Fault::Limited,
            -32003 => Fault::Unauthorized,
            _ => Fault::Unavailable,
        }),
        _ => Err(Fault::Unavailable),
    }
}

/// The aliases of a `croffle/mcp.list` `result`: at most [`MAX_ALIASES`],
/// distinct, each one a registration may name and not credential-shaped;
/// `Unavailable` otherwise.
fn aliases(result: Value) -> Result<Vec<String>, Fault> {
    let Catalog { stdio } = serde_json::from_value(result).map_err(|_| Fault::Unavailable)?;
    let valid = stdio.len() <= MAX_ALIASES
        && stdio.iter().enumerate().all(|(index, alias)| {
            settings::mcp_node_url(&format!("stdio://{alias}")).is_ok()
                && guard::check(alias).is_ok()
                && !stdio[..index].contains(alias)
        });
    if valid {
        Ok(stdio)
    } else {
        Err(Fault::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(text: String, data: Vec<u8>) -> Answer {
        Answer {
            id: 7,
            node: 1,
            conn: 2,
            text,
            data,
        }
    }

    #[test]
    fn node_errors_become_faults_and_malformed_answers_are_unavailable() {
        let of = |reply: Value| result(answer(reply.to_string(), Vec::new()));
        assert_eq!(
            of(json!({ "jsonrpc": "2.0", "id": 7, "result": { "tools": [] } })),
            Ok(json!({ "tools": [] }))
        );
        for (code, fault) in [
            (-32602, Fault::Invalid),
            (-32001, Fault::Forbidden),
            (-32002, Fault::Limited),
            (-32003, Fault::Unauthorized),
            (-32000, Fault::Unavailable),
            (-32601, Fault::Unavailable),
        ] {
            let error = json!({ "code": code, "message": "x" });
            assert_eq!(
                of(json!({ "jsonrpc": "2.0", "id": 7, "error": error })),
                Err(fault),
                "{code}"
            );
        }
        for reply in [
            json!({ "jsonrpc": "2.0", "id": 8, "result": {} }),
            json!({ "jsonrpc": "1.0", "id": 7, "result": {} }),
            json!({ "jsonrpc": "2.0", "id": 7, "result": [] }),
            json!({ "jsonrpc": "2.0", "id": 7, "result": null }),
            json!({ "jsonrpc": "2.0", "id": 7 }),
            json!({ "jsonrpc": "2.0", "id": 7, "result": {}, "error": { "code": -32001 } }),
        ] {
            assert_eq!(of(reply.clone()), Err(Fault::Unavailable), "{reply}");
        }
        let whole = json!({ "jsonrpc": "2.0", "id": 7, "result": {} }).to_string();
        assert_eq!(result(answer(whole, vec![1])), Err(Fault::Unavailable));
    }

    #[test]
    fn only_distinct_well_formed_aliases_are_shown() {
        let of = |stdio: Value| aliases(json!({ "stdio": stdio }));
        assert_eq!(of(json!([])), Ok(vec![]));
        assert_eq!(
            of(json!(["figma", "0_a-b"])),
            Ok(vec!["figma".to_owned(), "0_a-b".to_owned()])
        );
        let many: Vec<String> = (0..=MAX_ALIASES).map(|n| format!("a{n}")).collect();
        assert!(of(json!(many[1..])).is_ok());
        let credential = format!("sk-{}-{}", "proj", "ab1".repeat(14));
        for bad in [
            json!(many),
            json!(["figma", "figma"]),
            json!([""]),
            json!(["Figma"]),
            json!(["-a"]),
            json!(["a/b"]),
            json!(["a\n"]),
            json!(["a".repeat(65)]),
            json!([credential]),
            json!([1]),
            json!("figma"),
            json!(null),
        ] {
            assert_eq!(of(bad.clone()), Err(Fault::Unavailable), "{bad}");
        }
        assert_eq!(aliases(json!({})), Err(Fault::Unavailable));
    }
}
