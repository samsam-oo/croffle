//! What a tool call uses, by which a turn decides which of its calls may run
//! at the same time.
//!
//! An [`Access`] is a set of lanes, each used shared or alone. Two calls
//! conflict when they share a lane and either wants it alone; the turn then
//! runs the later one after the earlier one ended.
//!
//! - Shared: what only reads. `/read`, `/recent`, a `/run` that
//!   [`shell::reads`], and the reading operations of every JSON verb.
//! - Alone, by what it may change: the node of any other `/run`, of `/write`,
//!   and of `/job` `start` and `stop`; the screen of `/computer` and the
//!   browser of `/browser`, looks included, since [`Focus`] follows them in
//!   order; the platform of a channel message; the notes of `/doc` and
//!   `/thread`; `/task`, `/schedule`, `/skill`, `/bots`, and `/friends` each
//!   for itself; and the service of an `/mcp` call, unless the turn found
//!   its server saying that this tool only reads.
//! - The whole turn: `/manage`, `/images`, `/secrets`, `/room`, and whatever
//!   is unknown or malformed here.
//!
//! A node or screen that is not named is every one: which it is, is settled
//! only when the call runs. The same holds for the `/job` `list` and `read`
//! of jobs that may be on any node.
//!
//! This only orders calls and leans to one after the other. It allows
//! nothing: each call still passes every check, approval, grant, and guard.
//! Nor does it refuse anything; a malformed call is refused when it runs.
//!
//! A node also takes only so many tasks at a time, so calls that conflict
//! with nothing still wait while [`MAX_SHARED`] others may use the same node
//! or any MCP server ([`Access::crowds`]).

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::Value;

use super::{Focus, browser, images, recent, room, shell};
use crate::nodes::MAX_TASKS;
use crate::nodes::browser::Target;
use crate::risk::{self, Op};

/// Most calls of one turn on one node, or at MCP servers, at once: one less
/// than a node takes, so that a turn alone never fills it.
pub const MAX_SHARED: usize = MAX_TASKS - 1;

/// What one call uses.
#[derive(Debug, PartialEq, Eq)]
pub enum Access {
    /// Everything: no other call runs beside it.
    Turn,
    Lanes(Vec<Use>),
}

/// How a call uses one lane.
#[derive(Debug, PartialEq, Eq)]
pub struct Use {
    lane: Lane,
    /// Whether no other call may use it meanwhile.
    alone: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Lane {
    /// Files and commands of a node; `None` for whichever it turns out to be.
    Node(Option<i64>),
    /// The desktop of a node; `None` as above.
    Screen(Option<i64>),
    Browser(Target),
    /// A channel platform.
    Platform(&'static str),
    /// What one JSON verb keeps.
    Verb(&'static str),
    /// An MCP server or connected account by its ID.
    Service(String),
}

impl Lane {
    fn meets(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Node(one), Self::Node(two)) | (Self::Screen(one), Self::Screen(two)) => {
                one.is_none() || two.is_none() || one == two
            }
            _ => self == other,
        }
    }

    /// Whether both may take tasks of one node. The node of an MCP server is
    /// not known here, and it counts those tasks apart.
    fn crowds(&self, other: &Self) -> bool {
        match (self.node(), other.node()) {
            (Some(one), Some(two)) => one.is_none() || two.is_none() || one == two,
            _ => matches!((self, other), (Self::Service(_), Self::Service(_))),
        }
    }

    /// The node it takes tasks of, `Some(None)` for one not named.
    fn node(&self) -> Option<Option<i64>> {
        match self {
            Self::Node(node) | Self::Screen(node) => Some(*node),
            Self::Browser(Target::Node(node)) => Some(Some(*node)),
            _ => None,
        }
    }
}

/// The fields of a JSON request that tell what it uses.
#[derive(Deserialize)]
struct Request<'a> {
    #[serde(borrow)]
    op: Cow<'a, str>,
    /// The node of `/nodes` or the service of `/mcp`.
    #[serde(default)]
    id: Value,
    /// The tool of an `/mcp` call.
    #[serde(borrow)]
    name: Option<Cow<'a, str>>,
    /// The node of a `/job`.
    node: Option<i64>,
    /// The files of an upload.
    #[serde(default)]
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    node: Option<i64>,
}

