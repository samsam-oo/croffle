use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use super::super::{Context, Focus, images};
use crate::channels::platform::{File, MAX_BYTES};
use crate::images::{Picture, original};
use crate::mcp::transport;
use crate::nodes::FileError;
use crate::{Fault, guard, risk};

/// One independently checked source of a channel upload.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFields {
    name: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    base64: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    node: Option<i64>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    image: Option<i64>,
    #[serde(default)]
    index: Option<usize>,
    /// Cursor of the call of this turn that took the screenshot.
    #[serde(default)]
    screenshot: Option<i64>,
}

/// A source after its shape and filename have been checked.
pub(super) struct Source {
    name: String,
    kind: Kind,
}

enum Kind {
    Text(String),
    Base64(String),
    Url(Url),
    Node {
        node: i64,
        path: String,
    },
    Image {
        event: i64,
        index: usize,
    },
    Screenshot(i64),
    /// One of an `/images` request, a PNG or JPEG file once it is loaded, and
    /// where to tell why it was not.
    Shown(images::Source, Arc<OnceLock<String>>),
    /// One the model itself produced, or had made.
    Drawn(Picture),
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let fields = SourceFields::deserialize(deserializer)?;
        Self::from_fields(fields).map_err(serde::de::Error::custom)
    }
}

impl Source {
    /// The pictures of an `/images` request, in order. `told` gets why one could
    /// not be loaded, where there is more to say than a fault.
    pub(super) fn shown(pictures: Vec<images::Source>, told: &Arc<OnceLock<String>>) -> Vec<Self> {
        let pictures = pictures.into_iter();
        Self::numbered(pictures.map(|picture| Kind::Shown(picture, Arc::clone(told))))
    }

    /// Pictures the model itself produced, in order.
    pub(super) fn drawn(pictures: Vec<Picture>) -> Vec<Self> {
        Self::numbered(pictures.into_iter().map(Kind::Drawn))
    }

    /// Names without the extension, which [`Self::load`] adds.
    fn numbered(kinds: impl Iterator<Item = Kind>) -> Vec<Self> {
        (1..)
            .zip(kinds)
            .map(|(n, kind)| Self {
                name: format!("image-{n}"),
                kind,
            })
            .collect()
    }

    fn from_fields(fields: SourceFields) -> Result<Self, Fault> {
        let SourceFields {
            name,
            text,
            base64,
            url,
            node,
            path,
            image,
            index,
            screenshot,
        } = fields;
        check_name(&name)?;
        let alternatives = usize::from(text.is_some())
            + usize::from(base64.is_some())
            + usize::from(url.is_some())
            + usize::from(node.is_some())
            + usize::from(image.is_some())
            + usize::from(screenshot.is_some());
        if alternatives != 1 {
            return Err(Fault::Invalid);
        }
        let kind = if let Some(text) = text {
            if path.is_some() || index.is_some() || node.is_some() || image.is_some() {
                return Err(Fault::Invalid);
            }
            if text.len() > MAX_BYTES {
                return Err(Fault::Limited);
            }
            guard::check(&text)?;
            Kind::Text(text)
        } else if let Some(encoded) = base64 {
            if path.is_some() || index.is_some() || node.is_some() || image.is_some() {
                return Err(Fault::Invalid);
            }
            if encoded.len() > MAX_BYTES.saturating_mul(4).div_ceil(3) + 8 {
                return Err(Fault::Limited);
            }
            let decoded = STANDARD.decode(&encoded).map_err(|_| Fault::Invalid)?;
            if decoded.len() > MAX_BYTES {
                return Err(Fault::Limited);
            }
            if let Ok(text) = std::str::from_utf8(&decoded) {
                guard::check(text)?;
            }
            Kind::Base64(encoded)
        } else if let Some(raw) = url {
            if path.is_some() || index.is_some() || node.is_some() || image.is_some() {
                return Err(Fault::Invalid);
            }
            if raw.len() > 2048 {
                return Err(Fault::Invalid);
            }
            let url = transport::webhook_endpoint(&raw)?;
            guard::check(url.as_str())?;
            Kind::Url(url)
        } else if let Some(node) = node {
            if node <= 0 || image.is_some() || index.is_some() {
                return Err(Fault::Invalid);
            }
            let path = path.ok_or(Fault::Invalid)?;
            check_path(&path)?;
            Kind::Node { node, path }
        } else if let Some(event) = image {
            if path.is_some() || event < 0 {
                return Err(Fault::Invalid);
            }
            Kind::Image {
                event,
                index: index.unwrap_or(0),
            }
        } else {
            let cursor = screenshot.ok_or(Fault::Invalid)?;
            if cursor <= 0 || path.is_some() || index.is_some() {
                return Err(Fault::Invalid);
            }
            Kind::Screenshot(cursor)
        };
        Ok(Self { name, kind })
    }

