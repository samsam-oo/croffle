//! The engine-served web UI: the built `index.html` at `/` and at the
//! address of each page of the app (`/chats`, `/chats/new`, `/chats/new-bot`,
//! `/chats/inbox`, `/chats/<id>`, `/chats/<id>/messages/<cursor>`,
//! `/chats/<id>/screen/<node>`, `/chats/<id>/browser/<node>`, also with
//! `/bots/<id>`, `/chats/people`
//! and its `other`, `create`, and `join` pages, `/chats/shared/<room>`, `/settings`,
//! `/settings/<section>`, `/settings/<section>/items/<item>`, and
//! `/settings/<section>/<id>`, for some also with `/<view>`), and the files
//! directly inside its `assets/` directory at `/assets/<name>`.
//!
//! The UI is read once at startup from [`WEB_ROOT`] (default
//! [`DEFAULT_WEB_ROOT`], relative to the working directory) into memory, so
//! no request ever touches the file system: a request path can only name a
//! file that was loaded, which rules out traversal, symlink, and
//! time-of-check races by construction. Only regular files whose names
//! consist of ASCII letters, digits, `_`, `-`, and `.` (not leading) and
//! whose extension has a known media type are loaded; directories, symlinks,
//! hidden files, and other names are left out. An unset [`WEB_ROOT`] whose
//! default directory does not exist means an engine without UI; an
//! explicitly configured root must load.
//!
//! The document gets [`DOCUMENT_CSP`], which allows scripts, styles, fonts,
//! and connections (HTTP and same-origin WebSocket) only from the engine's
//! own origin, plus the Tauri v2 IPC endpoints. Hashed assets are cached as
//! immutable; the document and stable worker URL are never cached. Every UI response forbids
//! cross-origin embedding. There is no fallback document: a page address has
//! one exact spelling, and every other path, including unknown `/api/...`
//! routes, stays a JSON `404`. Only the new chat takes a query, the bots it
//! is for as `/chats/new?bots=<id>,<id>`; any other query of a page address
//! redirects to the same address without it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};

use crate::Fault;
use crate::config::{ConfigError, read_var};
use crate::http;

/// Variable naming the directory of the built web UI (optional).
pub const WEB_ROOT: &str = "CROFFLE_WEB_ROOT";
/// Web root used when [`WEB_ROOT`] is not set.
pub const DEFAULT_WEB_ROOT: &str = "web/dist";
/// Content security policy of the UI document.
pub const DOCUMENT_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self' data:; font-src 'self'; \
    connect-src 'self' ipc: http://ipc.localhost; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'";
/// `Cache-Control` of the content-hashed files under `/assets/`.
pub const ASSET_CACHE: &str = "public, max-age=31536000, immutable";
/// Largest file that is loaded, in bytes.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Largest total size of the loaded UI, in bytes.
pub const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// Most files loaded from `assets/`.
pub const MAX_ASSETS: usize = 1024;

/// Routes of the document. The app reads the page from the address, so a
/// reload or a copied link needs the document there too. A parameter matches
/// any segment; [`WebAssets::page`] checks its shape.
pub(crate) const PAGE_ROUTES: [&str; 33] = [
    "/",
    "/chats",
    NEW_CHAT,
    NEW_BOT,
    INBOX,
    PEOPLE,
    JOIN_ROOM,
    "/chats/shared/{room}",
    "/chats/{chat}",
    "/chats/{chat}/messages/{cursor}",
    "/chats/{chat}/screen/{node}",
    "/chats/{chat}/browser/{node}",
    "/chats/{chat}/browser/{node}/bots/{bot}",
    "/settings",
    "/settings/{section}",
    "/settings/{section}/items/{item}",
    "/settings/bot-settings/{bot}",
    "/settings/bot-settings/{bot}/{view}",
    "/settings/channels/{channel}",
    "/settings/channels/{channel}/{view}",
    "/settings/nodes/{node}",
    "/settings/nodes/{node}/scopes",
    "/settings/devices/{device}",
    "/settings/ai-accounts/{account}",
    "/settings/ai-accounts/{account}/edit",
    "/settings/mcp/{server}",
    "/settings/mcp/{server}/{view}",
    "/settings/integrations/{app}",
    "/settings/integrations/{app}/{view}",
    "/settings/skills/{skill}",
    "/settings/schedules/{schedule}",
    "/settings/schedules/{schedule}/edit",
    "/settings/schedules/bots/{bot}",
];

