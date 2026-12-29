//! Model catalog: the models each account's CLI reports, with their
//! reasoning efforts, Fast mode, and default, as the model choosers list
//! them and as Fast mode is checked against ([`Ai::supports_fast`]).
//!
//! Nothing here is a fixed list. Each account's own CLI is asked through
//! its control protocol, under the same process contract as every run
//! ([`Ai::command`]), without a prompt or a turn:
//!
//! - Codex: `codex app-server` with the turn's flags, then `initialize`,
//!   `initialized`, `account/read` (no account is [`Fault::Conflict`]), and
//!   `model/list` without hidden models, page by page along `nextCursor`.
//!   A row gives its `model` (the ID a thread runs), `displayName`,
//!   `supportedReasoningEfforts`, `isDefault`, and Fast mode when its
//!   `serviceTiers` include `priority` (the tier a Fast turn asks for) or
//!   its `additionalSpeedTiers` include `fast`.
//! - Claude Code: `claude -p` in stream-json mode with the review's flags
//!   (no tool, no MCP server, no stored session), then only the
//!   `initialize` control request, whose response lists `models`. A row
//!   gives its `value` (the `--model` ID), `displayName`,
//!   `supportedEffortLevels` (none when `supportsEffort` is `false`), Fast
//!   mode when `supportsFastMode` is `true`, and the `resolvedModel` it
//!   runs. The first row that runs the `default` row's `resolvedModel`
//!   is the default. If no row does, keep that resolved ID with the
//!   capabilities the CLI reported for it. An account with
//!   `tokenSource` `none` is signed out ([`Fault::Conflict`]). A
//!   `displayName` that is only a family name gets that model's version
//!   ([`claude_label`]).
//!
//! Every reported field is checked: IDs follow the rules of a saved model
//! ([`croffle_proto::is_model`]) and efforts those of a saved effort
//! ([`croffle_proto::is_effort`]), both without credential-shaped content;
//! a label is plain text of at most [`MAX_LABEL_CHARS`] characters, else
//! the ID. Hidden, malformed, and repeated rows are dropped; at most
//! [`MAX_MODELS`] models with [`MAX_EFFORTS`] efforts each, and at most
//! one default, are kept.
//!
//! Answers are kept in memory per account (by its profile directory, so
//! nothing ever crosses accounts) for [`FRESH`], failures for [`RETRY`],
//! for at most [`MAX_ACCOUNTS`] accounts. One discovery per account runs
//! at a time; callers that arrive meanwhile wait for its answer. A
//! discovery is bounded by [`DEADLINE`], after which the CLI's process
//! group is killed. A login drops the account's entry when it starts
//! ([`Ai::signing`]), and no discovery runs while it lasts, so a new
//! identity or plan is always asked again; removal drops it too.
//!
//! Callers hold the account ([`Ai::hold`]) around [`Ai::models`] and
//! [`Ai::supports_fast`]; neither takes the account's lock itself, so a
//! run holding it can ask. Neither ever creates a profile directory: an
//! account whose directory is missing is [`Fault::Conflict`].
//!
//! Route (an active paired device only): `POST /api/ai/models`
//! `{"account_id":n}` (optional `"refresh":true` to bypass a cached
//! answer) returns `{"models":[{"id":"…","label":"…",
//! "efforts":["…"],"fast":bool,"default":bool}]}` for an account whose
//! last known status is signed in. An unknown account is `invalid`; one
//! not signed in, signed out according to its CLI, or signing in is
//! `conflict`; a CLI that is missing, fails, answers malformed data, or
//! takes too long is `unavailable`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Semaphore, SemaphorePermit};

use super::data::{self, Profile, Provider};
use super::{Ai, claude, codex, read_line, spawn};
use crate::api::{device, read_json, respond};
use crate::http::{self, AppState};
use crate::{Fault, guard};

/// Longest discovery, from start to the last answer; stays below the HTTP
/// request limit.
pub const DEADLINE: Duration = Duration::from_secs(8);
/// How long a CLI may take to exit once its stdin closes before its
/// process group is killed.
const EXIT_GRACE: Duration = Duration::from_secs(1);
/// How long a discovered catalog is used.
pub const FRESH: Duration = Duration::from_secs(10 * 60);
/// How long a failed discovery is answered without asking again.
pub const RETRY: Duration = Duration::from_secs(15);
/// Most accounts kept at once.
pub const MAX_ACCOUNTS: usize = 64;
/// Most models kept per account.
pub const MAX_MODELS: usize = 128;
/// Most efforts kept per model.
pub const MAX_EFFORTS: usize = 16;
/// Longest label, in characters.
pub const MAX_LABEL_CHARS: usize = 128;
/// Most `model/list` pages read.
const MAX_PAGES: usize = 8;
/// Rows asked for per `model/list` page, and most rows read from one.
const PAGE: usize = 100;
/// Longest `model/list` cursor, in bytes.
const MAX_CURSOR: usize = 256;
/// Most rows read from a Claude Code `initialize` response.
const MAX_ROWS: usize = 1024;
/// Request ID of the Claude Code `initialize` control request.
const REQUEST: &str = "croffle-models";
/// JSON-RPC error code for Codex server requests this client does not serve.
const UNSUPPORTED: i64 = -32601;
/// Codex service tier of a Fast turn.
const CODEX_FAST_TIER: &str = "priority";
/// Codex speed tier of Fast mode in the older field.
const CODEX_FAST_SPEED: &str = "fast";
/// Claude Code's row for its own default model.
const CLAUDE_DEFAULT: &str = "default";
/// Claude Code's token source of an account that is not signed in.
const CLAUDE_NO_TOKEN: &str = "none";
/// Start of a Claude model ID, `claude-<family>-<major>[-<minor>]`.
const CLAUDE_ID_PREFIX: &str = "claude-";
/// Most digits in a part of a model version.
const MAX_VERSION_DIGITS: usize = 3;
/// Digits of the release date a Claude model ID may end with.
const DATE_DIGITS: usize = 8;

/// One model an account's CLI reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Model {
    /// The ID passed to the CLI.
    pub(crate) id: String,
    pub(crate) label: String,
    /// Reasoning effort levels, in the CLI's order and syntax.
    pub(crate) efforts: Vec<String>,
    /// Whether the model runs in Fast mode.
    pub(crate) fast: bool,
    /// Whether the CLI runs this model when none is named.
    pub(crate) default: bool,
    /// The full ID an alias stands for (Claude Code only).
    #[serde(skip)]
    resolved: Option<String>,
}