    pub(super) fn permission(&self) -> &'static str {
        match &self.kind {
            Kind::Text(_) | Kind::Base64(_) => "files.source.inline",
            Kind::Url(_) => "files.source.url",
            Kind::Node { .. } | Kind::Shown(images::Source::File { .. }, _) => "files.source.node",
            Kind::Image { .. }
            | Kind::Screenshot(_)
            | Kind::Shown(images::Source::Screenshot(_) | images::Source::Chat { .. }, _)
            | Kind::Drawn(_) => "files.source.image",
            Kind::Shown(images::Source::Inline(..), _) => "files.source.inline",
            Kind::Shown(images::Source::Remote(_), _) => "files.source.url",
        }
    }

    /// A safe approval/audit description; never includes file data or a URL.
    pub(super) fn review(&self) -> Result<Value, Fault> {
        let origin = match &self.kind {
            Kind::Text(text) => json!({ "type": "text", "sha256": digest(text.as_bytes()) }),
            Kind::Base64(encoded) => {
                let bytes = STANDARD.decode(encoded).map_err(|_| Fault::Invalid)?;
                json!({ "type": "base64", "sha256": digest(&bytes), "size": bytes.len() })
            }
            Kind::Url(url) => json!({
                "type": "url",
                "host": url.host_str().filter(|host| !risk::text_sensitive(host)).unwrap_or("(not shown)")
            }),
            Kind::Node { node, path } => json!({
                "type": "node", "node": node, "path_sha256": digest(path.as_bytes())
            }),
            Kind::Shown(images::Source::File { node, path }, _) => {
                json!({ "type": "node", "node": node, "path": path })
            }
            Kind::Image { event, index } => {
                json!({ "type": "image", "event": event, "index": index })
            }
            Kind::Shown(images::Source::Chat { event, index }, _) => {
                json!({ "type": "image", "event": event, "index": index })
            }
            Kind::Screenshot(cursor) | Kind::Shown(images::Source::Screenshot(cursor), _) => {
                json!({ "type": "screenshot", "cursor": cursor })
            }
            Kind::Shown(images::Source::Inline(_, data), _) => {
                json!({ "type": "image", "sha256": digest(data), "size": data.len() })
            }
            Kind::Shown(source @ images::Source::Remote(_), _) => {
                json!({ "type": "url", "host": source.shown() })
            }
            Kind::Drawn(picture) => {
                json!({ "type": "generated", "sha256": digest(picture.bytes()), "size": picture.bytes().len() })
            }
        };
        Ok(json!({ "name": self.name, "origin": origin }))
    }

    /// Reads the file. A screenshot that `focus` no longer holds, or never
    /// did, is `Conflict`; no other image stands in for it.
    pub(super) async fn load(
        self,
        context: &Context<'_>,
        focus: &Focus,
        device: i64,
    ) -> Result<File, Fault> {
        let bytes = match self.kind {
            Kind::Text(text) => text.into_bytes(),
            Kind::Base64(encoded) => STANDARD.decode(encoded).map_err(|_| Fault::Invalid)?,
            Kind::Url(url) => download(url).await?,
            Kind::Node { node, path } => {
                let reader = (device, context.bot);
                let read = context
                    .nodes
                    .bot_file(context.pool, reader, node, &path, MAX_BYTES);
                read.await.map_err(|error| match error {
                    FileError::TooLarge => Fault::Limited,
                    error => error.fault(),
                })?
            }
            Kind::Image { event, index } => chat_image(context, event, index).await?,
            Kind::Screenshot(cursor) => focus.screenshot(cursor)?,
            Kind::Shown(source, told) => {
                let loaded = images::load(context, focus, device, vec![source]).await;
                let mut loaded = loaded.map_err(|failure| {
                    let fault = failure.fault();
                    if let Some(text) = failure.told() {
                        let _ = told.set(text);
                    }
                    fault
                })?;
                return Ok(picture(&self.name, loaded.pop().ok_or(Fault::Invalid)?));
            }
            Kind::Drawn(drawn) => return Ok(picture(&self.name, drawn)),
        };
        if bytes.len() > MAX_BYTES {
            return Err(Fault::Limited);
        }
        Ok(File {
            name: self.name,
            bytes,
        })
    }
}

