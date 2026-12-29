//! `/nodes`: which approved nodes the turn can reach and what they offer,
//! through [`Hub::approved`](crate::nodes::Hub::approved) and
//! [`Hub::tools`](crate::nodes::Hub::tools). Nothing
//! here runs an action, grants a scope, or shows a pending or revoked
//! node or one not open to the turn's bot; the only task a node receives is
//! an MCP `tools/list`. The engine's
//! default browser is no node: a `list` names it beside the nodes, as
//! `default_browser`, only while it is available.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::parse;
use crate::Fault;
use crate::node_wire::{BROWSER, FILES, MCP, SCREEN, SHELL};
use crate::nodes::Reach;

/// How the agent's `croffle` tool uses `/nodes`.
pub(super) const HELP: &str = "/nodes <JSON object> shows the nodes you may run actions on; it \
never runs anything. op is one of: \
{\"op\":\"list\",\"limit\"?:n,\"offset\"?:n} answers {\"nodes\":[{\"id\":n,\"online\":bool,\
\"granted\":[scope],\"effective\":[scope]}],\"next\":n|null,\"default_browser\"?:true}, \
approved nodes by id, limit 1 to \
100 (default 50), next is the offset for the rest; default_browser, there only while it is \
available, is your browser in Croffle itself, not a node: use it as /browser without an id; \
{\"op\":\"capabilities\",\"id\":n} asks the node which tools it offers and answers \
{\"id\":n,\"online\":bool,\"granted\":[scope],\"effective\":[scope],\"tools\":[tool]}. \
A scope is shell, files, screen, browser, or mcp. granted is what the user approved; effective is \
what the node's link may use now (granted and offered by the node), empty while offline. A tool is \
shell (/run), shell_start, shell_poll, and shell_stop (/job), read_file (/read), write_file \
(/write), computer (/computer inputs), computer_observe (/computer screen observations), or \
browser (/browser@<id>, your own browser there), within effective; none while offline. The mcp \
scope adds no tool here: MCP servers are used only through /mcp. The \
screen scope alone is not enough: /computer inputs need computer and observations need \
computer_observe in tools, which a node lists only when Computer Use is set up, so ask \
capabilities before using the screen. Observations are /computer {\"type\":\"screenshot\"}, \
{\"type\":\"list_windows\",\"app\"?:\"<name>\"}, \
{\"type\":\"get_window_state\",\"pid\":n,\"window_id\":n,\"screenshot\"?:false}, and \
{\"type\":\"zoom\",\"pid\":n,\"window_id\":n,\"x1\":n,\"y1\":n,\"x2\":n,\"y2\":n} (after a \
fresh get_window_state image of that window); screenshot, get_window_state, and zoom answer \
one image, get_window_state with \"screenshot\":false only text. \
An unknown, pending, or revoked id, or a node not open to you, is invalid; a node that does not \
answer properly is unavailable. Name a node in an action as /run@<id> <command>, /read@<id> <path>, \
/computer@<id> <JSON action>, /browser@<id> <JSON action>, and so on.";

/// Nodes a `list` answers by default.
const DEFAULT_LIMIT: i64 = 50;
/// Most nodes a `list` answers.
const MAX_LIMIT: i64 = 100;
/// Scope names, in answer order.
const SCOPES: [(&str, u32); 5] = [
    ("shell", SHELL),
    ("files", FILES),
    ("screen", SCREEN),
    ("browser", BROWSER),
    ("mcp", MCP),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capabilities {
    id: i64,
}

/// Runs one `/nodes` request. Faults: `Invalid` for a
/// malformed request, an unknown, pending, or revoked node, or one not open
/// to the turn's bot, and whatever [`Hub::tools`] answers.
pub(super) async fn execute(
    context: &super::Context<'_>,
    op: &str,
    request: Value,
) -> Result<Value, Fault> {
    match op {
        "list" => {
            let List { limit, offset } = parse(request)?;
            let limit = limit.unwrap_or(DEFAULT_LIMIT);
            let offset = offset.unwrap_or(0);
            if !(1..=MAX_LIMIT).contains(&limit) || offset < 0 {
                return Err(Fault::Invalid);
            }
            list(context, offset, limit).await
        }
        "capabilities" => {
            let Capabilities { id } = parse(request)?;
            let (reach, tools) = context.nodes.tools(context.pool, id, context.bot).await?;
            let mut answer = node(reach);
            answer.insert("tools".to_owned(), json!(tools));
            Ok(Value::Object(answer))
        }
        _ => Err(Fault::Invalid),
    }
}

/// Up to `limit` approved nodes open to the turn's bot from `offset`, the
/// offset of the rest, and whether the default browser is available, if it
/// is.
async fn list(context: &super::Context<'_>, offset: i64, limit: i64) -> Result<Value, Fault> {
    let mut nodes = context
        .nodes
        .approved(context.pool, context.bot, offset, limit + 1)
        .await?;
    let next = (nodes.len() > limit as usize).then(|| offset + limit);
    nodes.truncate(limit as usize);
    let nodes: Vec<Value> = nodes.into_iter().map(|reach| node(reach).into()).collect();
    let mut answer = json!({ "nodes": nodes, "next": next });
    if context.nodes.default_browser().await {
        answer["default_browser"] = true.into();
    }
    Ok(answer)
}

/// A node's `id`, `online`, `granted`, and `effective`.
fn node(reach: Reach) -> Map<String, Value> {
    let mut node = Map::new();
    node.insert("id".to_owned(), reach.id.into());
    node.insert("online".to_owned(), reach.online.into());
    node.insert("granted".to_owned(), json!(names(reach.granted)));
    node.insert("effective".to_owned(), json!(names(reach.effective)));
    node
}

/// The names of the scope bits in `scopes`.
fn names(scopes: u32) -> Vec<&'static str> {
    SCOPES
        .into_iter()
        .filter(|&(_, scope)| scopes & scope != 0)
        .map(|(name, _)| name)
        .collect()
}