impl Model {
    /// Whether naming `model` runs this model: its ID, or the full ID its
    /// alias stands for.
    fn runs(&self, model: &str) -> bool {
        self.id == model || self.resolved.as_deref() == Some(model)
    }
}

/// The catalogs of the accounts; see the module documentation. Cheap to
/// clone.
#[derive(Clone, Default)]
pub(crate) struct Catalog(Arc<Cache>);

struct Cache {
    slots: Mutex<HashMap<i64, Slot>>,
    capacity: Semaphore,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            slots: Mutex::default(),
            capacity: Semaphore::new(MAX_ACCOUNTS),
        }
    }
}

/// One account's entry; its lock is held while its CLI is asked.
type Slot = Arc<tokio::sync::Mutex<Option<Entry>>>;

struct Entry {
    /// The profile directory asked; another one is another login.
    dir: String,
    at: Instant,
    found: Result<Arc<[Model]>, Fault>,
}

impl Entry {
    /// The kept answer for the profile directory `dir`, if still current
    /// at `now`.
    fn fresh(&self, dir: &str, now: Instant) -> Option<Result<Arc<[Model]>, Fault>> {
        let life = if self.found.is_ok() { FRESH } else { RETRY };
        (self.dir == dir && now.saturating_duration_since(self.at) < life)
            .then(|| self.found.clone())
    }
}

impl Catalog {
    /// Drops what is kept for `account`. A discovery still running keeps
    /// its answer to itself.
    pub(crate) fn forget(&self, account: i64) {
        self.slots().remove(&account);
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Slot>> {
        self.0.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reserve room before taking a reference. Even under load a new
    /// account gets a shared slot, never two independent CLI probes. At
    /// most MAX_ACCOUNTS - 1 other references can be held at this point.
    async fn slot(&self, account: i64) -> Result<(SemaphorePermit<'_>, Slot), Fault> {
        let permit = self
            .0
            .capacity
            .acquire()
            .await
            .map_err(|_| Fault::Unavailable)?;
        let mut slots = self.slots();
        if let Some(slot) = slots.get(&account) {
            return Ok((permit, slot.clone()));
        }
        if slots.len() >= MAX_ACCOUNTS {
            // References are only taken under this mutex, so a count of
            // one (the map's own) means nobody uses or waits for the entry,
            // and its lock is free.
            let oldest = slots
                .iter()
                .filter(|(_, slot)| Arc::strong_count(slot) == 1)
                .map(|(account, slot)| {
                    let at = slot
                        .try_lock()
                        .ok()
                        .and_then(|entry| entry.as_ref().map(|entry| entry.at));
                    (*account, at)
                })
                .min_by_key(|(_, at)| *at)
                .map(|(account, _)| account)
                .ok_or(Fault::Unavailable)?;
            slots.remove(&oldest);
        }
        let slot = Slot::default();
        slots.insert(account, slot.clone());
        Ok((permit, slot))
    }
}

impl Ai {
    /// The models the CLI of `profile` reports, discovered once and kept;
    /// see the module documentation. The caller holds the account
    /// ([`Ai::hold`]). A login in progress, a missing profile directory, or
    /// an account its CLI finds signed out is [`Fault::Conflict`]; a CLI
    /// that is missing, fails, answers malformed data, or exceeds
    /// [`DEADLINE`] is [`Fault::Unavailable`].
    pub(super) async fn models(&self, profile: &Profile) -> Result<Arc<[Model]>, Fault> {
        self.models_since(profile, None).await
    }

    /// A refresh needs a probe completed since the request arrived. Check
    /// under the same lock as ordinary lookups so overlapping refreshes
    /// share even a failed probe, without evicting an in-flight entry.
    async fn models_since(
        &self,
        profile: &Profile,
        since: Option<Instant>,
    ) -> Result<Arc<[Model]>, Fault> {
        // A login may replace the identity at any moment and drops the
        // entry when it starts; nothing is asked or answered meanwhile.
        if self.signing_in(profile.id) {
            return Err(Fault::Conflict);
        }
        let (_permit, slot) = self.catalog.slot(profile.id).await?;
        let mut entry = slot.lock().await;
        if let Some(found) = entry
            .as_ref()
            .filter(|entry| since.is_none_or(|start| entry.at >= start))
            .and_then(|entry| entry.fresh(&profile.dir, Instant::now()))
        {
            return found;
        }
        // Asking the CLI would create a removed or never used profile.
        if !self.profile_exists(profile)? {
            return Err(Fault::Conflict);
        }
        let found = self.discover(profile).await.map(Arc::from);
        *entry = Some(Entry {
            dir: profile.dir.clone(),
            at: Instant::now(),
            found: found.clone(),
        });
        found
    }

    /// Whether the CLI of `profile` reports `model` with Fast mode, as
    /// [`Ai::models`] finds it; never for an empty model or when the
    /// catalog cannot be had. The caller holds the account.
    pub(super) async fn supports_fast(&self, profile: &Profile, model: &str) -> bool {
        !model.is_empty()
            && self
                .models(profile)
                .await
                .is_ok_and(|models| models.iter().any(|known| known.fast && known.runs(model)))
    }

    /// Asks the CLI of `profile` for its models, within [`DEADLINE`].
    async fn discover(&self, profile: &Profile) -> Result<Vec<Model>, Fault> {
        let mut command = self.command(profile)?;
        match profile.provider {
            Provider::Codex => {
                command.args(codex::ARGS).args(codex::NO_IMAGES);
            }
            Provider::Claude => {
                command
                    .args(
                        claude::ARGS
                            .iter()
                            .filter(|arg| !arg.starts_with("--allowedTools=")),
                    )
                    .arg("--no-session-persistence");
            }
        }
        // Dropping the process (on return, failure, or cancellation) kills
        // its whole process group.
        let mut process = spawn(command)?;
        let stdin = process.stdin().take().ok_or(Fault::Unavailable)?;
        let reader = BufReader::new(process.stdout().take().ok_or(Fault::Unavailable)?);
        // Each protocol owns stdin and closes it when it returns.
        let asked = async {
            match profile.provider {
                Provider::Codex => codex_models(stdin, reader).await,
                Provider::Claude => claude_models(stdin, reader).await,
            }
        };
        let found = tokio::time::timeout(DEADLINE, asked)
            .await
            .map_err(|_| Fault::Unavailable)?;
        let _exited = tokio::time::timeout(EXIT_GRACE, process.wait()).await;
        found
    }
}

/// Writes `value` as one JSON line.
async fn send(stdin: &mut (impl AsyncWrite + Unpin), value: &Value) -> Result<(), Fault> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| Fault::Invalid)?;
    bytes.push(b'\n');
    stdin
        .write_all(&bytes)
        .await
        .map_err(|_| Fault::Unavailable)?;
    stdin.flush().await.map_err(|_| Fault::Unavailable)
}