/// Address of a new chat, the only page that takes a query.
const NEW_CHAT: &str = "/chats/new";
const NEW_BOT: &str = "/chats/new-bot";
const INBOX: &str = "/chats/inbox";
const PEOPLE: &str = "/chats/people";
const JOIN_ROOM: &str = "/chats/people/join";
/// Start of the query field naming the bots a new chat is for, lead first.
const BOTS_FIELD: &str = "bots=";
const WEB_ROOT_MAX_LEN: usize = 4096;
/// Longest section name in a Settings address, in bytes.
const MAX_SECTION_LEN: usize = 32;
/// Length of the hexadecimal ID of a shared room, channel, MCP server, or integration.
const HEX_ID_LEN: usize = 32;
/// Most bots a new chat's address names: the most members of a group chat.
const MAX_PAGE_BOTS: usize = 64;
/// The sections and items of `/settings/<section>/items/<item>`, the places
/// a search in Settings opens. Those of a bot are views of its page instead.
const SEARCH_ITEMS: &[(&str, &str)] = &[
    ("general", "theme"),
    ("general", "language"),
    ("general", "reports"),
    ("general", "auto-topic"),
    ("general", "reply-finished"),
    ("general", "helper-model"),
    ("shortcuts", "shortcuts"),
    ("appearance", "theme"),
    ("privacy", "reports"),
    ("ai-accounts", "accounts"),
    ("usage", "usage"),
    ("server", "server"),
    ("nodes", "nodes"),
    ("devices", "devices"),
    ("members", "members"),
    ("federation", "federation"),
    ("mcp", "mcp"),
    ("integrations", "mcp"),
    ("integrations", "integrations"),
    ("integrations", "app-provider"),
    ("vault", "vault-items"),
    ("vault", "vault-providers"),
    ("vault", "vault-trusted-sites"),
    ("vault", "vault-activity"),
    ("schedules", "schedules"),
    ("skills", "skills"),
    ("channels", "channels"),
    ("notifications", "reply-finished"),
    ("notifications", "security-key-read"),
    ("helper-model", "helper-model"),
    ("archived-chats", "archived-chats"),
    ("hidden-chats", "hidden-chats"),
    ("hidden-chats", "hidden-by-default"),
];
/// Largest ID in a page address: the largest integer the app holds exactly.
const MAX_PAGE_ID: u64 = (1 << 53) - 1;
/// Largest message cursor in a page address: the largest signed 64-bit
/// integer, which the app reads as a big integer.
const MAX_MESSAGE_CURSOR: u64 = i64::MAX.unsigned_abs();
const MAX_NAME_LEN: usize = 128;
const INDEX: &str = "index.html";
const ASSETS: &str = "assets";
const HTML: &str = "text/html; charset=utf-8";
const CROSS_ORIGIN_OPENER_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-opener-policy");
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");

/// Where the web UI is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebRoot {
    /// [`WEB_ROOT`] is unset: [`DEFAULT_WEB_ROOT`], skipped when absent.
    Default,
    /// [`WEB_ROOT`] names this directory, which must load.
    Configured(PathBuf),
}

impl WebRoot {
    /// Reads [`WEB_ROOT`] through `lookup`.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Self, ConfigError> {
        Ok(read_var(lookup, WEB_ROOT, WEB_ROOT_MAX_LEN)?
            .map_or(Self::Default, |path| Self::Configured(path.into())))
    }

    /// Loads the UI: `Ok(None)` only for an absent default root.
    pub fn load(&self) -> Result<Option<WebAssets>, WebError> {
        match self {
            Self::Default => {
                let root = Path::new(DEFAULT_WEB_ROOT);
                match fs::metadata(root) {
                    Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
                    _ => WebAssets::load(root).map(Some),
                }
            }
            Self::Configured(root) => WebAssets::load(root).map(Some),
        }
    }
}

/// The loaded UI. Cheap to clone.
#[derive(Clone)]
pub struct WebAssets {
    shared: Arc<Loaded>,
}

struct Loaded {
    index: Bytes,
    assets: HashMap<String, Asset>,
}

struct Asset {
    body: Bytes,
    media_type: &'static str,
}

impl WebAssets {
    /// Reads `root/index.html` and the servable files directly in
    /// `root/assets/` (which may be absent).
    pub fn load(root: &Path) -> Result<Self, WebError> {
        let mut budget = MAX_TOTAL_BYTES;
        let index = read_regular(&root.join(INDEX), &mut budget)?;
        let mut assets = HashMap::new();
        let dir = root.join(ASSETS);
        let entries = match fs::symlink_metadata(&dir) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(WebError::Unreadable(err.kind())),
            Ok(meta) if meta.is_dir() => Some(fs::read_dir(&dir).map_err(WebError::from)?),
            Ok(_) => return Err(WebError::NotRegular),
        };
        for entry in entries.into_iter().flatten() {
            let entry = entry?;
            // `file_type` does not follow symlinks.
            if !entry.file_type()?.is_file() {
                continue;
            }
            let file_name = entry.file_name();
            let Some((name, media_type)) = file_name.to_str().and_then(servable) else {
                continue;
            };
            if assets.len() == MAX_ASSETS {
                return Err(WebError::TooMany);
            }
            let body = read_regular(&entry.path(), &mut budget)?;
            assets.insert(name.to_owned(), Asset { body, media_type });
        }
        Ok(Self {
            shared: Arc::new(Loaded { index, assets }),
        })
    }

    /// Number of files loaded from `assets/`.
    pub fn asset_count(&self) -> usize {
        self.shared.assets.len()
    }
}