fn picture(name: &str, picture: Picture) -> File {
    let extension = if picture.mime() == "image/png" {
        "png"
    } else {
        "jpg"
    };
    File {
        name: format!("{name}.{extension}"),
        bytes: picture.into_bytes(),
    }
}

fn check_name(name: &str) -> Result<(), Fault> {
    if name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(Fault::Invalid);
    }
    guard::check(name)
}

fn check_path(path: &str) -> Result<(), Fault> {
    if path.is_empty()
        || path.len() > 4096
        || path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || path.chars().any(char::is_control)
    {
        return Err(Fault::Invalid);
    }
    guard::check(path)
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn download(url: Url) -> Result<Vec<u8>, Fault> {
    let client = transport::webhook_client(&url).await?;
    download_with_client(&client, url).await
}

async fn download_with_client(client: &reqwest::Client, url: Url) -> Result<Vec<u8>, Fault> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    if !response.status().is_success() {
        return Err(Fault::Unavailable);
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BYTES as u64)
    {
        return Err(Fault::Limited);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_BYTES {
            return Err(Fault::Limited);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn chat_image(context: &Context<'_>, event: i64, index: usize) -> Result<Vec<u8>, Fault> {
    let row: Option<(i64, Vec<u8>)> = sqlx::query_as(concat!(
        "WITH turn_input AS (\
             SELECT CASE WHEN t.text ~ '^[0-9]+$' THEN t.text::bigint ELSE (\
                 SELECT max(u.cursor) FROM croffle.events u \
                 WHERE u.session_id = t.session_id AND u.bot_id = t.bot_id AND u.kind = 'user' \
                   AND u.cursor < t.cursor) END AS cursor \
             FROM croffle.events t WHERE t.cursor = $3 AND t.session_id = $2 \
               AND t.bot_id = $1 AND t.kind = 'ai_started'\
         ), allowed_event AS (\
             SELECT e.cursor, e.origin FROM croffle.events e, turn_input u \
             WHERE e.session_id = $2 AND e.bot_id = $1 AND e.image_count > 0 AND (\
                 (e.kind = 'user' AND (($4 = 0 AND e.cursor = u.cursor) OR \
                 ($4 <> 0 AND e.cursor <= u.cursor AND e.cursor = $4))) OR \
                 (e.kind = 'assistant_images' AND $4 <> 0 AND e.cursor > $3 AND e.cursor < (\
                     SELECT COALESCE(min(next_turn.cursor), 9223372036854775807) \
                     FROM croffle.events next_turn WHERE next_turn.session_id = $2 \
                       AND next_turn.bot_id = $1 AND next_turn.kind = 'ai_started' AND next_turn.cursor > $3\
                 ))\
             )\
         ) SELECT i.position::bigint, i.data FROM croffle.chat_images i \
           JOIN allowed_event e ON i.event_cursor = ",
        original!("e"),
        " WHERE i.position = $5 AND ($4 = 0 OR e.cursor = $4)",
    ))
    .bind(context.bot)
    .bind(context.session)
    .bind(context.turn)
    .bind(event)
    .bind(i16::try_from(index).map_err(|_| Fault::Invalid)?)
    .fetch_optional(context.pool)
    .await?;
    row.map(|(_, bytes)| bytes).ok_or(Fault::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::tools::Context;
    use crate::auth::{Auth, Kind};
    use crate::node_wire::FILES;
    use crate::testing::Database;
    use crate::testing::Workspace as AppState;
    use axum::Router;
    use axum::extract::State;
    use axum::http::{StatusCode, header};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    async fn redirect() -> impl IntoResponse {
        (StatusCode::FOUND, [(header::LOCATION, "/target")])
    }

    async fn target(State(count): State<Arc<AtomicUsize>>) -> &'static str {
        count.fetch_add(1, Ordering::Relaxed);
        "target"
    }

    async fn large() -> impl IntoResponse {
        vec![0; MAX_BYTES + 1]
    }

    async fn stored_image(
        state: &AppState,
        device: i64,
        bot: i64,
        session: i64,
        kind: &str,
        text: &str,
        bytes: &[u8],
    ) -> i64 {
        let event = croffle_proto::v1::Event {
            kind: kind.to_owned(),
            bot_id: bot,
            session_id: session,
            text: text.to_owned(),
            image_count: 1,
            ..Default::default()
        };
        let event = state
            .events
            .append(device, event)
            .await
            .expect("image event");
        sqlx::query(
            "INSERT INTO croffle.chat_images (event_cursor, position, mime, data) \
             VALUES ($1, 0, 'image/png', $2)",
        )
        .bind(event.cursor)
        .bind(bytes)
        .execute(&state.pool)
        .await
        .expect("store image bytes");
        event.cursor
    }

    fn source(value: Value) -> Result<Source, Fault> {
        serde_json::from_value(value).map_err(|_| Fault::Invalid)
    }

    #[test]
    fn rejects_ambiguous_or_unsafe_sources() {
        assert!(
            source(json!({"name":"x.txt", "text":"hi", "url":"https://example.com/a"})).is_err()
        );
        assert!(source(json!({"name":"../x", "text":"hi"})).is_err());
        assert!(
            source(json!({"name":"x", "text":"Authorization: Bearer abcdefghijklmnopqrstuvwxyz"}))
                .is_err()
        );
        assert!(source(json!({"name":"x", "base64":"bm9ybWFs", "extra":true})).is_err());
        assert!(source(json!({"name":"x", "node":2, "path":"../secret"})).is_err());
    }

    #[tokio::test]
    async fn public_download_rejects_private_hosts_redirects_and_oversize_files() {
        assert_eq!(
            source(json!({"name":"file.bin", "url":"https://127.0.0.1/private"})).err(),
            Some(Fault::Invalid)
        );

        let reached = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route("/redirect", get(redirect))
            .route("/target", get(target))
            .route("/large", get(large))
            .with_state(Arc::clone(&reached));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local fixture");
        let address = listener.local_addr().expect("fixture address");
        tokio::spawn(crate::server::serve(
            listener,
            app,
            crate::ingress::IngressPolicy::default(),
            std::future::pending(),
        ));
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("client");
        let redirect_url = Url::parse(&format!("http://{address}/redirect")).expect("redirect URL");
        assert_eq!(
            download_with_client(&client, redirect_url).await,
            Err(Fault::Unavailable)
        );
        assert_eq!(reached.load(Ordering::Relaxed), 0);

        let large_url = Url::parse(&format!("http://{address}/large")).expect("large URL");
        assert_eq!(
            download_with_client(&client, large_url).await,
            Err(Fault::Limited)
        );
    }

    #[tokio::test]
    async fn current_image_sentinel_excludes_later_and_other_session_images() {
        let database = Database::create().await;
        let state = AppState::new(database.pool.clone());
        let device = database.pair().await;
        let session = state.chat.create(device, "current").await.expect("session");
        let bot = state.chat.session_bot(device, session).await.expect("bot");
        let current_bytes = b"current input image";
        let current = stored_image(
            &state,
            device,
            bot,
            session,
            "user",
            "question",
            current_bytes,
        )
        .await;
        let turn_event = croffle_proto::v1::Event {
            kind: "ai_started".to_owned(),
            bot_id: bot,
            session_id: session,
            text: current.to_string(),
            ..Default::default()
        };
        let turn = state
            .events
            .append(device, turn_event)
            .await
            .expect("turn")
            .cursor;
        let queued = stored_image(
            &state,
            device,
            bot,
            session,
            "user",
            "queued",
            b"queued image",
        )
        .await;
        let other_session = state
            .chat
            .create(device, "other")
            .await
            .expect("other session");
        let other_bot = state
            .chat
            .session_bot(device, other_session)
            .await
            .expect("other bot");
        let foreign = stored_image(
            &state,
            device,
            other_bot,
            other_session,
            "user",
            "foreign",
            b"foreign image",
        )
        .await;
        let context = Context {
            pool: &state.pool,
            ai: &state.ai,
            events: &state.events,
            nodes: &state.nodes,
            channels: &state.channels,
            device,
            session,
            bot,
            turn,
            approval_mode: crate::config::ApprovalMode::Auto,
            question_cursor: None,
            reaction_room: None,
            calls: None,
            call: None,
        };

        assert_eq!(
            chat_image(&context, 0, 0).await.expect("current image"),
            current_bytes
        );
        assert_eq!(
            chat_image(&context, current, 0)
                .await
                .expect("explicit current image"),
            current_bytes
        );
        assert_eq!(chat_image(&context, queued, 0).await, Err(Fault::Invalid));
        assert_eq!(chat_image(&context, foreign, 0).await, Err(Fault::Invalid));

        database.drop().await;
    }

    #[test]
    fn image_zero_is_the_only_nonpositive_cursor() {
        let current = source(json!({"name":"picture.png", "image":0})).expect("image source");
        assert_eq!(current.permission(), "files.source.image");
        assert!(source(json!({"name":"picture.png", "image":42, "index":1})).is_ok());
        assert!(source(json!({"name":"picture.png", "image":-1})).is_err());
    }

    #[test]
    fn a_screenshot_is_named_by_one_positive_integer_alone() {
        let shot = source(json!({"name":"screen.png", "screenshot":123})).expect("screenshot");
        assert_eq!(shot.permission(), "files.source.image");
        assert_eq!(
            shot.review().expect("review"),
            json!({"name":"screen.png", "origin":{"type":"screenshot", "cursor":123}})
        );

        for cursor in [
            json!(0),
            json!(-1),
            json!(1.0),
            json!("123"),
            json!(true),
            json!([123]),
            json!(u64::MAX),
            Value::Null,
        ] {
            let item = json!({"name":"screen.png", "screenshot":cursor});
            assert!(source(item.clone()).is_err(), "{item}");
        }
        for (key, value) in [
            ("text", json!("hi")),
            ("base64", json!("aGk=")),
            ("url", json!("https://example.com/a.png")),
            ("node", json!(2)),
            ("path", json!("a.png")),
            ("image", json!(0)),
            ("index", json!(0)),
        ] {
            let mut item = json!({"name":"screen.png", "screenshot":123});
            item[key] = value;
            assert!(source(item).is_err(), "{key}");
        }
        assert!(source(json!({"name":"../screen.png", "screenshot":123})).is_err());
    }

    #[tokio::test]
    async fn a_screenshot_this_turn_never_took_is_a_conflict() {
        // Nothing listens there: a screenshot is never looked up in the database.
        let pool = crate::db::PgPool::connect_lazy("postgres://croffle@127.0.0.1:1/croffle")
            .expect("lazy pool");
        let state = AppState::new(pool);
        let context = Context {
            pool: &state.pool,
            ai: &state.ai,
            events: &state.events,
            nodes: &state.nodes,
            channels: &state.channels,
            device: 1,
            session: 1,
            bot: 1,
            turn: 1,
            approval_mode: crate::config::ApprovalMode::Auto,
            question_cursor: None,
            reaction_room: None,
            calls: None,
            call: None,
        };
        let shot = source(json!({"name":"screen.png", "screenshot":123})).expect("screenshot");
        let loaded = shot.load(&context, &Focus::default(), 1).await;
        assert_eq!(loaded.err(), Some(Fault::Conflict));
    }

    #[tokio::test]
    async fn a_node_that_is_not_open_to_the_bot_gives_no_file() {
        let database = Database::create().await;
        let state = AppState::new(database.pool.clone());
        let device = database.pair().await;
        let session = state.chat.create(device, "Bot").await.expect("session");
        let bot = state.chat.session_bot(device, session).await.expect("bot");
        let auth = Auth::new(state.pool.clone());
        let token = auth.issue(Kind::Node).await.expect("issue a token");
        let node = auth
            .redeem(&token, Kind::Node, std::net::IpAddr::from([127, 0, 0, 3]))
            .await
            .expect("pair a node")
            .id;
        let context = Context {
            pool: &state.pool,
            ai: &state.ai,
            events: &state.events,
            nodes: &state.nodes,
            channels: &state.channels,
            device,
            session,
            bot,
            turn: 1,
            approval_mode: crate::config::ApprovalMode::Auto,
            question_cursor: None,
            reaction_room: None,
            calls: None,
            call: None,
        };
        // Not linked either, which only shows to a bot that may use it.
        for (bots, fault) in [(vec![bot], Fault::Unavailable), (vec![], Fault::Forbidden)] {
            let nodes = &state.nodes;
            nodes
                .set_scopes(&state.pool, device, node, FILES, 0, Some(Some(bots)))
                .await
                .expect("open the node");
            let file = json!({"name":"a.txt", "node":node, "path":"a.txt"});
            let file = source(file).expect("a node file");
            let loaded = file.load(&context, &Focus::default(), device).await;
            assert_eq!(loaded.err(), Some(fault));
        }
        database.drop().await;
    }

    #[test]
    fn review_never_returns_inline_content() {
        let item =
            source(json!({"name":"note.txt", "text":"safe private body"})).expect("text source");
        let review = item.review().expect("review").to_string();
        assert!(!review.contains("safe private body"));
        assert_eq!(item.permission(), "files.source.inline");
    }
}