/// The client side of a Codex app-server connection.
struct Rpc<W, R> {
    stdin: W,
    reader: R,
    next: u64,
}

impl<W: AsyncWrite + Unpin, R: AsyncBufRead + Unpin> Rpc<W, R> {
    /// Sends a request and returns its result. A JSON-RPC error is
    /// [`Fault::Unavailable`]; server requests that arrive meanwhile are
    /// refused and notifications skipped.
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        self.next += 1;
        let id = self.next;
        send(
            &mut self.stdin,
            &json!({"id": id, "method": method, "params": params}),
        )
        .await?;
        loop {
            let mut message = read_line(&mut self.reader).await?;
            if message.get("method").is_some() {
                if let Some(request) = message.get("id") {
                    let refusal = json!({
                        "id": request,
                        "error": {"code": UNSUPPORTED, "message": "unsupported"},
                    });
                    send(&mut self.stdin, &refusal).await?;
                }
            } else if message["id"] == id {
                return message
                    .get_mut("result")
                    .map(Value::take)
                    .ok_or(Fault::Unavailable);
            }
        }
    }
}

/// The Codex conversation; see the module documentation.
async fn codex_models(
    stdin: impl AsyncWrite + Unpin,
    reader: impl AsyncBufRead + Unpin,
) -> Result<Vec<Model>, Fault> {
    let mut rpc = Rpc {
        stdin,
        reader,
        next: 0,
    };
    rpc.call(
        "initialize",
        json!({
            "clientInfo": {"name": "croffle", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi": true},
        }),
    )
    .await?;
    send(&mut rpc.stdin, &json!({"method": "initialized"})).await?;
    match rpc.call("account/read", json!({})).await?.get("account") {
        Some(Value::Object(_)) => {}
        Some(Value::Null) => return Err(Fault::Conflict),
        _ => return Err(Fault::Unavailable),
    }
    let mut found = Found::default();
    let mut cursor: Option<String> = None;
    let mut seen = HashSet::new();
    for _ in 0..MAX_PAGES {
        let mut params = json!({"limit": PAGE, "includeHidden": false});
        if let Some(cursor) = &cursor {
            params["cursor"] = cursor.as_str().into();
        }
        let page = rpc.call("model/list", params).await?;
        let rows = page["data"].as_array().ok_or(Fault::Unavailable)?;
        for row in rows.iter().take(PAGE) {
            found.push(codex_row(row));
        }
        if found.full() {
            break;
        }
        cursor = match &page["nextCursor"] {
            Value::Null => break,
            Value::String(next) if next.is_empty() => break,
            Value::String(next) if next.len() <= MAX_CURSOR && seen.insert(next.clone()) => {
                Some(next.clone())
            }
            _ => return Err(Fault::Unavailable),
        };
    }
    Ok(found.models)
}

/// One `model/list` row; `None` for a hidden or unusable one.
fn codex_row(row: &Value) -> Option<Model> {
    if row["hidden"] == true {
        return None;
    }
    let id = model_id(&row["model"])?;
    let mut tiers = row["serviceTiers"].as_array().into_iter().flatten();
    let mut speeds = row["additionalSpeedTiers"].as_array().into_iter().flatten();
    Some(Model {
        label: label(&row["displayName"], &id),
        efforts: efforts(
            row["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|option| &option["reasoningEffort"]),
        ),
        fast: tiers.any(|tier| tier["id"] == CODEX_FAST_TIER)
            || speeds.any(|speed| speed == CODEX_FAST_SPEED),
        default: row["isDefault"] == true,
        resolved: None,
        id,
    })
}

/// The Claude Code conversation: the `initialize` control request only.
async fn claude_models(
    mut stdin: impl AsyncWrite + Unpin,
    mut reader: impl AsyncBufRead + Unpin,
) -> Result<Vec<Model>, Fault> {
    send(
        &mut stdin,
        &json!({
            "type": "control_request",
            "request_id": REQUEST,
            "request": {"subtype": "initialize", "hooks": null},
        }),
    )
    .await?;
    loop {
        let message = read_line(&mut reader).await?;
        match message["type"].as_str() {
            Some("control_response") if message["response"]["request_id"] == REQUEST => {
                let response = &message["response"];
                if response["subtype"] != "success" {
                    return Err(Fault::Unavailable);
                }
                return claude_catalog(&response["response"]);
            }
            Some("control_request") => {
                let refusal = json!({
                    "type": "control_response",
                    "response": {
                        "subtype": "error",
                        "request_id": message["request_id"],
                        "error": "Unsupported",
                    },
                });
                send(&mut stdin, &refusal).await?;
            }
            // The CLI ended its run without answering.
            Some("result") => return Err(Fault::Unavailable),
            _ => {}
        }
    }
}

/// The models of an `initialize` response.
fn claude_catalog(response: &Value) -> Result<Vec<Model>, Fault> {
    if response["account"]["tokenSource"] == CLAUDE_NO_TOKEN {
        return Err(Fault::Conflict);
    }
    let rows = response["models"].as_array().ok_or(Fault::Unavailable)?;
    let mut found = Found::default();
    let mut default = None;
    for row in rows.iter().take(MAX_ROWS) {
        if row["value"] == CLAUDE_DEFAULT {
            if default.is_none() {
                default = claude_row(row);
            }
        } else if !found.full() {
            found.push(claude_row(row));
        }
    }
    let mut models = found.models;
    if let Some(default) = default {
        if let Some(model) = models.iter_mut().find(|model| model.runs(&default.id)) {
            model.default = true;
        } else {
            // The CLI may recommend a newer model than any of its aliases
            // run. Keep it selectable, even at the catalog limit.
            models.truncate(MAX_MODELS - 1);
            models.push(default);
        }
    }
    Ok(models)
}

/// One `models` row; `None` for an unusable one.
fn claude_row(row: &Value) -> Option<Model> {
    if row["hidden"] == true {
        return None;
    }
    let default = row["value"] == CLAUDE_DEFAULT;
    let (id, resolved, label) = if default {
        // "Default (recommended)" describes the choice, not the model.
        // Name it from the checked wire ID, never from description prose.
        let id = model_id(&row["resolvedModel"]).filter(|id| id != CLAUDE_DEFAULT)?;
        let label = claude_id(&id)
            .map(|(family, version)| {
                let mut name = format!("{family} {version}");
                name[..1].make_ascii_uppercase();
                name
            })
            .filter(|name| plain(name).is_some())
            .unwrap_or_else(|| id.clone());
        (id, None, label)
    } else {
        let id = model_id(&row["value"])?;
        let resolved = model_id(&row["resolvedModel"]);
        let label = claude_label(row, resolved.as_deref().unwrap_or(&id), &id);
        (id, resolved, label)
    };
    let levels = if row["supportsEffort"] == false {
        None
    } else {
        row["supportedEffortLevels"].as_array()
    };
    Some(Model {
        label,
        efforts: efforts(levels.into_iter().flatten()),
        fast: row["supportsFastMode"] == true,
        default,
        resolved,
        id,
    })
}

/// A `models` row's label: its `displayName` as [`label`] keeps it, with
/// the version of the model it runs when the name is only that model's
/// family (`Lyra` running `claude-lyra-5-5` reads `Lyra 5.5`).
///
/// The version comes from the resolved ID (or the row's own ID without a
/// resolution) when it is a plain Claude model ID ([`claude_id`]) whose
/// family is the name, ignoring ASCII case; one of another family gives
/// none. When the CLI reports no such ID,
/// and the name is one word of letters, it comes from a `description`
/// that starts with the name and a version ([`described`]); only those
/// numbers are kept, never the description's text. A name that is not
/// the bare family (already versioned, or with other words), and a
/// versioned label that would not pass as a label, stay as reported.
fn claude_label(row: &Value, resolved: &str, id: &str) -> String {
    let Some(name) = row["displayName"].as_str().and_then(plain) else {
        return id.to_owned();
    };
    let version = match claude_id(resolved) {
        Some((family, version)) => family.eq_ignore_ascii_case(name).then_some(version),
        None if name.chars().all(char::is_alphabetic) => row["description"]
            .as_str()
            .and_then(|text| described(text, name)),
        None => None,
    };
    version
        .map(|version| format!("{name} {version}"))
        .filter(|versioned| plain(versioned).is_some())
        .unwrap_or_else(|| name.to_owned())
}

/// The family and version of a plain Claude model ID,
/// `claude-<family>-<major>[-<minor>]` with an optional trailing release
/// date of [`DATE_DIGITS`] digits, which is no part of the version: the
/// family in lowercase ASCII letters, each version part a [`number`].
fn claude_id(id: &str) -> Option<(&str, String)> {
    let mut parts = id.strip_prefix(CLAUDE_ID_PREFIX)?.split('-');
    let family = parts
        .next()
        .filter(|family| !family.is_empty() && family.bytes().all(|b| b.is_ascii_lowercase()))?;
    let major = parts.next().filter(|part| number(part))?;
    let mut next = parts.next();
    let minor = next.filter(|part| number(part));
    if minor.is_some() {
        next = parts.next();
    }
    let dated = next.is_none_or(|part| part.len() == DATE_DIGITS && digits(part));
    (dated && parts.next().is_none()).then(|| (family, version(major, minor)))
}

/// The version a Claude Code `description` gives right after `name`
/// (`Lyra 5.5 · …`): `<major>[.<minor>]`, each a [`number`], then
/// whitespace or the end. Nothing else of it is read.
fn described(text: &str, name: &str) -> Option<String> {
    let rest = text.strip_prefix(name)?.strip_prefix(' ')?;
    let mut parts = rest.split(char::is_whitespace).next()?.split('.');
    let major = parts.next().filter(|part| number(part))?;
    let minor = parts.next();
    if minor.is_some_and(|part| !number(part)) || parts.next().is_some() {
        return None;
    }
    Some(version(major, minor))
}

/// `major` or `major.minor`.
fn version(major: &str, minor: Option<&str>) -> String {
    match minor {
        Some(minor) => format!("{major}.{minor}"),
        None => major.to_owned(),
    }
}

/// A version part: 1 to [`MAX_VERSION_DIGITS`] ASCII digits without a
/// leading zero, or `0`.
fn number(part: &str) -> bool {
    (1..=MAX_VERSION_DIGITS).contains(&part.len())
        && digits(part)
        && (part == "0" || !part.starts_with('0'))
}

/// Whether `part` is ASCII digits only.
fn digits(part: &str) -> bool {
    part.bytes().all(|b| b.is_ascii_digit())
}

/// The models kept from a discovery: unique IDs, at most [`MAX_MODELS`],
/// at most one default.
#[derive(Default)]
struct Found {
    models: Vec<Model>,
    ids: HashSet<String>,
}

impl Found {
    fn push(&mut self, model: Option<Model>) {
        let Some(mut model) = model else {
            return;
        };
        if self.full() || !self.ids.insert(model.id.clone()) {
            return;
        }
        model.default &= !self.models.iter().any(|kept| kept.default);
        self.models.push(model);
    }

    fn full(&self) -> bool {
        self.models.len() >= MAX_MODELS
    }
}

/// A reported model ID: a nonempty saved-model ID without credential-shaped
/// content.
fn model_id(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|id| !id.is_empty() && croffle_proto::is_model(id) && guard::check(id).is_ok())
        .map(str::to_owned)
}

/// A reported label as [`plain`] keeps it, else `id`.
fn label(value: &Value, id: &str) -> String {
    value.as_str().and_then(plain).unwrap_or(id).to_owned()
}

/// `text` trimmed when it passes as a label: 1 to [`MAX_LABEL_CHARS`]
/// characters without control or invisible formatting characters or
/// credential-shaped content.
fn plain(text: &str) -> Option<&str> {
    let text = text.trim();
    let chars = text.chars().count();
    ((1..=MAX_LABEL_CHARS).contains(&chars)
        && !text.chars().any(invisible)
        && guard::check(text).is_ok())
    .then_some(text)
}

/// Control characters, line and paragraph separators, and characters that
/// change or hide how text around them reads (bidirectional controls,
/// zero-width and filler characters, variation selectors, tags).
pub(crate) fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// Reported effort levels: saved-effort syntax without credential-shaped
/// content, unique, at most [`MAX_EFFORTS`].
fn efforts<'a>(levels: impl Iterator<Item = &'a Value>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for level in levels.filter_map(Value::as_str) {
        if kept.len() == MAX_EFFORTS {
            break;
        }
        if croffle_proto::is_effort(level)
            && guard::check(level).is_ok()
            && !kept.iter().any(|known| known == level)
        {
            kept.push(level.to_owned());
        }
    }
    kept
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    account_id: i64,
    #[serde(default)]
    refresh: bool,
}