impl fmt::Debug for WebAssets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebAssets")
            .field("assets", &self.asset_count())
            .finish_non_exhaustive()
    }
}

/// Reads one regular file of at most [`MAX_FILE_BYTES`], charging its size
/// to `budget`.
fn read_regular(path: &Path, budget: &mut u64) -> Result<Bytes, WebError> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(WebError::NotRegular);
    }
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(WebError::NotRegular);
    }
    let limit = MAX_FILE_BYTES.min(*budget);
    if meta.len() > limit {
        return Err(WebError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    let len = u64::try_from(bytes.len()).map_err(|_| WebError::TooLarge)?;
    if len > limit {
        return Err(WebError::TooLarge);
    }
    *budget -= len;
    Ok(Bytes::from(bytes))
}

/// The name and media type of a file name that may be served.
fn servable(name: &str) -> Option<(&str, &'static str)> {
    let bytes = name.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= MAX_NAME_LEN
        && !name.starts_with('.')
        && !name.contains("..")
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if !valid {
        return None;
    }
    let (_, extension) = name.rsplit_once('.')?;
    Some((name, media_type(extension)?))
}

fn media_type(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        // Character tables of PDF.js.
        "bcmap" => "application/octet-stream",
        _ => return None,
    })
}

/// Why the UI could not be loaded. Never carries a path or file content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebError {
    /// A file or directory could not be read.
    Unreadable(io::ErrorKind),
    /// `index.html` or `assets` is not a regular file or directory.
    NotRegular,
    /// A file exceeds [`MAX_FILE_BYTES`] or all exceed [`MAX_TOTAL_BYTES`].
    TooLarge,
    /// `assets/` holds more than [`MAX_ASSETS`] servable files.
    TooMany,
}

impl From<io::Error> for WebError {
    fn from(err: io::Error) -> Self {
        Self::Unreadable(err.kind())
    }
}

impl fmt::Display for WebError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(kind) => write!(f, "{WEB_ROOT}: cannot read the web UI ({kind})"),
            Self::NotRegular => write!(
                f,
                "{WEB_ROOT}: index.html must be a regular file and assets a directory"
            ),
            Self::TooLarge => write!(f, "{WEB_ROOT}: the web UI is too large"),
            Self::TooMany => write!(f, "{WEB_ROOT}: assets holds too many files"),
        }
    }
}

impl std::error::Error for WebError {}

impl WebAssets {
    /// `GET` of a [`PAGE_ROUTES`] address: the document, or with a query the
    /// page does not take a redirect to its exact address. The raw path is
    /// checked as is, so an encoded or unusual spelling is no page.
    pub(crate) fn page(&self, uri: &Uri) -> Response {
        if !is_page(uri.path()) {
            return not_found();
        }
        if let Some(query) = uri.query() {
            if uri.path() != NEW_CHAT {
                return see_other(uri.path());
            }
            if !query.strip_prefix(BOTS_FIELD).is_some_and(is_bot_list) {
                return match sole_bot_list(query) {
                    Some(bots) => see_other(&format!("{NEW_CHAT}?{BOTS_FIELD}{bots}")),
                    None => see_other(NEW_CHAT),
                };
            }
        }
        let mut response = file(self.shared.index.clone(), HTML);
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(DOCUMENT_CSP),
        );
        headers.insert(
            CROSS_ORIGIN_OPENER_POLICY,
            HeaderValue::from_static("same-origin"),
        );
        response
    }

    /// `GET /assets/{name}`. The raw path is looked up as is, so encoded or
    /// unusual names never match a loaded file.
    pub(crate) fn asset(&self, uri: &Uri) -> Response {
        if uri.query().is_some() {
            return http::fault(Fault::Invalid);
        }
        let Some(asset) = uri
            .path()
            .strip_prefix("/assets/")
            .and_then(|name| self.shared.assets.get(name))
        else {
            return not_found();
        };
        let mut response = file(asset.body.clone(), asset.media_type);
        // The push worker has a stable name rather than a content hash.
        // Keep the default no-store policy so updates reach installed apps.
        if uri.path() != "/assets/notifications.js" {
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static(ASSET_CACHE));
        }
        response
    }
}

/// Redirects to `address`: a path that passed [`is_page`], for a new chat
/// also with a list that passed [`is_bot_list`]. Such a path starts with
/// exactly one slash, so the target stays on the engine's origin. The browser
/// keeps the fragment, which may hold a pairing token.
fn see_other(address: &str) -> Response {
    let Ok(location) = HeaderValue::from_str(address) else {
        return not_found();
    };
    (StatusCode::SEE_OTHER, [(header::LOCATION, location)]).into_response()
}

/// The bots that `query` names in its only `bots=` field, whose commas may be
/// percent-encoded; `None` for a repeated field or anything but a bot list.
fn sole_bot_list(query: &str) -> Option<String> {
    let mut lists = query
        .split('&')
        .filter_map(|field| field.strip_prefix(BOTS_FIELD));
    let (Some(list), None) = (lists.next(), lists.next()) else {
        return None;
    };
    let list = list.replace("%2C", ",").replace("%2c", ",");
    is_bot_list(&list).then_some(list)
}

