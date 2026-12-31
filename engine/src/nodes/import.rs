//! Read-only preview from a node. Keep the allowlist independent of both
//! the picker and the node: neither can authorize a different file.

use std::collections::{BTreeMap, HashSet};
use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, SemaphorePermit, mpsc};
use tokio::time;

use super::{Answer, FILES, FileError, FileSource, Hub, TASK_TIMEOUT};
use crate::auth::Kind;
use crate::http;
use crate::services::Services;
use crate::{Fault, api, settings};

// A history manifest can require building a compact database on the node.
const HISTORY_LIST_TIMEOUT: Duration = Duration::from_secs(120);

/// Folders one discovery may answer.
const MAX_FOLDERS: usize = 128;
/// History databases held in memory at once. Further requests wait.
static HISTORIES: Semaphore = Semaphore::const_new(2);
const HISTORY_SLICE: usize = 256 * 1024;
/// How long a client may take to accept one slice.
const HISTORY_STALL: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Preview {
    Discover {
        discover: bool,
    },
    Folder {
        folder: String,
        #[serde(default)]
        history: bool,
        path: Option<String>,
        #[serde(default, deserialize_with = "settings::present")]
        snapshot: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Discovery {
    folders: Vec<String>,
    truncated: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenMausBots {
    bots: Vec<OpenMausBot>,
    truncated: bool,
}

#[derive(Deserialize)]
struct OpenMausBot(#[serde(deserialize_with = "api::object")] OpenMausBotFields);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenMausBotFields {
    folder: String,
    name: String,
}

#[derive(Serialize)]
struct Discovered<'a> {
    folders: Vec<&'a str>,
    truncated: bool,
    /// Display names, for exactly the OpenMausBot folders.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    names: BTreeMap<&'a str, &'a str>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    files: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
struct Entry(#[serde(deserialize_with = "api::object")] EntryFields);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EntryFields {
    path: String,
    size: usize,
    #[serde(
        default,
        deserialize_with = "settings::present",
        skip_serializing_if = "Option::is_none"
    )]
    snapshot: Option<String>,
}

fn valid_snapshot(token: &str, history: bool, path: Option<&str>) -> bool {
    history
        && path == Some("state.db")
        && token.len() == 32
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl FileError {
    fn preview_response(self) -> Response {
        match self {
            Self::Fault(fault) => http::fault(fault),
            Self::TooLarge => http::json(
                StatusCode::PAYLOAD_TOO_LARGE,
                r#"{"error":"payload_too_large"}"#,
            ),
            Self::InvalidDatabase => http::json(
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":"invalid_hermes_database"}"#,
            ),
            Self::Expired => http::json(StatusCode::GONE, r#"{"error":"preview_expired"}"#),
            Self::Missing | Self::BadPath | Self::Closed | Self::Offline => {
                http::fault(self.fault())
            }
        }
    }
}

/// `POST /api/nodes/{id}/bot-import`. Discover candidate folders, list
/// recognized files in a chosen folder or read one file for local review.
pub(crate) async fn bot_import(
    State(state): State<Services>,
    node: Result<Path<i64>, PathRejection>,
    request: Request,
) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let Ok(Path(node)) = node else {
        return http::fault(Fault::Invalid);
    };
    let body: Preview = match api::read_json_within(request, http::MAX_NODE_IMPORT_BYTES).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    body.preview(&state, device, node)
        .await
        .unwrap_or_else(http::fault)
}

impl Preview {
    async fn preview(self, state: &Services, device: i64, node: i64) -> Result<Response, Fault> {
        let hub = &state.nodes;
        let (conn, response) = match self {
            Self::Discover { discover: false } => return Err(Fault::Invalid),
            Self::Discover { discover: true } => {
                let conn = hub.file_link(&state.pool, node).await?;
                let response = hub
                    .import_discovery(node, conn)
                    .await
                    .map_err(FileError::fault)?;
                (conn, response)
            }
            Self::Folder {
                folder,
                history,
                path,
                snapshot,
            } => {
                if let Some(token) = &snapshot
                    && !valid_snapshot(token, history, path.as_deref())
                {
                    return Err(Fault::Invalid);
                }
                if !folder.is_empty()
                    && !openmausbot(&folder)
                    && (folder.len() > 1024
                        || folder.matches('/').count() >= 32
                        || !valid_folder(&folder))
                {
                    return Err(Fault::Invalid);
                }
                let conn = hub.file_link(&state.pool, node).await?;
                let response = hub
                    .import_preview(node, conn, &folder, history, path, snapshot.as_deref())
                    .await
                    .unwrap_or_else(FileError::preview_response);
                (conn, response)
            }
        };
        state.auth.check(device, Kind::Device).await?;
        hub.allowed(&state.pool, node, FILES).await?;
        hub.current(node, conn, FILES)?;
        Ok(response)
    }
}

/// Answers with a history database and holds `permit` until its buffer is
/// freed. Each slice is a copy: hyper keeps what it could not write yet for
/// as long as a stalled client stays connected, and a shared slice would
/// keep the whole database with it.
fn history_response(bytes: Vec<u8>, permit: SemaphorePermit<'static>) -> Response {
    // After a stall the body ends short of this length, so hyper closes the
    // connection and the client sees an error, not a truncated database.
    let length = bytes.len();
    let (tx, mut rx) = mpsc::channel(1);
    tokio::spawn(async move {
        for slice in bytes.chunks(HISTORY_SLICE) {
            let slice = Bytes::copy_from_slice(slice);
            if tx.send_timeout(slice, HISTORY_STALL).await.is_err() {
                break;
            }
        }
        drop(bytes);
        drop(permit);
    });
    let body = stream::poll_fn(move |cx| {
        rx.poll_recv(cx)
            .map(|slice| slice.map(Ok::<Bytes, Infallible>))
    });
    (
        [(header::CONTENT_TYPE, "application/octet-stream")],
        [(header::CONTENT_LENGTH, length.to_string())],
        Body::from_stream(body),
    )
        .into_response()
}

impl Hub {
    async fn import_discovery(&self, node: i64, conn: u64) -> Result<Response, FileError> {
        let params = json!({"name": "discover_bot_import", "arguments": {}});
        let discovery: Discovery = self
            .import_metadata(node, conn, params, TASK_TIMEOUT)
            .await?;
        if discovery.folders.len() > MAX_FOLDERS {
            return Err(Fault::Unavailable.into());
        }
        let mut seen = HashSet::with_capacity(discovery.folders.len());
        for folder in &discovery.folders {
            if !seen.insert(folder)
                || !folder.is_empty() && (folder.matches('/').count() > 1 || !valid_folder(folder))
            {
                return Err(Fault::Unavailable.into());
            }
        }

        let OpenMausBots { bots, truncated } = self.openmausbots(node, conn).await?;
        if bots.len() > MAX_FOLDERS {
            return Err(Fault::Unavailable.into());
        }
        for OpenMausBot(bot) in &bots {
            if !openmausbot(&bot.folder)
                || !seen.insert(&bot.folder)
                || !(1..=200).contains(&bot.name.len())
                || bot.name.contains(char::is_control)
            {
                return Err(Fault::Unavailable.into());
            }
        }
        let room = MAX_FOLDERS - discovery.folders.len();
        let mut found = Discovered {
            folders: discovery.folders.iter().map(String::as_str).collect(),
            truncated: discovery.truncated || truncated || bots.len() > room,
            names: BTreeMap::new(),
        };
        for OpenMausBot(bot) in bots.iter().take(room) {
            found.folders.push(&bot.folder);
            found.names.insert(&bot.folder, &bot.name);
        }
        Ok(api::respond(StatusCode::OK, &found))
    }

    /// The OpenMausBot bots on a node; none when the node refuses the call,
    /// as one older than this tool does.
    async fn openmausbots(&self, node: i64, conn: u64) -> Result<OpenMausBots, FileError> {
        let params = json!({"name": "discover_openmausbot", "arguments": {}});
        let (mut sent, _) = self
            .send_on(node, Some(conn), FILES, "tools/call", Some(params))
            .await?;
        let reply = time::timeout(TASK_TIMEOUT, &mut sent.reply)
            .await
            .map_err(|_| Fault::Unavailable)?;
        let Ok((text, data)) = reply else {
            // A JSON-RPC refusal of a file task drops only its reply. A lost
            // link is unregistered together with its tasks.
            self.current(node, conn, FILES)?;
            return Ok(OpenMausBots::default());
        };
        metadata(Answer {
            id: sent.pending.id,
            node,
            conn,
            text,
            data,
        })
    }

    async fn import_metadata<T: DeserializeOwned>(
        &self,
        node: i64,
        conn: u64,
        params: Value,
        timeout: Duration,
    ) -> Result<T, FileError> {
        let (sent, _) = self
            .send_on(node, Some(conn), FILES, "tools/call", Some(params))
            .await?;
        metadata(sent.answer(timeout).await?)
    }

    async fn import_preview(
        &self,
        node: i64,
        conn: u64,
        folder: &str,
        history: bool,
        path: Option<String>,
        snapshot: Option<&str>,
    ) -> Result<Response, FileError> {
        if let Some(mut path) = path {
            let limit = file_limit(folder, &path, history).ok_or(Fault::Invalid)?;
            if !self
                .table()
                .links
                .get(&node)
                .is_some_and(|link| link.conn == conn && link.import_capable)
            {
                return Err(Fault::Unavailable.into());
            }
            let permit = if history && path == "state.db" {
                Some(HISTORIES.acquire().await.map_err(|_| Fault::Unavailable)?)
            } else {
                None
            };
            let source = if installation(folder) || openmausbot(folder) || snapshot.is_some() {
                FileSource::BotImport {
                    folder,
                    path: &path,
                    history,
                    snapshot,
                }
            } else {
                if !folder.is_empty() {
                    path = format!("{folder}/{path}");
                }
                FileSource::Path(&path)
            };
            let bytes = self.file_chunks(node, conn, source, limit).await?;
            if let Some(permit) = permit {
                return Ok(history_response(bytes, permit));
            }
            return Ok(
                ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response(),
            );
        }
        let params = json!({
            "name": "list_bot_import",
            "arguments": {"folder": folder, "history": history},
        });
        let timeout = if history {
            HISTORY_LIST_TIMEOUT
        } else {
            TASK_TIMEOUT
        };
        let manifest: Manifest = self.import_metadata(node, conn, params, timeout).await?;
        if manifest.files.len() > 4096 {
            return Err(Fault::Unavailable.into());
        }
        let mut seen = HashSet::with_capacity(manifest.files.len());
        for Entry(entry) in &manifest.files {
            let limit = file_limit(folder, &entry.path, history).ok_or(Fault::Unavailable)?;
            if entry.size > limit
                || !seen.insert(&entry.path)
                || entry
                    .snapshot
                    .as_deref()
                    .is_some_and(|token| !valid_snapshot(token, history, Some(&entry.path)))
            {
                return Err(Fault::Unavailable.into());
            }
        }
        self.table()
            .links
            .get_mut(&node)
            .filter(|link| link.conn == conn)
            .ok_or(Fault::Unavailable)?
            .import_capable = true;
        Ok(api::respond(StatusCode::OK, &manifest))
    }
}

fn metadata<T: DeserializeOwned>(answer: Answer) -> Result<T, FileError> {
    let (_, data, size) = answer.file()?;
    if size != data.len() as u64 || !data.trim_ascii_start().starts_with(b"{") {
        return Err(Fault::Unavailable.into());
    }
    // The wire bounds a file_result to 512 KiB. Re-encode only the
    // checked fields, never forward the node's response verbatim.
    serde_json::from_slice(&data).map_err(|_| Fault::Unavailable.into())
}

fn one_of(name: &str, names: &[&str]) -> bool {
    names.iter().any(|item| name.eq_ignore_ascii_case(item))
}

fn excluded(name: &str) -> bool {
    one_of(
        name,
        &[
            "auth",
            "config",
            "credentials",
            "secrets",
            "backup",
            "backups",
            "profiles",
        ],
    )
}

fn installation(folder: &str) -> bool {
    matches!(folder, ".hermes" | ".openclaw" | ".openmanus")
}

/// Whether `folder` names one bot of an OpenMausBot installation. The name
/// is virtual: the installation keeps every bot in one folder beside secrets.
fn openmausbot(folder: &str) -> bool {
    folder.split_once('/').is_some_and(|(installation, id)| {
        matches!(installation, ".openmausbot" | ".openmausbot-server")
            && (1..=128).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

fn valid_folder(folder: &str) -> bool {
    installation(folder) || portable(folder)
}

fn portable(path: &str) -> bool {
    path.split('/').all(|part| {
        !part.is_empty()
            && part.len() <= 255
            && !part.starts_with('.')
            && !part.ends_with(['.', ' '])
            && !part
                .chars()
                .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
            && !excluded(part)
            && !device_name(part)
    })
}

// Windows resolves these even with a directory and extension.
fn device_name(part: &str) -> bool {
    let stem = part
        .split_once('.')
        .map_or(part, |(stem, _)| stem)
        .trim_end();
    if one_of(stem, &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]) {
        return true;
    }
    stem.split_at_checked(3).is_some_and(|(prefix, suffix)| {
        one_of(prefix, &["COM", "LPT"])
            && (matches!(suffix.as_bytes(), [b'0'..=b'9']) || matches!(suffix, "¹" | "²" | "³"))
    })
}

fn file_limit(folder: &str, path: &str, history: bool) -> Option<usize> {
    if folder.len() + usize::from(!folder.is_empty()) + path.len() > 1024
        || folder.matches('/').count() + usize::from(!folder.is_empty()) + path.matches('/').count()
            >= 32
        || !portable(path)
    {
        return None;
    }
    let allowed = if openmausbot(folder) {
        openmausbot_file(path)
    } else if history && path == "state.db" {
        return Some(64 * 1024 * 1024);
    } else {
        markdown(path.strip_prefix("workspace/").unwrap_or(path))
            || path
                .strip_prefix("memories/")
                .is_some_and(|name| name.eq_ignore_ascii_case("MEMORY.md"))
            || path == "app/prompt/manus.py"
            || history && transcript(path)
    };
    allowed.then_some(10 * 1024 * 1024)
}

/// The files of one OpenMausBot bot, with or without history. `path` is
/// already [`portable`].
fn openmausbot_file(path: &str) -> bool {
    if let Some(day) = path.strip_prefix("memory/log/") {
        return day.strip_suffix(".md").is_some_and(|date| {
            date.len() == 10
                && date.bytes().enumerate().all(|(index, byte)| match index {
                    4 | 7 => byte == b'-',
                    _ => byte.is_ascii_digit(),
                })
        });
    }
    if let Some(note) = path.strip_prefix("memory/") {
        return !note.contains('/') && note.ends_with(".md");
    }
    if let Some(skill) = path.strip_prefix("skills/") {
        return skill.strip_suffix("/SKILL.md").is_some_and(|name| {
            (1..=64).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
                && !matches!(name, "assets" | "examples" | "references" | "scripts")
        });
    }
    matches!(path, "SOUL.md" | "MEMORY.md")
}

fn markdown(path: &str) -> bool {
    if let Some(note) = path.strip_prefix("memory/") {
        return !note.contains('/')
            && note
                .as_bytes()
                .split_at_checked(10)
                .is_some_and(|(date, tail)| {
                    date.iter().enumerate().all(|(index, byte)| match index {
                        4 | 7 => *byte == b'-',
                        _ => byte.is_ascii_digit(),
                    }) && tail.len() >= 3
                        && tail[tail.len() - 3..].eq_ignore_ascii_case(b".md")
                });
    }
    if let Some(skill) = path.strip_prefix("skills/") {
        let mut parts = skill.rsplit('/');
        return parts
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
            && parts.all(|part| {
                !one_of(
                    part,
                    &["assets", "examples", "references", "scripts", "SKILL.md"],
                )
            });
    }
    one_of(path, &["SOUL.md", "MEMORY.md", "IDENTITY.md", "SKILL.md"])
}

fn transcript(path: &str) -> bool {
    let Some((stem, extension)) = path.rsplit_once('.') else {
        return false;
    };
    if !matches!(extension, "json" | "jsonl") {
        return false;
    }
    let Some((parent, name)) = stem.rsplit_once('/') else {
        return matches!(stem, "history" | "conversations" | "messages");
    };
    let agent = parent
        .strip_prefix("agents/")
        .and_then(|path| path.strip_suffix("/sessions"));
    (parent == "sessions" || extension == "jsonl" && agent.is_some_and(|id| !id.contains('/')))
        && !excluded(name)
        && !one_of(
            name,
            &[
                "auth-profiles",
                "token",
                "tokens",
                "user",
                "sessions",
                "openclaw",
                "models",
                "settings",
            ],
        )
}