impl Access {
    /// What the action text of a call uses; `focus` is that of its turn.
    /// Reads it by the parsers and in the order of [`super::execute`].
    pub fn of(action: &str, focus: &Focus) -> Self {
        let used = match action.split_once(char::is_whitespace) {
            Some((
                verb @ ("/doc" | "/thread" | "/history" | "/files" | "/task" | "/schedule"
                | "/skill" | "/nodes" | "/bots" | "/notify" | "/friends" | "/mcp"
                | "/discord" | "/slack" | "/webhook" | "/job"),
                body,
            )) => structured(verb, body, focus),
            Some(("/manage" | "/secrets", _)) => None,
            _ => plain(action),
        };
        used.map_or(Self::Turn, Self::Lanes)
    }

    /// A call not known to be safe to repeat after a question.
    pub fn exclusive(&self) -> bool {
        match self {
            Self::Turn => true,
            Self::Lanes(uses) => uses.iter().any(|lane| lane.alone),
        }
    }

    /// Whether the two may not run at the same time.
    pub fn conflicts(&self, other: &Self) -> bool {
        self.any(other, true, |one, two| {
            (one.alone || two.alone) && one.lane.meets(&two.lane)
        })
    }

    /// Whether the two may take tasks of the same node or MCP server.
    pub fn crowds(&self, other: &Self) -> bool {
        self.any(other, false, |one, two| one.lane.crowds(&two.lane))
    }

    fn any(&self, other: &Self, turn: bool, meet: impl Fn(&Use, &Use) -> bool) -> bool {
        match (self, other) {
            (Self::Lanes(one), Self::Lanes(two)) => {
                one.iter().any(|one| two.iter().any(|two| meet(one, two)))
            }
            _ => turn,
        }
    }
}

fn shared(lane: Lane) -> Use {
    Use { lane, alone: false }
}

fn alone(lane: Lane) -> Use {
    Use { lane, alone: true }
}

/// The lanes of an action that is no JSON request with an operation; `None`
/// for the whole turn.
fn plain(action: &str) -> Option<Vec<Use>> {
    if images::split(action).is_some() || room::call(action).is_some() {
        return None;
    }
    if let Some((node, _)) = browser::split(action) {
        let target = node.map_or(Ok(Target::Default), browser::selector).ok()?;
        return Some(vec![alone(Lane::Browser(target))]);
    }
    if let Some(platform) = recent(action) {
        return Some(vec![shared(Lane::Platform(platform))]);
    }
    let request = risk::parse(action).ok()??;
    let node = Lane::Node(request.node);
    Some(vec![match request.op {
        Op::Read { .. } => shared(node),
        Op::Run { command } if shell::reads(command) => shared(node),
        Op::Run { .. } | Op::Write { .. } => alone(node),
        Op::Computer { .. } => alone(Lane::Screen(request.node)),
        Op::Say { platform, .. } | Op::React { platform, .. } => {
            alone(Lane::Platform(known(platform)?))
        }
    }])
}

fn known(platform: &str) -> Option<&'static str> {
    risk::PLATFORMS.into_iter().find(|known| *known == platform)
}