/// Whether `path` is the address of a page of the app: the start page, the
/// chats, a new bot, one chat or a new one, a place in a chat, the settings,
/// a section, or an item of a section. Whether what it names exists is for
/// the app to say.
fn is_page(path: &str) -> bool {
    if matches!(
        path,
        "/" | "/chats" | NEW_CHAT | NEW_BOT | INBOX | PEOPLE | JOIN_ROOM | "/settings"
    ) {
        return true;
    }
    if let Some(page) = path.strip_prefix("/chats/") {
        return is_chat_page(page);
    }
    path.strip_prefix("/settings/")
        .is_some_and(|page| match page.split_once('/') {
            Some((section, item)) => is_settings_item(section, item),
            None => is_section(page),
        })
}

/// Whether `page` is the address of a chat below `/chats/`, also with a
/// message, a node's screen, or a browser in it. A browser is a node's or the
/// default one, of the chat's lead or of the bot named.
fn is_chat_page(page: &str) -> bool {
    let Some((chat, place)) = page.split_once('/') else {
        return is_decimal(page, MAX_PAGE_ID);
    };
    if chat == "shared" {
        return is_hex_id(place);
    }
    let Some((view, target)) = place.split_once('/') else {
        return false;
    };
    is_decimal(chat, MAX_PAGE_ID)
        && match view {
            "messages" => is_decimal(target, MAX_MESSAGE_CURSOR),
            "screen" => is_decimal(target, MAX_PAGE_ID),
            "browser" => {
                let (node, bot) = match target.split_once("/bots/") {
                    Some((node, bot)) => (node, Some(bot)),
                    None => (target, None),
                };
                (node == "default" || is_decimal(node, MAX_PAGE_ID))
                    && bot.is_none_or(|bot| is_decimal(bot, MAX_PAGE_ID))
            }
            _ => false,
        }
}

/// One to [`MAX_PAGE_BOTS`] different IDs joined by single commas. An ID has
/// one spelling, so equal IDs are equal texts.
fn is_bot_list(list: &str) -> bool {
    list.split(',').count() <= MAX_PAGE_BOTS
        && list.split(',').enumerate().all(|(index, bot)| {
            is_decimal(bot, MAX_PAGE_ID) && !list.split(',').take(index).any(|other| other == bot)
        })
}

/// Whether `item` is the address of an item below the Settings `section`:
/// its ID, or `new` where the app adds one, and for some a view of it; or
/// `items/` and one of the section's [`SEARCH_ITEMS`].
fn is_settings_item(section: &str, item: &str) -> bool {
    let (id, view) = match item.split_once('/') {
        Some((id, view)) => (id, Some(view)),
        None => (item, None),
    };
    match (section, id) {
        (_, "items") => view.is_some_and(|item| SEARCH_ITEMS.contains(&(section, item))),
        ("channels", "new") => matches!(
            view,
            None | Some("discord" | "slack" | "incoming" | "outgoing")
        ),
        ("channels", _) => {
            is_hex_id(id)
                && matches!(
                    view,
                    None | Some("answers" | "access" | "bots" | "setup" | "events")
                )
        }
        ("ai-accounts" | "mcp" | "schedules" | "skills", "new") => view.is_none(),
        // The list, of one bot alone.
        ("schedules", "bots") => view.is_some_and(|bot| is_decimal(bot, MAX_PAGE_ID)),
        ("ai-accounts" | "schedules", _) => {
            is_decimal(id, MAX_PAGE_ID) && matches!(view, None | Some("edit"))
        }
        ("nodes", _) => is_decimal(id, MAX_PAGE_ID) && matches!(view, None | Some("scopes")),
        ("devices" | "skills", _) => is_decimal(id, MAX_PAGE_ID) && view.is_none(),
        ("bot-settings", _) => {
            is_decimal(id, MAX_PAGE_ID)
                && matches!(
                    view,
                    None | Some(
                        "model-order"
                            | "images"
                            | "approvals"
                            | "permissions"
                            | "asking"
                            | "learning"
                            | "delete-bot"
                            | "channels"
                            | "connected-apps"
                            | "app-inbox"
                    )
                )
        }
        ("mcp", _) => is_hex_id(id) && matches!(view, None | Some("access" | "signin" | "edit")),
        ("integrations", _) => {
            id.strip_prefix("app_").is_some_and(is_hex_id)
                && matches!(view, None | Some("access" | "edit"))
        }
        _ => false,
    }
}

/// Exactly [`HEX_ID_LEN`] lowercase hexadecimal digits.
fn is_hex_id(text: &str) -> bool {
    text.len() == HEX_ID_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A positive decimal without sign or leading zeros, at most `max`.
fn is_decimal(text: &str, max: u64) -> bool {
    !text.starts_with('0')
        && text.bytes().all(|b| b.is_ascii_digit())
        && text.parse::<u64>().is_ok_and(|value| value <= max)
}

/// Lowercase ASCII words joined by single hyphens, such as `bot-settings`.
fn is_section(name: &str) -> bool {
    name.len() <= MAX_SECTION_LEN
        && name
            .split('-')
            .all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase()))
}

