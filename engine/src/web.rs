//! The engine-served web UI: the built `index.html` at `/` and at the
//! address of each page of the app (`/chats`, `/chats/new`, `/chats/<id>`,
//! `/chats/<id>/messages/<cursor>`, `/settings`, `/settings/<section>`, and
//! `/settings/bot-settings/<id>`), and the files directly inside its
//! `assets/` directory at `/assets/<name>`.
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
//! immutable; the document is never cached. Every UI response forbids
//! cross-origin embedding. There is no fallback document: a page address has
//! one exact spelling, and every other path, including unknown `/api/...`
//! routes, stays a JSON `404`.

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
pub(crate) const PAGE_ROUTES: [&str; 7] = [
    "/",
    "/chats",
    "/chats/{chat}",
    "/chats/{chat}/messages/{cursor}",
    "/settings",
    "/settings/{section}",
    "/settings/bot-settings/{bot}",
];

const WEB_ROOT_MAX_LEN: usize = 4096;
/// Longest section name in a Settings address, in bytes.
const MAX_SECTION_LEN: usize = 32;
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
    /// `GET` of a [`PAGE_ROUTES`] address: the document, which takes no
    /// query. The raw path is checked as is, so an encoded or unusual
    /// spelling is no page.
    pub(crate) fn page(&self, uri: &Uri) -> Response {
        if uri.query().is_some() {
            return http::fault(Fault::Invalid);
        }
        if !is_page(uri.path()) {
            return not_found();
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
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(ASSET_CACHE));
        response
    }
}

/// Whether `path` is the address of a page of the app: the start page, the
/// chats, one chat or a new one, a message in a chat, the settings, a
/// section, or a bot's page. Whether the chat, message, section, or bot
/// exists is for the app to say.
fn is_page(path: &str) -> bool {
    if matches!(path, "/" | "/chats" | "/chats/new" | "/settings") {
        return true;
    }
    if let Some(chat) = path.strip_prefix("/chats/") {
        return match chat.split_once("/messages/") {
            Some((chat, cursor)) => {
                is_decimal(chat, MAX_PAGE_ID) && is_decimal(cursor, MAX_MESSAGE_CURSOR)
            }
            None => is_decimal(chat, MAX_PAGE_ID),
        };
    }
    if let Some(bot) = path.strip_prefix("/settings/bot-settings/") {
        return is_decimal(bot, MAX_PAGE_ID);
    }
    path.strip_prefix("/settings/").is_some_and(is_section)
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
            "/chats/1",
            "/chats/16",
            "/chats/9007199254740991",
            "/chats/16/messages/1",
            "/chats/16/messages/9007199254740993",
            "/chats/9007199254740991/messages/9223372036854775807",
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