#[derive(Serialize)]
struct Listing<'a> {
    models: &'a [Model],
}

/// `POST /api/ai/models`.
pub(crate) async fn handle(State(state): State<AppState>, request: Request) -> Response {
    let start = Instant::now();
    if let Err(fault) = device(&state, request.headers()).await {
        return http::fault(fault);
    }
    let body: Ask = match read_json(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    match listed(&state, body.account_id, body.refresh.then_some(start)).await {
        Ok(models) => respond(StatusCode::OK, &Listing { models: &models }),
        Err(fault) => http::fault(fault),
    }
}

/// The models `body` asks for as [`handle`] answers them, for `/manage`.
pub(crate) async fn look(state: &AppState, body: Value) -> Result<Value, Fault> {
    let start = Instant::now();
    let body: Ask = serde_json::from_value(body).map_err(|_| Fault::Invalid)?;
    let models = listed(state, body.account_id, body.refresh.then_some(start)).await?;
    serde_json::to_value(Listing { models: &models }).map_err(|_| Fault::Unavailable)
}

async fn listed(
    state: &AppState,
    account: i64,
    since: Option<Instant>,
) -> Result<Arc<[Model]>, Fault> {
    if account <= 0 {
        return Err(Fault::Invalid);
    }
    // Answered at once instead of waiting for the login to let go.
    if state.ai.signing_in(account) {
        return Err(Fault::Conflict);
    }
    let _hold = state.ai.hold(account).await;
    // Loaded under the hold: removed meanwhile is unknown.
    let profile = data::profile(&state.pool, account).await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM croffle.ai_accounts WHERE id = $1")
            .bind(account)
            .fetch_optional(&state.pool)
            .await?;
    match status.as_deref() {
        Some("signed_in") => state.ai.models_since(&profile, since).await,
        Some(_) => Err(Fault::Conflict),
        None => Err(Fault::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CLI's output: `replies` as JSON lines.
    fn output(replies: &[Value]) -> std::io::Cursor<Vec<u8>> {
        let mut out = Vec::new();
        for reply in replies {
            out.extend(serde_json::to_vec(reply).expect("reply encodes"));
            out.push(b'\n');
        }
        std::io::Cursor::new(out)
    }

    /// The requests written to the CLI.
    fn requests(written: &[u8]) -> Vec<Value> {
        written
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).expect("request is JSON"))
            .collect()
    }

    async fn codex(replies: &[Value]) -> (Result<Vec<Model>, Fault>, Vec<Value>) {
        let mut stdin = Vec::new();
        let found = codex_models(&mut stdin, output(replies)).await;
        (found, requests(&stdin))
    }

    async fn claude(replies: &[Value]) -> (Result<Vec<Model>, Fault>, Vec<Value>) {
        let mut stdin = Vec::new();
        let found = claude_models(&mut stdin, output(replies)).await;
        (found, requests(&stdin))
    }

    fn model(id: &str, label: &str, efforts: &[&str], fast: bool, default: bool) -> Model {
        Model {
            id: id.to_owned(),
            label: label.to_owned(),
            efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
            fast,
            default,
            resolved: None,
        }
    }

    fn codex_entry(id: &str, default: bool, tiers: Value) -> Value {
        json!({
            "id": format!("preset-{id}"),
            "model": id,
            "displayName": id.to_uppercase(),
            "hidden": false,
            "isDefault": default,
            "supportedReasoningEfforts": [
                {"reasoningEffort": "level-a", "description": ""},
                {"reasoningEffort": "level-b", "description": ""},
            ],
            "defaultReasoningEffort": "level-a",
            "serviceTiers": tiers,
        })
    }

    fn signed_in() -> Value {
        json!({"id": 2, "result": {"account": {"type": "chatgpt"}}})
    }

    #[tokio::test]
    async fn pages_through_the_codex_catalog() {
        let (found, sent) = codex(&[
            json!({"id": 1, "result": {}}),
            json!({"method": "remoteControl/status/changed", "params": {}}),
            json!({"id": 9, "method": "item/tool/call", "params": {}}),
            signed_in(),
            json!({"id": 3, "result": {
                "data": [
                    codex_entry("model-a", true, json!([{"id": CODEX_FAST_TIER, "name": "", "description": ""}])),
                    {"model": "model-hidden", "displayName": "H", "hidden": true},
                    {"model": "bad model", "displayName": "X"},
                ],
                "nextCursor": "page-2",
            }}),
            json!({"id": 4, "result": {
                "data": [
                    codex_entry("model-b", true, json!([])),
                    {"model": "model-c", "displayName": "C",
                     "additionalSpeedTiers": [CODEX_FAST_SPEED]},
                    codex_entry("model-a", false, json!([])),
                ],
                "nextCursor": null,
            }}),
        ])
        .await;
        assert_eq!(
            found,
            Ok(vec![
                model("model-a", "MODEL-A", &["level-a", "level-b"], true, true),
                model("model-b", "MODEL-B", &["level-a", "level-b"], false, false),
                model("model-c", "C", &[], true, false),
            ])
        );
        let methods: Vec<_> = sent.iter().map(|line| line["method"].clone()).collect();
        assert_eq!(
            methods,
            [
                json!("initialize"),
                json!("initialized"),
                json!("account/read"),
                Value::Null,
                json!("model/list"),
                json!("model/list"),
            ]
        );
        assert_eq!(sent[3]["id"], 9);
        assert_eq!(sent[3]["error"]["code"], UNSUPPORTED);
        assert_eq!(
            sent[4]["params"],
            json!({"limit": PAGE, "includeHidden": false})
        );
        assert_eq!(sent[5]["params"]["cursor"], "page-2");
    }

    #[tokio::test]
    async fn refuses_signed_out_and_malformed_codex_answers() {
        let start = json!({"id": 1, "result": {}});
        let signed_out = json!({"id": 2, "result": {"account": null}});
        assert_eq!(
            codex(&[start.clone(), signed_out]).await.0,
            Err(Fault::Conflict)
        );
        let page = |cursor: Value| json!({"data": [], "nextCursor": cursor});
        for replies in [
            // Ends before answering.
            vec![start.clone(), signed_in()],
            vec![start.clone(), json!({"id": 2, "error": {"code": 1}})],
            vec![
                start.clone(),
                signed_in(),
                json!({"id": 3, "result": {"data": {}}}),
            ],
            vec![
                start.clone(),
                signed_in(),
                json!({"id": 3, "result": page(json!(7))}),
            ],
            vec![
                start.clone(),
                signed_in(),
                json!({"id": 3, "result": page(json!("x".repeat(MAX_CURSOR + 1)))}),
            ],
            // A cursor that comes back would page forever.
            vec![
                start.clone(),
                signed_in(),
                json!({"id": 3, "result": page(json!("again"))}),
                json!({"id": 4, "result": page(json!("again"))}),
            ],
        ] {
            assert_eq!(
                codex(&replies).await.0,
                Err(Fault::Unavailable),
                "{replies:?}"
            );
        }
    }

    #[tokio::test]
    async fn stops_paging_at_the_page_limit() {
        let mut replies = vec![json!({"id": 1, "result": {}}), signed_in()];
        for page in 0..MAX_PAGES {
            replies.push(json!({"id": page + 3, "result": {
                "data": [codex_entry(&format!("model-{page}"), false, json!([]))],
                "nextCursor": format!("page-{page}"),
            }}));
        }
        let (found, sent) = codex(&replies).await;
        assert_eq!(found.map(|models| models.len()), Ok(MAX_PAGES));
        assert_eq!(sent.len(), 3 + MAX_PAGES);
    }

    fn claude_entry(value: &str, resolved: &str) -> Value {
        json!({
            "value": value,
            "resolvedModel": resolved,
            "displayName": value.to_uppercase(),
            "description": "",
            "supportsEffort": true,
            "supportedEffortLevels": ["level-a", "level-b"],
            "supportsFastMode": true,
        })
    }

    fn initialized(models: Value, token: &str) -> Value {
        json!({"type": "control_response", "response": {
            "subtype": "success",
            "request_id": REQUEST,
            "response": {"models": models, "account": {"tokenSource": token}},
        }})
    }

    #[tokio::test]
    async fn reads_the_claude_initialize_models() {
        let mut no_effort = claude_entry("alias-c", "full-c");
        no_effort["supportsEffort"] = false.into();
        no_effort["supportsFastMode"] = Value::Null;
        let (found, sent) = claude(&[
            json!({"type": "system", "subtype": "status"}),
            json!({"type": "control_request", "request_id": "cli-1", "request": {"subtype": "x"}}),
            json!({"type": "control_response", "response": {"subtype": "success", "request_id": "other"}}),
            initialized(
                json!([
                    claude_entry(CLAUDE_DEFAULT, "full-b"),
                    claude_entry("alias-a", "full-a"),
                    claude_entry("alias-b", "full-b"),
                    claude_entry("alias-b2", "full-b"),
                    no_effort,
                ]),
                "oauth",
            ),
        ])
        .await;
        let found = found.expect("catalog");
        let summary: Vec<_> = found
            .iter()
            .map(|model| {
                (
                    model.id.as_str(),
                    model.efforts.len(),
                    model.fast,
                    model.default,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("alias-a", 2, true, false),
                ("alias-b", 2, true, true),
                ("alias-b2", 2, true, false),
                ("alias-c", 0, false, false),
            ]
        );
        assert!(found[1].runs("full-b") && found[1].runs("alias-b"));
        assert!(!found[0].runs("full-b"));
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["request"]["subtype"], "initialize");
        assert_eq!(sent[1]["response"]["subtype"], "error");
        assert_eq!(sent[1]["response"]["request_id"], "cli-1");
    }

    #[tokio::test]
    async fn refuses_signed_out_and_failed_claude_answers() {
        let models = json!([claude_entry("alias-a", "full-a")]);
        assert_eq!(
            claude(&[initialized(models.clone(), CLAUDE_NO_TOKEN)])
                .await
                .0,
            Err(Fault::Conflict)
        );
        let failed = json!({"type": "control_response", "response": {
            "subtype": "error", "request_id": REQUEST, "error": "x",
        }});
        for replies in [
            vec![failed],
            vec![json!({"type": "result", "subtype": "success"})],
            vec![initialized(json!({}), "oauth")],
            vec![],
        ] {
            assert_eq!(
                claude(&replies).await.0,
                Err(Fault::Unavailable),
                "{replies:?}"
            );
        }
    }

    #[test]
    fn lists_the_resolved_claude_default_when_no_alias_runs_it() {
        let found = claude_catalog(&json!({"models": [
            {"value": "lyra", "displayName": "Lyra", "resolvedModel": "claude-lyra-5-5"},
            {"value": "default", "displayName": "Default (recommended)",
             "resolvedModel": "claude-lyra-5-6", "description": "Private text",
             "supportsFastMode": true, "supportedEffortLevels": ["high", "invalid level"]},
            {"value": "claude-vega-4-2", "displayName": "Vega"},
        ]}))
        .expect("catalog");
        assert_eq!(found[0].label, "Lyra 5.5");
        assert!(!found[0].default);
        assert_eq!(found[1].label, "Vega 4.2");
        assert_eq!(
            found[2],
            model("claude-lyra-5-6", "Lyra 5.6", &["high"], true, true)
        );

        let only = claude_catalog(&json!({"models": [
            {"value": "default", "resolvedModel": "vendor:new", "displayName": "Default"}
        ]}))
        .expect("catalog");
        assert_eq!(only, [model("vendor:new", "vendor:new", &[], false, true)]);
    }

    #[test]
    fn ignores_hidden_or_unusable_claude_defaults() {
        let secret = format!("sk-{}-{}", "proj", "Ab1".repeat(14));
        let found = claude_catalog(&json!({"models": [
            {"value": "default"},
            {"value": "default", "resolvedModel": "default"},
            {"value": "default", "resolvedModel": "not a model"},
            {"value": "default", "resolvedModel": secret},
            {"value": "default", "resolvedModel": "hidden", "hidden": true},
            {"value": "hidden", "hidden": true},
            {"value": "visible", "displayName": "Visible"},
        ]}))
        .expect("catalog");
        assert_eq!(found, [model("visible", "Visible", &[], false, false)]);
    }

    #[test]
    fn labels_claude_families_with_their_version() {
        let row = |name: Value, resolved: Value, description: &str| {
            json!({
                "value": "lyra",
                "displayName": name,
                "description": description,
                "resolvedModel": resolved,
            })
        };
        // The shape a signed-in CLI reports for an alias of a family.
        let reported = claude_row(&row(
            json!("Lyra"),
            json!("claude-lyra-5-5"),
            "Lyra 5.5 · For complex work and everyday tasks · $4/$20 per Mtok",
        ))
        .expect("row");
        assert_eq!(
            (reported.id.as_str(), reported.label.as_str()),
            ("lyra", "Lyra 5.5")
        );
        assert_eq!(reported.resolved.as_deref(), Some("claude-lyra-5-5"));
        assert!(reported.runs("lyra") && reported.runs("claude-lyra-5-5"));

        let long = "L".repeat(MAX_LABEL_CHARS - 2);
        let long_description = format!("{long} 5.5");
        for (name, resolved, description, shown) in [
            ("Lyra", json!("claude-lyra-5-2"), "", "Lyra 5.2"),
            ("lyra", json!("claude-lyra-5-5"), "", "lyra 5.5"),
            ("Lyra", json!("claude-lyra-6"), "", "Lyra 6"),
            ("Lyra", json!("claude-lyra-12-10"), "", "Lyra 12.10"),
            ("Lyra", json!("claude-lyra-6-0"), "", "Lyra 6.0"),
            // A release date is no part of the version.
            ("Lyra", json!("claude-lyra-4-5-20251001"), "", "Lyra 4.5"),
            ("Lyra", json!("claude-lyra-4-20250514"), "", "Lyra 4"),
            ("Lyra", json!("claude-lyra-20250514"), "", "Lyra"),
            ("Lyra", json!("claude-lyra-4-5-2025"), "", "Lyra"),
            // Not a plain family ID: no version from it.
            ("Lyra", json!("claude-lyra-05-5"), "", "Lyra"),
            ("Lyra", json!("claude-lyra-5-5-1"), "", "Lyra"),
            ("Lyra", json!("claude-lyra-1000"), "", "Lyra"),
            ("Lyra", json!("claude-lyra-5-"), "", "Lyra"),
            ("Lyra", json!("claude-lyra"), "", "Lyra"),
            ("Lyra", json!("claude-Lyra-5"), "", "Lyra"),
            ("Lyra", json!("lyra-5-5"), "", "Lyra"),
            ("Lyra", json!("claude-lyra-5[1m]"), "", "Lyra"),
            ("Lyra", json!(7), "", "Lyra"),
            ("Lyra", Value::Null, "", "Lyra"),
            // Another family than the name: no version at all.
            ("Lyra", json!("claude-vega-5-5"), "Lyra 5.5 · x", "Lyra"),
            // A name that is not the bare family stays as reported.
            ("Lyra 5.5", json!("claude-lyra-5-5"), "", "Lyra 5.5"),
            ("Lyra 4", json!("claude-lyra-5-5"), "", "Lyra 4"),
            (
                "Lyra (long context)",
                json!("claude-lyra-5-5"),
                "Lyra (long context) 5.5",
                "Lyra (long context)",
            ),
            // Without a plain ID, the description's version, and only it.
            (
                "Lyra",
                Value::Null,
                "Lyra 5.5 · For work · $4/$20",
                "Lyra 5.5",
            ),
            ("Lyra", Value::Null, "Lyra 7", "Lyra 7"),
            (
                "Lyra",
                json!("claude-3-5-lyra-20241022"),
                "Lyra 3.5 · x",
                "Lyra 3.5",
            ),
            ("Lyra", Value::Null, "Lyra 5.5, fast", "Lyra"),
            ("Lyra", Value::Null, "Lyra 5.5.1 · x", "Lyra"),
            ("Lyra", Value::Null, "Lyra 2025-05-14 · x", "Lyra"),
            ("Lyra", Value::Null, "Lyra 20250514", "Lyra"),
            ("Lyra", Value::Null, "Lyra  5.5", "Lyra"),
            ("Lyra", Value::Null, "Lyra5.5", "Lyra"),
            ("Lyra", Value::Null, "lyra 5.5", "Lyra"),
            ("Lyra", Value::Null, "For complex work · $4/$20", "Lyra"),
            ("Lyra Plus", Value::Null, "Lyra Plus 5.5", "Lyra Plus"),
            // A versioned label too long to keep.
            (&*long, Value::Null, &*long_description, &*long),
        ] {
            let found = claude_row(&row(json!(name), resolved.clone(), description)).expect("row");
            assert_eq!(found.label, shown, "{name} {resolved} {description}");
            assert_eq!(found.id, "lyra");
        }
        // No usable name: the ID, without a version.
        for name in [Value::Null, json!(""), json!("Lyra\u{200B}")] {
            let found = claude_row(&row(name, json!("claude-lyra-5-5"), "Lyra 5.5")).expect("row");
            assert_eq!(found.label, "lyra");
        }
        let mut missing = row(json!("Lyra"), json!("claude-lyra-5-5"), "");
        missing["description"] = Value::Null;
        assert_eq!(claude_row(&missing).expect("row").label, "Lyra 5.5");
        missing["resolvedModel"] = Value::Null;
        assert_eq!(claude_row(&missing).expect("row").label, "Lyra");
    }

    #[test]
    fn keeps_only_checked_fields() {
        let long = "l".repeat(MAX_LABEL_CHARS + 1);
        for (shown, kept) in [
            (json!("  Model A  "), "Model A"),
            (
                json!("é".repeat(MAX_LABEL_CHARS)),
                &*"é".repeat(MAX_LABEL_CHARS),
            ),
            (json!(long), "model-a"),
            (json!(""), "model-a"),
            (json!("   "), "model-a"),
            (json!(7), "model-a"),
            (json!("Model\nA"), "model-a"),
            (json!("Model \u{202E}A"), "model-a"),
            (json!("Model\u{200B}A"), "model-a"),
            (json!("Model \u{E0041}"), "model-a"),
        ] {
            assert_eq!(label(&shown, "model-a"), kept, "{shown}");
        }
        for bad in [
            json!(""),
            json!("-x"),
            json!("a b"),
            json!("a/b"),
            json!(1),
            Value::Null,
        ]
        .into_iter()
        .chain([json!("m".repeat(croffle_proto::MAX_MODEL_BYTES + 1))])
        {
            assert_eq!(model_id(&bad), None, "{bad}");
        }
        assert_eq!(
            model_id(&json!("vendor:model-1.5")).as_deref(),
            Some("vendor:model-1.5")
        );
        let levels = [
            json!("low"),
            json!("High"),
            json!("low"),
            json!(""),
            json!("e".repeat(croffle_proto::MAX_EFFORT_BYTES + 1)),
            json!(3),
            json!("level_2-b"),
        ];
        assert_eq!(efforts(levels.iter()), ["low", "level_2-b"]);
        let many: Vec<_> = (0..MAX_EFFORTS + 4)
            .map(|n| json!(format!("e{n}")))
            .collect();
        assert_eq!(efforts(many.iter()).len(), MAX_EFFORTS);
    }

    #[test]
    fn keeps_unique_models_within_bounds() {
        let mut found = Found::default();
        found.push(Some(model("model-a", "A", &[], false, true)));
        found.push(None);
        found.push(Some(model("model-a", "A again", &[], true, false)));
        found.push(Some(model("model-b", "B", &[], false, true)));
        assert_eq!(
            found.models,
            [
                model("model-a", "A", &[], false, true),
                model("model-b", "B", &[], false, false),
            ]
        );
        for n in 0..MAX_MODELS + 5 {
            found.push(Some(model(&format!("extra-{n}"), "E", &[], false, false)));
        }
        assert!(found.full());
        assert_eq!(found.models.len(), MAX_MODELS);
    }

    #[test]
    fn serializes_the_wire_fields_only() {
        let mut alias = model("alias-a", "A", &["low"], true, true);
        alias.resolved = Some("full-a".to_owned());
        assert_eq!(
            serde_json::to_value(Listing { models: &[alias] }).expect("encodes"),
            json!({"models": [{"id": "alias-a", "label": "A", "efforts": ["low"],
                               "fast": true, "default": true}]})
        );
    }

    fn entry(dir: &str, found: Result<Arc<[Model]>, Fault>) -> Entry {
        Entry {
            dir: dir.to_owned(),
            at: Instant::now(),
            found,
        }
    }

    #[test]
    fn answers_are_kept_per_profile_for_their_lifetime() {
        let models: Arc<[Model]> = Arc::from(vec![model("model-a", "A", &[], false, false)]);
        let kept = entry("dir-a", Ok(models.clone()));
        assert_eq!(kept.fresh("dir-a", kept.at), Some(Ok(models.clone())));
        assert_eq!(
            kept.fresh("dir-a", kept.at + FRESH - Duration::from_secs(1)),
            Some(Ok(models))
        );
        assert_eq!(kept.fresh("dir-a", kept.at + FRESH), None);
        // Another profile directory is another login.
        assert_eq!(kept.fresh("dir-b", kept.at), None);
        let failed = entry("dir-a", Err(Fault::Unavailable));
        assert_eq!(
            failed.fresh("dir-a", failed.at),
            Some(Err(Fault::Unavailable))
        );
        assert_eq!(failed.fresh("dir-a", failed.at + RETRY), None);
    }

    #[tokio::test]
    async fn overlapping_refreshes_share_a_probe_but_not_another_profiles_answer() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("temporary directory");
        let cli = dir.path().join("claude");
        let answer = initialized(json!([{"value": "new"}]), "oauth");
        // A second invocation fails, making a duplicate probe observable.
        let script =
            format!("#!/bin/sh\nread -r line\nmkdir \"$HOME/probed\" || exit 1\necho '{answer}'\n");
        fs::write(&cli, script).expect("write fake");
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).expect("executable");
        let ai = Ai::new(dir.path().join("ai")).with_bins(cli.clone(), cli);
        let mut profile = Profile {
            id: 1,
            provider: Provider::Claude,
            dir: "a".repeat(32),
        };
        let _hold = ai.hold(profile.id).await;
        ai.profile_dir(&profile.dir).expect("profile");
        let start = Some(Instant::now());
        let (first, second) = tokio::join!(
            ai.models_since(&profile, start),
            ai.models_since(&profile, start)
        );
        assert_eq!(first.expect("first probe")[0].id, "new");
        assert_eq!(second.expect("shared probe")[0].id, "new");
        profile.dir = "b".repeat(32);
        assert_eq!(ai.models_since(&profile, start).await, Err(Fault::Conflict));
    }

    #[tokio::test]
    async fn keeps_a_bounded_set_of_accounts() {
        let catalog = Catalog::default();
        {
            let (_permit, first) = catalog.slot(1).await.expect("slot");
            *first.lock().await = Some(entry("dir-1", Err(Fault::Unavailable)));
            let (_other, same) = catalog.slot(1).await.expect("same account");
            assert!(Arc::ptr_eq(&first, &same));
            catalog.forget(1);
            let (_new, fresh) = catalog.slot(1).await.expect("new login");
            assert!(!Arc::ptr_eq(&first, &fresh));
        }

        // Fill every slot. A new account waits rather than starting a
        // separate probe for each concurrent request.
        let mut held = Vec::new();
        for account in 1..=MAX_ACCOUNTS as i64 {
            let lease = catalog.slot(account).await.expect("slot");
            if account > 1 {
                *lease.1.lock().await = Some(entry("dir", Err(Fault::Unavailable)));
            }
            held.push(lease);
        }
        tokio::select! {
            biased;
            _ = catalog.slot(1000) => panic!("no free slot"),
            () = std::future::ready(()) => {}
        }
        // Once idle, the oldest entry (an empty one first) makes room.
        drop(held);
        let (_permit, kept) = catalog.slot(1000).await.expect("room made");
        let (_other, same) = catalog.slot(1000).await.expect("same account");
        assert!(Arc::ptr_eq(&kept, &same));
        let slots = catalog.slots();
        assert_eq!(slots.len(), MAX_ACCOUNTS);
        assert!(!slots.contains_key(&1));
    }
}