/// The lanes of the JSON request `body` of `verb`; `None` for the whole turn.
fn structured(verb: &str, body: &str, focus: &Focus) -> Option<Vec<Use>> {
    let request: Request<'_> = serde_json::from_str(body).ok()?;
    let op = &*request.op;
    // The lane, and the operations that only read.
    let (lane, reads): (Lane, &[&str]) = match verb {
        "/doc" => (
            Lane::Verb("/doc"),
            &["context", "read", "search", "history"],
        ),
        "/thread" => (Lane::Verb("/doc"), &["read"]),
        "/history" => (Lane::Verb("/history"), &["search", "read", "recall"]),
        "/files" => (Lane::Verb("/files"), &["list", "read"]),
        "/task" => (Lane::Verb("/task"), &["list", "read"]),
        "/schedule" => (Lane::Verb("/schedule"), &["now", "list"]),
        "/skill" => (Lane::Verb("/skill"), &["list", "read"]),
        "/bots" => (Lane::Verb("/bots"), &["list", "status"]),
        "/friends" => (Lane::Verb("/friends"), &["list"]),
        // This one asks the node itself.
        "/nodes" if op == "capabilities" => (Lane::Node(request.id.as_i64()), &["capabilities"]),
        "/nodes" => (Lane::Verb("/nodes"), &["list"]),
        "/discord" | "/slack" => (
            Lane::Platform(known(&verb[1..])?),
            &[
                "connections",
                "channels",
                "recent",
                "history",
                "thread",
                "message",
                "around",
                "search",
                "attachments",
                "read_file",
                "info",
                "permissions",
            ],
        ),
        "/webhook" => (Lane::Platform("webhook"), &["connections"]),
        // A query reads what the engine holds, not the service.
        "/mcp" if matches!(op, "list" | "query") => (Lane::Verb("/mcp"), &["list", "query"]),
        "/mcp" => {
            let id = request.id.as_str()?;
            let reads = match op {
                "tools" => true,
                "call" => focus.catalogs.reads(id, request.name.as_deref()?),
                _ => return None,
            };
            let lane = Lane::Service(id.to_owned());
            return Some(vec![Use {
                lane,
                alone: !reads,
            }]);
        }
        "/job" if matches!(op, "start" | "stop" | "list" | "read") => {
            (Lane::Node(request.node), &["list", "read"])
        }
        _ => return None,
    };
    let mut used = vec![Use {
        lane,
        alone: !reads.contains(&op),
    }];
    let files = request.files.iter().filter_map(|file| file.node);
    used.extend(files.map(|node| shared(Lane::Node(Some(node)))));
    Some(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(action: &str) -> Access {
        Access::of(action, &Focus::default())
    }

    #[track_caller]
    fn overlap(one: &str, two: &str) {
        assert!(!of(one).conflicts(&of(two)), "{one:?} beside {two:?}");
        assert!(!of(two).conflicts(&of(one)), "{two:?} beside {one:?}");
    }

    #[track_caller]
    fn wait(one: &str, two: &str) {
        assert!(of(one).conflicts(&of(two)), "{one:?} then {two:?}");
        assert!(of(two).conflicts(&of(one)), "{two:?} then {one:?}");
    }

    const READS: [&str; 19] = [
        "/read@3 a.txt",
        "/read a.txt",
        "/run@3 git status --short",
        "/run rg TODO src",
        "/recent slack",
        r#"/doc {"op":"search","q":"tea"}"#,
        r#"/thread {"op":"read"}"#,
        r#"/history {"op":"recall","q":"tea"}"#,
        r#"/files {"op":"read","id":"42/0"}"#,
        r#"/task {"op":"list"}"#,
        r#"/schedule {"op":"now"}"#,
        r#"/skill {"op":"read","name":"ask"}"#,
        r#"/bots {"op":"status","id":4}"#,
        r#"/nodes {"op":"capabilities","id":3}"#,
        r#"/slack {"op":"history","channel":"C1"}"#,
        r#"/mcp {"op":"tools","id":"a","query":"list issues"}"#,
        r#"/mcp {"op":"query","result":"r3-4f1a","query":"items[0:20]"}"#,
        r#"/job {"op":"list"}"#,
        r#"/job {"op":"read","id":7}"#,
    ];

    #[test]
    fn reads_overlap_each_other() {
        for one in READS {
            for two in READS {
                overlap(one, two);
            }
        }
    }

    #[test]
    fn a_change_waits_for_what_reads_the_same_thing() {
        for (change, read) in [
            ("/write@3 a.txt\nx", "/read@3 b.txt"),
            ("/run@3 cargo test", "/run@3 git diff"),
            ("/say slack hi", "/recent slack"),
            ("/react slack 1.2 eyes", r#"/slack {"op":"recent"}"#),
            (
                r#"/doc {"op":"edit","id":1}"#,
                r#"/doc {"op":"read","id":1}"#,
            ),
            (r#"/thread {"op":"write"}"#, r#"/doc {"op":"context"}"#),
            (r#"/task {"op":"create"}"#, r#"/task {"op":"list"}"#),
            (
                r#"/schedule {"op":"cancel","id":1}"#,
                r#"/schedule {"op":"list"}"#,
            ),
            (
                r#"/skill {"op":"enable","id":1}"#,
                r#"/skill {"op":"list"}"#,
            ),
            (r#"/bots {"op":"delegate"}"#, r#"/bots {"op":"list"}"#),
            (
                r#"/discord {"op":"pin","message":"1"}"#,
                r#"/discord {"op":"history"}"#,
            ),
            (
                r#"/mcp {"op":"call","id":"a","name":"x","arguments":{}}"#,
                r#"/mcp {"op":"tools","id":"a"}"#,
            ),
            (
                r#"/job {"op":"stop","id":7}"#,
                r#"/job {"op":"read","id":7}"#,
            ),
        ] {
            wait(change, read);
            wait(change, change);
        }
    }

    #[test]
    fn changes_of_different_things_overlap() {
        let changes = [
            "/write@3 a.txt\nx",
            "/run@4 cargo test",
            r#"/job {"op":"start","node":5,"command":"make"}"#,
            r#"/computer@3 {"type":"screenshot"}"#,
            r#"/computer@4 {"type":"click","x":1,"y":2}"#,
            r#"/browser {"type":"snapshot"}"#,
            r#"/browser@3 {"type":"snapshot"}"#,
            "/say slack hi",
            r#"/discord {"op":"send","text":"hi"}"#,
            r#"/webhook {"op":"send"}"#,
            r#"/doc {"op":"create"}"#,
            r#"/task {"op":"create"}"#,
            r#"/mcp {"op":"call","id":"a","name":"x","arguments":{}}"#,
            r#"/mcp {"op":"call","id":"b","name":"x","arguments":{}}"#,
        ];
        for (index, one) in changes.iter().enumerate() {
            wait(one, one);
            for two in &changes[index + 1..] {
                overlap(one, two);
            }
        }
        // A held result is read without the service that a call may change.
        overlap(
            r#"/mcp {"op":"query","result":"r3-4f1a","query":"@"}"#,
            r#"/mcp {"op":"call","id":"a","name":"x","arguments":{}}"#,
        );
    }

    #[test]
    fn a_node_that_is_not_named_may_be_any() {
        for named in ["/read@3 a.txt", "/run@4 cargo test", "/run@4 ls"] {
            wait("/write a.txt\nx", named);
        }
        wait("/read a.txt", "/write@3 a.txt\nx");
        wait(r#"/job {"op":"stop","id":7}"#, "/run@4 ls");
        wait(r#"/job {"op":"read","id":7}"#, "/run@4 cargo test");
        wait(
            r#"/computer {"type":"screenshot"}"#,
            r#"/computer@3 {"type":"screenshot"}"#,
        );
        // Files a message takes from a node are read there.
        let upload = r#"/slack {"op":"upload","files":[{"name":"a","node":3,"path":"a"}]}"#;
        wait(upload, "/write@3 a\nx");
        overlap(upload, "/write@4 a\nx");
        overlap(upload, "/read@3 a");
    }

    #[test]
    fn what_is_unknown_or_malformed_runs_alone() {
        for action in [
            r#"/manage {"op":"bots"}"#,
            r#"/images {"images":[]}"#,
            r#"/secrets {"op":"login"}"#,
            "/room call all",
            "",
            "hello",
            "/run",
            "/future x",
            "/say irc hi",
            "/recent irc",
            "/browser@x {}",
            r#"/doc {"op":1}"#,
            "/doc read",
            r#"/mcp {"op":"call","id":"a"}"#,
            r#"/job {"op":"pause"}"#,
        ] {
            assert_eq!(of(action), Access::Turn, "{action:?}");
            wait(action, r#"/nodes {"op":"list"}"#);
        }
        // An unknown operation of a known verb may change what it keeps.
        wait(r#"/task {"op":"purge"}"#, r#"/task {"op":"list"}"#);
    }

    #[test]
    fn calls_that_take_tasks_of_one_node_crowd_it() {
        let crowds = |one: &str, two: &str| of(one).crowds(&of(two));
        assert!(crowds("/read@3 a", "/run@3 ls"));
        assert!(crowds("/read a", "/read@4 a"));
        assert!(crowds("/read@3 a", r#"/browser@3 {"type":"tabs"}"#));
        assert!(!crowds("/read@3 a", "/read@4 a"));
        assert!(!crowds("/read@3 a", r#"/browser {"type":"tabs"}"#));
        assert!(!crowds("/read@3 a", r#"/task {"op":"list"}"#));
        let call = |id: &str| format!(r#"/mcp {{"op":"tools","id":"{id}"}}"#);
        assert!(crowds(&call("a"), &call("b")));
        assert!(!crowds(&call("a"), "/read@3 a"));
    }
}