fn not_found() -> Response {
    http::json(StatusCode::NOT_FOUND, r#"{"error":"not_found"}"#)
}

fn file(body: Bytes, media_type: &'static str) -> Response {
    let mut response = (StatusCode::OK, Body::from(body)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(media_type));
    headers.insert(
        CROSS_ORIGIN_RESOURCE_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    response
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A fresh directory under the system temp directory, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "croffle-web-test-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("create a temp dir");
            Self(path)
        }

        fn write(&self, relative: &str, contents: &[u8]) {
            let path = self.0.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent dirs");
            }
            fs::write(path, contents).expect("write a test file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn loads_only_servable_regular_files() {
        let dir = TempDir::new();
        dir.write("index.html", b"<!doctype html>");
        dir.write("secret.txt", b"not served");
        dir.write("assets/index-AbC_1-x.js", b"export {};");
        dir.write("assets/style.css", b"body{}");
        dir.write("assets/.hidden.js", b"hidden");
        dir.write("assets/notes.txt", b"unknown type");
        dir.write("assets/noextension", b"x");
        dir.write("assets/nested/inner.js", b"nested");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.0.join("secret.txt"), dir.0.join("assets/link.js"))
            .expect("create a symlink");

        let web = WebAssets::load(&dir.0).expect("load the UI");
        let mut names: Vec<&str> = web.shared.assets.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["index-AbC_1-x.js", "style.css"]);
        assert_eq!(&web.shared.index[..], b"<!doctype html>");
        assert_eq!(
            web.shared.assets["style.css"].media_type,
            "text/css; charset=utf-8"
        );
    }

    #[test]
    fn a_missing_assets_directory_is_empty() {
        let dir = TempDir::new();
        dir.write("index.html", b"ok");
        assert_eq!(WebAssets::load(&dir.0).map(|web| web.asset_count()), Ok(0));
    }

    #[test]
    fn broken_roots_fail_without_naming_paths() {
        let dir = TempDir::new();
        let missing = WebRoot::Configured(dir.0.join("missing"))
            .load()
            .expect_err("a missing configured root fails");
        assert_eq!(missing, WebError::Unreadable(io::ErrorKind::NotFound));
        let shown = missing.to_string();
        assert!(!shown.contains("croffle-web-test"), "{shown}");

        fs::create_dir(dir.0.join("index.html")).expect("create a dir");
        assert_eq!(
            WebAssets::load(&dir.0).err(),
            Some(WebError::NotRegular),
            "index.html is a directory"
        );

        let flat = TempDir::new();
        flat.write("index.html", b"ok");
        flat.write("assets", b"not a directory");
        assert_eq!(WebAssets::load(&flat.0).err(), Some(WebError::NotRegular));
    }

    #[test]
    fn oversized_files_are_refused() {
        let dir = TempDir::new();
        dir.write("index.html", b"ok");
        dir.write("assets/big.js", b"");
        File::options()
            .write(true)
            .open(dir.0.join("assets/big.js"))
            .and_then(|file| file.set_len(MAX_FILE_BYTES + 1))
            .expect("grow the file");
        assert_eq!(WebAssets::load(&dir.0).err(), Some(WebError::TooLarge));
    }

    #[test]
    fn names_and_media_types_are_strict() {
        assert_eq!(
            servable("index-D3x_9.js"),
            Some(("index-D3x_9.js", "text/javascript; charset=utf-8"))
        );
        assert_eq!(
            servable("_helpers-1.mjs").map(|(_, media)| media),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(
            servable("geist.woff2").map(|(_, media)| media),
            Some("font/woff2")
        );
        assert_eq!(
            servable("KSCms-UHC-H-i6eA63f9.bcmap").map(|(_, media)| media),
            Some("application/octet-stream")
        );
        let long = format!("{}.js", "a".repeat(MAX_NAME_LEN));
        for bad in [
            "",
            ".js",
            ".env.js",
            "a..js",
            "a/b.js",
            "a\\b.js",
            "a%2fb.js",
            "a b.js",
            "index.html",
            "map.js.map",
            "README",
            "x.JS",
            long.as_str(),
        ] {
            assert_eq!(servable(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn page_addresses_have_one_exact_spelling() {
        for page in [
            "/",
            "/chats",
            "/chats/new",
            "/chats/new-bot",
            "/chats/inbox",
            "/chats/1",
            "/chats/16",
            "/chats/9007199254740991",
            "/chats/16/messages/1",
            "/chats/16/messages/9007199254740993",
            "/chats/9007199254740991/messages/9223372036854775807",
            "/chats/16/screen/3",
            "/chats/9007199254740991/screen/9007199254740991",
            "/chats/16/browser/default",
            "/chats/16/browser/3",
            "/chats/16/browser/default/bots/9",
            "/chats/16/browser/3/bots/9007199254740991",
            "/settings",
            "/settings/appearance",
            "/settings/bot-settings",
            "/settings/bot-settings/2",
        ] {
            assert!(is_page(page), "{page:?}");
        }
        let long = format!("/settings/{}", "a".repeat(MAX_SECTION_LEN + 1));
        for other in [
            "",
            "//",
            "/chat",
            "/chats/",
            "/chats/0",
            "/chats/016",
            "/chats/+16",
            "/chats/-1",
            "/chats/1.0",
            "/chats/%31",
            "/chats/New",
            "/chats/New-bot",
            "/chats/new%2Dbot",
            "/chats/new-bot/",
            "/chats/new-bot/messages/1",
            "/chats/Inbox",
            "/chats/inbox/",
            "/chats/inbox/messages/1",
            "/chats/list",
            "/chats/16/",
            "/chats/16/17",
            "/chats/9007199254740992",
            "/chats/18446744073709551617",
            "/chats/messages/1",
            "/chats//messages/1",
            "/chats/0/messages/1",
            "/chats/016/messages/1",
            "/chats/new/messages/1",
            "/chats/%31/messages/1",
            "/chats/9007199254740992/messages/1",
            "/chats/16/messages",
            "/chats/16/messages/",
            "/chats/16/messages/0",
            "/chats/16/messages/01",
            "/chats/16/messages/+1",
            "/chats/16/messages/-1",
            "/chats/16/messages/1.0",
            "/chats/16/messages/%31",
            "/chats/16/messages/last",
            "/chats/16/messages/1/",
            "/chats/16/messages/1/2",
            "/chats/16/messages/1/messages/2",
            "/chats/16/messages/9223372036854775808",
            "/chats/16/messages/18446744073709551617",
            "/chats/16/Messages/1",
            "/chats/16/message/1",
            "/chats/new/",
            "/chats/new/bots",
            "/chats/new/bots/7",
            "/chats/new/bots/9,7",
            "/chats/new/screen/3",
            "/chats/new/browser/default",
            "/chats/16/bots/7",
            "/chats/16/screen",
            "/chats/16/screen/",
            "/chats/16/screen/0",
            "/chats/16/screen/03",
            "/chats/16/screen/default",
            "/chats/16/screen/9007199254740992",
            "/chats/16/screen/3/",
            "/chats/16/screen/3/bots/9",
            "/chats/16/Screen/3",
            "/chats/016/screen/3",
            "/chats/16//screen/3",
            "/chats/16/browser",
            "/chats/16/browser/",
            "/chats/16/browser/0",
            "/chats/16/browser/Default",
            "/chats/16/browser/9007199254740992",
            "/chats/16/browser/default/",
            "/chats/16/browser/3/9",
            "/chats/16/browser/3/bots",
            "/chats/16/browser/3/bots/",
            "/chats/16/browser/3/bots/0",
            "/chats/16/browser/3/bots/09",
            "/chats/16/browser/3/bots/default",
            "/chats/16/browser/3/bots/7,9",
            "/chats/16/browser/3/bots/9007199254740992",
            "/chats/16/browser/3/bots/9/",
            "/chats/16/browser/3/bots/9/bots/9",
            "/chats/16/browser//bots/9",
            "/chats/16/browser/bots/9",
            "/chats/0/browser/default",
            "/settings/bot-settings/2/messages/1",
            "/settings/",
            "/settings/Appearance",
            "/settings/appearance/",
            "/settings/appearance/2",
            "/settings/-a",
            "/settings/a-",
            "/settings/a--b",
            "/settings/a.js",
            "/settings/..",
            "/settings/16",
            "/settings/bot-settings/",
            "/settings/bot-settings/0",
            "/settings/bot-settings/02",
            "/settings/bot-settings/new",
            "/settings/bot-settings/2/3",
            long.as_str(),
        ] {
            assert!(!is_page(other), "{other:?}");
        }
    }

    #[test]
    fn a_new_chat_names_at_most_a_full_group() {
        let list = |bots: usize| {
            let ids: Vec<String> = (1..=bots).map(|id| id.to_string()).collect();
            ids.join(",")
        };
        assert!(is_bot_list(&list(64)));
        assert!(!is_bot_list(&list(65)));
    }

    #[test]
    fn bot_lists_have_one_exact_spelling() {
        for list in ["7", "9,7", "9007199254740991,1"] {
            assert!(is_bot_list(list), "{list:?}");
        }
        for other in [
            "",
            "0",
            "07",
            "+7",
            "-7",
            "7.0",
            "new",
            "9007199254740992",
            "18446744073709551617",
            ",",
            ",7",
            "7,",
            "7,,9",
            "7,09",
            "7, 9",
            "7%2C9",
            "7;9",
            "7,7",
            "7,9,7",
            "7/9",
            "7&9",
            "\u{0667}",
        ] {
            assert!(!is_bot_list(other), "{other:?}");
        }
    }

    #[test]
    fn a_query_names_bots_in_one_field_only() {
        for (query, bots) in [
            ("bots=7,3", "7,3"),
            ("bots=7%2C3%2c9,1", "7,3,9,1"),
            ("foo=x&bots=7,3&bar=y", "7,3"),
            ("&bots=7&", "7"),
            ("Bots=9&xbots=8&bots=7", "7"),
        ] {
            assert_eq!(sole_bot_list(query).as_deref(), Some(bots), "{query:?}");
        }
        for query in [
            "",
            "bots",
            "bots=",
            "foo=bots=7",
            "Bots=7",
            "%62ots=7",
            "bots[]=7",
            "bots=7&bots=3",
            "bots=7&bots=7",
            "bots=7&bots=",
            "bots=7,7",
            "bots=7%2C7",
            "bots=7%2C",
            "bots=%37",
            "bots=7%252C3",
            "bots=7%%2C2C3",
            "bots=7+3",
            "bots=7;foo=x",
            "bots=7%0d%0a",
        ] {
            assert_eq!(sole_bot_list(query), None, "{query:?}");
        }
    }

    #[test]
    fn settings_items_have_one_exact_spelling() {
        const HEX: &str = "0123456789abcdef0123456789abcdef";
        for page in [
            format!("channels/{HEX}"),
            format!("channels/{HEX}/answers"),
            format!("channels/{HEX}/access"),
            format!("channels/{HEX}/bots"),
            format!("channels/{HEX}/setup"),
            format!("channels/{HEX}/events"),
            "channels/new".to_owned(),
            "channels/new/discord".to_owned(),
            "channels/new/slack".to_owned(),
            "channels/new/incoming".to_owned(),
            "channels/new/outgoing".to_owned(),
            "nodes/1".to_owned(),
            "nodes/9007199254740991".to_owned(),
            "nodes/1/scopes".to_owned(),
            "devices/1".to_owned(),
            "devices/9007199254740991".to_owned(),
            "skills/new".to_owned(),
            "skills/1".to_owned(),
            "skills/9007199254740991".to_owned(),
            "skills/items/skills".to_owned(),
            "ai-accounts/new".to_owned(),
            "ai-accounts/1".to_owned(),
            "ai-accounts/9007199254740991/edit".to_owned(),
            "mcp/new".to_owned(),
            format!("mcp/{HEX}"),
            format!("mcp/{HEX}/access"),
            format!("mcp/{HEX}/signin"),
            format!("mcp/{HEX}/edit"),
            format!("integrations/app_{HEX}"),
            format!("integrations/app_{HEX}/access"),
            format!("integrations/app_{HEX}/edit"),
            "bot-settings/2/model-order".to_owned(),
            "bot-settings/2/images".to_owned(),
            "bot-settings/2/approvals".to_owned(),
            "bot-settings/2/permissions".to_owned(),
            "bot-settings/2/asking".to_owned(),
            "bot-settings/2/learning".to_owned(),
            "bot-settings/2/delete-bot".to_owned(),
            "bot-settings/2/channels".to_owned(),
            "bot-settings/2/connected-apps".to_owned(),
            "bot-settings/9007199254740991/app-inbox".to_owned(),
            "general/items/theme".to_owned(),
            "general/items/language".to_owned(),
            "general/items/reports".to_owned(),
            "general/items/auto-topic".to_owned(),
            "general/items/reply-finished".to_owned(),
            "general/items/helper-model".to_owned(),
            "shortcuts/items/shortcuts".to_owned(),
            "appearance/items/theme".to_owned(),
            "privacy/items/reports".to_owned(),
            "ai-accounts/items/accounts".to_owned(),
            "usage/items/usage".to_owned(),
            "server/items/server".to_owned(),
            "nodes/items/nodes".to_owned(),
            "devices/items/devices".to_owned(),
            "members/items/members".to_owned(),
            "mcp/items/mcp".to_owned(),
            "integrations/items/mcp".to_owned(),
            "integrations/items/integrations".to_owned(),
            "integrations/items/app-provider".to_owned(),
            "vault/items/vault-items".to_owned(),
            "vault/items/vault-providers".to_owned(),
            "vault/items/vault-trusted-sites".to_owned(),
            "vault/items/vault-activity".to_owned(),
            "channels/items/channels".to_owned(),
            "notifications/items/reply-finished".to_owned(),
            "notifications/items/security-key-read".to_owned(),
            "helper-model/items/helper-model".to_owned(),
            "archived-chats/items/archived-chats".to_owned(),
            "hidden-chats/items/hidden-chats".to_owned(),
            "hidden-chats/items/hidden-by-default".to_owned(),
        ] {
            assert!(is_page(&format!("/settings/{page}")), "{page:?}");
        }

        let upper = HEX.to_uppercase();
        let short = &HEX[1..];
        for other in [
            "channels/".to_owned(),
            "channels/1".to_owned(),
            format!("channels/{short}"),
            format!("channels/{HEX}0"),
            format!("channels/{upper}"),
            format!("channels/g{short}"),
            format!("channels/%30{short}"),
            format!("channels/app_{HEX}"),
            format!("channels//{HEX}"),
            format!("channels/{HEX}/"),
            format!("channels/{HEX}/Access"),
            format!("channels/{HEX}/signin"),
            format!("channels/{HEX}/discord"),
            format!("channels/{HEX}//access"),
            format!("channels/{HEX}/access/"),
            format!("channels/{HEX}/access/1"),
            "channels/New".to_owned(),
            "channels/new/".to_owned(),
            "channels/new/access".to_owned(),
            "channels/new/telegram".to_owned(),
            "channels/new/discord/".to_owned(),
            "nodes/0".to_owned(),
            "nodes/01".to_owned(),
            "nodes/+1".to_owned(),
            "nodes/new".to_owned(),
            "nodes/9007199254740992".to_owned(),
            "nodes/1/".to_owned(),
            "nodes/1/edit".to_owned(),
            "nodes/0/scopes".to_owned(),
            "nodes/1/scopes/".to_owned(),
            "devices/0".to_owned(),
            "devices/new".to_owned(),
            "devices/9007199254740992".to_owned(),
            "devices/1/".to_owned(),
            "devices/1/edit".to_owned(),
            format!("devices/{HEX}"),
            "skills/0".to_owned(),
            "skills/01".to_owned(),
            "skills/9007199254740992".to_owned(),
            "skills/1/".to_owned(),
            "skills/1/edit".to_owned(),
            "skills/new/edit".to_owned(),
            "skills/items/new".to_owned(),
            "ai-accounts/0".to_owned(),
            "ai-accounts/9007199254740992".to_owned(),
            "ai-accounts/1/".to_owned(),
            "ai-accounts/1/access".to_owned(),
            "ai-accounts/1/edit/".to_owned(),
            "ai-accounts/new/edit".to_owned(),
            "mcp/1".to_owned(),
            "mcp/new/access".to_owned(),
            format!("mcp/{short}"),
            format!("mcp/{upper}"),
            format!("mcp/{HEX}/"),
            format!("mcp/{HEX}/edit/"),
            format!("mcp/{HEX}/access/"),
            "integrations/new".to_owned(),
            format!("integrations/{HEX}"),
            "integrations/app_".to_owned(),
            format!("integrations/app_{short}"),
            format!("integrations/app_{upper}"),
            format!("integrations/APP_{HEX}"),
            format!("integrations/app_app_{HEX}"),
            format!("integrations/app_{HEX}/"),
            format!("integrations/app_{HEX}/signin"),
            format!("integrations/app_{HEX}/edit/"),
            "bot-settings/2/edit".to_owned(),
            "bot-settings/2/".to_owned(),
            "bot-settings/2/order".to_owned(),
            "bot-settings/2/app-sharing".to_owned(),
            "bot-settings/2/profile".to_owned(),
            "bot-settings/2/channels/".to_owned(),
            "bot-settings/2/channels/1".to_owned(),
            "bot-settings/02/channels".to_owned(),
            "bot-settings/2/App-inbox".to_owned(),
            "bot-settings/2/app-inbox/".to_owned(),
            "bot-settings/2/app-inbox/1".to_owned(),
            "bot-settings/02/app-inbox".to_owned(),
            "bot-settings/new/app-inbox".to_owned(),
            "bot-settings/items/model-order".to_owned(),
            "bot-settings/2/items/model-order".to_owned(),
            "devices/2/app-inbox".to_owned(),
            "general/items/app-provider".to_owned(),
            "general/items/theme/".to_owned(),
            "integrations/items/theme".to_owned(),
            "integrations/items/apps".to_owned(),
            "integrations/items/mcp/access".to_owned(),
            "appearance/items".to_owned(),
            "appearance/items/".to_owned(),
            "appearance/items/reports".to_owned(),
            "appearance/items/Theme".to_owned(),
            "appearance/items/theme/".to_owned(),
            "appearance/items/theme/theme".to_owned(),
            "appearance/items/%74heme".to_owned(),
            "appearance//theme".to_owned(),
            "appearance/theme".to_owned(),
            "privacy/items/theme".to_owned(),
            "channels/items/access".to_owned(),
            "channels/items/channels/".to_owned(),
            "nodes/items/scopes".to_owned(),
            "ai-accounts/items/edit".to_owned(),
            "mcp/items/signin".to_owned(),
            "unknown/items/unknown".to_owned(),
            "appearance/new".to_owned(),
            format!("appearance/{HEX}"),
        ] {
            assert!(!is_page(&format!("/settings/{other}")), "{other:?}");
        }
    }

    #[test]
    fn web_root_is_optional_but_never_empty() {
        assert_eq!(WebRoot::from_lookup(|_| None), Ok(WebRoot::Default));
        assert_eq!(
            WebRoot::from_lookup(|name| (name == WEB_ROOT).then(|| "/srv/web".into())),
            Ok(WebRoot::Configured("/srv/web".into()))
        );
        assert_eq!(
            WebRoot::from_lookup(|name| (name == WEB_ROOT).then(OsString::new)),
            Err(ConfigError::Empty { name: WEB_ROOT })
        );
    }
}
