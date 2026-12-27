//! Read-only preview from a node. Keep the allowlist independent of both
//! the picker and the node: neither can authorize a different file.

use std::collections::HashSet;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{FILES, TASK_TIMEOUT};
use crate::auth::Kind;
use crate::http::{self, AppState};
use crate::{Fault, api};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    folder: String,
    #[serde(default)]
    history: bool,
    path: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    files: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    size: usize,
}

/// `POST /api/nodes/{id}/bot-import`. Omit `path` to list recognized
/// files; otherwise return the raw file for local review. No bot is involved.
pub(crate) async fn bot_import(
    State(state): State<AppState>,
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
    async fn preview(self, state: &AppState, device: i64, node: i64) -> Result<Response, Fault> {
        let folder = self.folder.as_str();
        if !folder.is_empty()
            && (folder.len() > 1024 || folder.matches('/').count() >= 32 || !portable(folder, true))
        {
            return Err(Fault::Invalid);
        }
        let hub = &state.nodes;
        let conn = hub.file_link(&state.pool, node).await?;
        let response = if let Some(mut path) = self.path {
            let limit = file_limit(folder, &path, self.history).ok_or(Fault::Invalid)?;
            if !hub
                .table()
                .links
                .get(&node)
                .is_some_and(|link| link.conn == conn && link.import_capable)
            {
                return Err(Fault::Unavailable);
            }
            if !folder.is_empty() {
                path = format!("{folder}/{path}");
            }
            let bytes = hub.file_chunks(node, conn, &path, limit).await?;
            ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response()
        } else {
            let params = json!({
                "name": "list_bot_import",
                "arguments": {"folder": folder, "history": self.history},
            });
            let (sent, _) = hub
                .send_on(node, Some(conn), FILES, "tools/call", Some(params))
                .await?;
            let (_, data, size) = sent.answer(TASK_TIMEOUT).await?.file()?;
            if size != data.len() as u64 || !data.trim_ascii_start().starts_with(b"{") {
                return Err(Fault::Unavailable);
            }
            // The wire bounds a file_result to 512 KiB. Re-encode only the
            // checked fields, never forward the node's response verbatim.
            let manifest: Manifest =
                serde_json::from_slice(&data).map_err(|_| Fault::Unavailable)?;
            if manifest.files.len() > 4096 {
                return Err(Fault::Unavailable);
            }
            let mut seen = HashSet::with_capacity(manifest.files.len());
            for entry in &manifest.files {
                let limit =
                    file_limit(folder, &entry.path, self.history).ok_or(Fault::Unavailable)?;
                if entry.size > limit || !seen.insert(&entry.path) {
                    return Err(Fault::Unavailable);
                }
            }
            hub.table()
                .links
                .get_mut(&node)
                .filter(|link| link.conn == conn)
                .ok_or(Fault::Unavailable)?
                .import_capable = true;
            api::respond(StatusCode::OK, &manifest)
        };
        state.auth.check(device, Kind::Device).await?;
        hub.allowed(&state.pool, node, FILES).await?;
        hub.current(node, conn, FILES)?;
        Ok(response)
    }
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

fn portable(path: &str, folder: bool) -> bool {
    path.split('/').all(|part| {
        !part.is_empty()
            && part.len() <= 255
            && (!part.starts_with('.') || folder && matches!(part, ".hermes" | ".openclaw"))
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
        || !portable(path, false)
    {
        return None;
    }
    if history && path == "state.db" {
        return Some(64 * 1024 * 1024);
    }
    let allowed = markdown(path.strip_prefix("workspace/").unwrap_or(path))
        || path
            .strip_prefix("memories/")
            .is_some_and(|name| name.eq_ignore_ascii_case("MEMORY.md"))
        || path == "app/prompt/manus.py"
        || history && transcript(path);
    allowed.then_some(10 * 1024 * 1024)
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
