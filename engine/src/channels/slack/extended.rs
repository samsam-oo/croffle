use serde_json::{Value, json};

use super::managed::shared;
use super::{Api, channel, escape, object, ok, timestamp};
use crate::channels::commands::Operation;
use crate::channels::platform::{File, MAX_BYTES};
use crate::channels::registry::{Connection, Secrets};
use crate::{Fault, outbound};

const MAX_FILES: usize = 10;
const MAX_API_BYTES: usize = 10 * 1024 * 1024;
/// Most blocks Slack takes in one message.
const MAX_BLOCKS: usize = 50;

fn string<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

fn api() -> Result<Api, Fault> {
    #[cfg(test)]
    {
        Ok(Api {
            client: outbound::client()?,
            url: super::TEST_API
                .try_with(Clone::clone)
                .ok()
                .or_else(crate::channels::testing::Loopback::slack)
                .ok_or(Fault::Unavailable)?,
            idle: std::time::Duration::from_secs(10),
        })
    }
    #[cfg(not(test))]
    {
        static CLIENT: std::sync::LazyLock<Option<reqwest::Client>> =
            std::sync::LazyLock::new(|| outbound::client().ok());
        Api::new(CLIENT.clone().ok_or(Fault::Unavailable)?)
    }
}

fn required<'a>(op: &'a Operation, key: &str) -> Result<&'a str, Fault> {
    if op.channel.is_empty() {
        return Err(Fault::Invalid);
    }
    match key {
        "channel" => Ok(&op.channel),
        "message" if !op.message.is_empty() => Ok(&op.message),
        "text" if !op.text.is_empty() => Ok(&op.text),
        _ => Err(Fault::Invalid),
    }
}

fn checked_channel(op: &Operation) -> Result<&str, Fault> {
    let room = required(op, "channel")?;
    (channel(room) || object(room, b"D"))
        .then_some(room)
        .ok_or(Fault::Invalid)
}

/// Whether `text` notifies a whole channel, also as `<!here|label>`.
fn calls_everyone(text: &str) -> bool {
    ["<!here", "<!channel", "<!everyone"]
        .iter()
        .any(|mention| text.contains(mention))
}

fn mass_mention(value: &Value) -> bool {
    match value {
        Value::String(text) => calls_everyone(text),
        Value::Array(values) => values.iter().any(mass_mention),
        // Rich text names one with an element of its own.
        Value::Object(values) => {
            string(value, "type") == Some("broadcast") || values.values().any(mass_mention)
        }
        _ => false,
    }
}

/// Whether nothing in `value` waits for a click or an input. croffle handles
/// none, so of what can be used only buttons that open a `url` are left.
fn passive(value: &Value) -> bool {
    let link = |element: &Value| {
        string(element, "type") == Some("button")
            && string(element, "url").is_some_and(|url| !url.is_empty())
    };
    match value {
        Value::Array(values) => values.iter().all(passive),
        Value::Object(fields) => {
            let kind = string(value, "type");
            // A card or an attachment has its buttons in `actions`.
            let buttons = match kind {
                Some("actions") => fields.get("elements"),
                _ => fields.get("actions"),
            };
            !matches!(kind, Some("input" | "context_actions" | "auth_provider"))
                && (kind != Some("button") || link(value))
                && buttons
                    .and_then(Value::as_array)
                    .is_none_or(|buttons| buttons.iter().all(link))
                && fields.get("accessory").is_none_or(|accessory| {
                    link(accessory) || string(accessory, "type") == Some("image")
                })
                && fields.values().all(passive)
        }
        _ => true,
    }
}

/// Whether the `rich` operation `op` holds what croffle posts: blocks, whose
/// `text` is what notifications and screen readers tell, attachments, or
/// both, with no mass mention and nothing to click but links. The rest of
/// Slack's rules is left to Slack.
pub(crate) fn postable(op: &Operation) -> bool {
    let Some(payload) = op.payload.as_ref().filter(|payload| payload.is_object()) else {
        return false;
    };
    let attachments = payload.get("attachments");
    let filled = match payload.get("blocks") {
        Some(blocks) => {
            !op.text.trim().is_empty()
                && blocks
                    .as_array()
                    .is_some_and(|blocks| (1..=MAX_BLOCKS).contains(&blocks.len()))
        }
        None => attachments.is_some(),
    };
    filled
        && attachments.is_none_or(Value::is_array)
        && !calls_everyone(&op.text)
        && !mass_mention(payload)
        && passive(payload)
}

fn thread_body(op: &Operation) -> Result<Value, Fault> {
    let room = checked_channel(op)?;
    let mut body = json!({"channel": room});
    if let Some(thread) = op.thread.as_deref() {
        if !timestamp(thread) {
            return Err(Fault::Invalid);
        }
        body["thread_ts"] = json!(thread);
    }
    Ok(body)
}

/// [`verify_message`] for a read of its files, never in a direct message
/// other than the one being answered: the ID of a group's looks like a
/// channel's.
async fn verify_files(api: &Api, token: &str, op: &Operation) -> Result<Value, Fault> {
    if !op.bound {
        shared(api, token, checked_channel(op)?).await?;
    }
    verify_message(api, token, op).await
}

async fn verify_message(api: &Api, token: &str, op: &Operation) -> Result<Value, Fault> {
    let room = checked_channel(op)?;
    let message = required(op, "message")?;
    if !timestamp(message) {
        return Err(Fault::Invalid);
    }
    let method = if let Some(parent) = op.thread.as_deref() {
        if !timestamp(parent) {
            return Err(Fault::Invalid);
        }
        "conversations.replies"
    } else {
        "conversations.history"
    };
    let mut form = vec![
        ("channel", room),
        ("latest", message),
        ("oldest", message),
        ("inclusive", "true"),
        ("limit", "2"),
    ];
    if method == "conversations.replies" {
        form.push(("ts", op.thread.as_deref().ok_or(Fault::Invalid)?));
    }
    let reply = api.form(token, method, &form).await?;
    ok(&reply)?;
    let matches = reply
        .get("messages")
        .and_then(Value::as_array)
        .is_some_and(|messages| messages.iter().any(|m| string(m, "ts") == Some(message)));
    if !matches {
        return Err(Fault::Forbidden);
    }
    Ok(reply)
}

fn approved_file_url(raw: &str) -> Result<url::Url, Fault> {
    let u = url::Url::parse(raw).map_err(|_| Fault::Unavailable)?;
    let host = u.host_str().ok_or(Fault::Unavailable)?;
    #[cfg(test)]
    let mocked_loopback = super::TEST_API
        .try_with(|api| {
            u.scheme() == "http"
                && api.host() == u.host()
                && api.port() == u.port()
                && matches!(u.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
                && u.path().starts_with("/upload")
        })
        .unwrap_or(false);
    #[cfg(not(test))]
    let mocked_loopback = false;
    let trusted = u.scheme() == "https"
        && u.port().is_none()
        && matches!(host, "files.slack.com" | "downloads.slack-edge.com");
    if (!trusted && !mocked_loopback)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(Fault::Unavailable);
    }
    Ok(u)
}

async fn download(api: &Api, token: Option<&str>, raw: &str) -> Result<Vec<u8>, Fault> {
    let url = approved_file_url(raw)?;
    let mut request = api.client.get(url);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.map_err(|_| Fault::Unavailable)?;
    if !response.status().is_success() {
        return Err(Fault::Unavailable);
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(Fault::Invalid);
    }
    let mut response = response;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if data.len().saturating_add(chunk.len()) > MAX_BYTES {
            return Err(Fault::Invalid);
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

/// Performs `op`, which [`platform::permission`] has checked.
///
/// [`platform::permission`]: crate::channels::platform::permission
pub(crate) async fn platform_execute(
    pool: &sqlx::PgPool,
    _c: &Connection,
    s: &Secrets,
    op: &Operation,
    files: Vec<File>,
) -> Result<Value, Fault> {
    let _ = pool;
    let api = api()?;
    match op.op.as_str() {
        "upload" => {
            let room = checked_channel(op)?;
            if files.is_empty()
                || files.len() > MAX_FILES
                || files.iter().any(|f| f.bytes.len() > MAX_BYTES)
                || files.iter().map(|f| f.bytes.len()).sum::<usize>() > MAX_BYTES
            {
                return Err(Fault::Invalid);
            }
            let mut pending = Vec::with_capacity(files.len());
            for file in files {
                let len = file.bytes.len().to_string();
                let info = api
                    .form(
                        &s.token,
                        "files.getUploadURLExternal",
                        &[("filename", &file.name), ("length", &len)],
                    )
                    .await?;
                ok(&info)?;
                let upload_url = string(&info, "upload_url").ok_or(Fault::Unavailable)?;
                let url = approved_file_url(upload_url)?;
                let id = string(&info, "file_id")
                    .ok_or(Fault::Unavailable)?
                    .to_owned();
                pending.push((id, file.name, file.bytes, url));
            }
            let mut uploaded = Vec::with_capacity(pending.len());
            for (id, name, bytes, url) in pending {
                let response = api
                    .client
                    .post(url)
                    .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                    .body(bytes)
                    .send()
                    .await
                    .map_err(|_| Fault::Unavailable)?;
                if !response.status().is_success() {
                    return Err(Fault::Unavailable);
                }
                uploaded.push((id, name));
            }
            let ids: Vec<_> = uploaded.iter().map(|(id, _)| id.clone()).collect();
            let completion: Vec<_> = uploaded
                .iter()
                .map(|(id, name)| json!({"id":id,"title":name}))
                .collect();
            let completion = serde_json::to_string(&completion).map_err(|_| Fault::Invalid)?;
            let mut complete = vec![("files", completion.as_str()), ("channel_id", room)];
            if let Some(thread) = op.thread.as_deref() {
                if !timestamp(thread) {
                    return Err(Fault::Invalid);
                }
                complete.push(("thread_ts", thread));
            }
            let comment = (!op.text.is_empty()).then(|| escape(&op.text));
            if let Some(text) = comment.as_deref() {
                complete.push(("initial_comment", text));
            }
            let reply = api
                .form(&s.token, "files.completeUploadExternal", &complete)
                .await?;
            ok(&reply)?;
            Ok(json!({"files": ids}))
        }
        "attachments" => {
            let reply = verify_files(&api, &s.token, op).await?;
            let ts = required(op, "message")?;
            let files = reply
                .get("messages")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|m| string(m, "ts") == Some(ts))
                .and_then(|m| m.get("files"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let result: Vec<_> = files.iter().filter_map(|f| Some(json!({"id": string(f,"id")?, "name": string(f,"name").unwrap_or("file"), "size": f.get("size").and_then(Value::as_u64).unwrap_or(0)}))).collect();
            Ok(json!({"files": result}))
        }
        "rich" => {
            let mut body = thread_body(op)?;
            let payload = op.payload.as_ref().ok_or(Fault::Invalid)?;
            for part in ["blocks", "attachments"] {
                if let Some(content) = payload.get(part) {
                    body[part] = content.clone();
                }
            }
            if !op.text.is_empty() {
                body["text"] = json!(op.text);
            }
            let reply = api.call(&s.token, "chat.postMessage", Some(&body)).await?;
            Ok(json!({"message": string(&reply,"ts").ok_or(Fault::Unavailable)?}))
        }
        "edit" => {
            verify_message(&api, &s.token, op).await?;
            let mut body = thread_body(op)?;
            body["ts"] = json!(op.message);
            body["text"] = json!(escape(&op.text));
            api.call(&s.token, "chat.update", Some(&body)).await?;
            Ok(json!({"message": op.message}))
        }
        "delete" | "pin" | "unpin" => {
            verify_message(&api, &s.token, op).await?;
            let name = match op.op.as_str() {
                "delete" => "chat.delete",
                "pin" => "pins.add",
                _ => "pins.remove",
            };
            let mut body = thread_body(op)?;
            body["ts"] = json!(op.message);
            api.call(&s.token, name, Some(&body)).await?;
            Ok(json!({}))
        }
        "link" => {
            let reply = verify_message(&api, &s.token, op).await?;
            let msg = reply
                .get("messages")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|m| string(m, "ts") == Some(op.message.as_str()))
                .ok_or(Fault::Forbidden)?;
            let permalink = api
                .call(
                    &s.token,
                    "chat.getPermalink",
                    Some(&json!({"channel":op.channel,"message_ts":op.message})),
                )
                .await?;
            let _ = msg;
            Ok(json!({"url":string(&permalink,"permalink").ok_or(Fault::Unavailable)?}))
        }
        "info" => {
            let room = checked_channel(op)?;
            let reply = api
                .form(&s.token, "conversations.info", &[("channel", room)])
                .await?;
            ok(&reply)?;
            Ok(reply.get("channel").cloned().ok_or(Fault::Unavailable)?)
        }
        "api" => {
            let p = op.payload.as_ref().ok_or(Fault::Invalid)?;
            let method = p
                .get("method")
                .and_then(Value::as_str)
                .filter(|m| {
                    !m.is_empty()
                        && m.len() <= 128
                        && m.split('.').all(|part| {
                            !part.is_empty()
                                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        })
                })
                .ok_or(Fault::Invalid)?;
            if p.as_object().is_none_or(|o| {
                o.keys()
                    .any(|k| !matches!(k.as_str(), "method" | "query" | "body"))
            }) {
                return Err(Fault::Invalid);
            }
            let query = p
                .get("query")
                .filter(|v| v.is_object())
                .cloned()
                .unwrap_or_else(|| json!({}));
            let body = p.get("body");
            let encoded = body.map(Value::to_string).unwrap_or_default();
            if encoded.len() > MAX_API_BYTES {
                return Err(Fault::Invalid);
            }
            let mut form: Vec<(String, String)> = Vec::new();
            for (k, v) in query.as_object().into_iter().flatten() {
                if k.len() > 128 {
                    return Err(Fault::Invalid);
                };
                form.push((k.clone(), scalar(v)?));
            }
            if let Some(b) = body {
                if let Some(obj) = b.as_object() {
                    for (k, v) in obj {
                        form.push((k.clone(), scalar(v)?));
                    }
                } else {
                    form.push(("payload".into(), b.to_string()));
                }
            }
            let refs: Vec<(&str, &str)> =
                form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let reply = if body.is_none() {
                let mut url = api.url.join(method).map_err(|_| Fault::Invalid)?;
                {
                    let mut pairs = url.query_pairs_mut();
                    for (key, value) in &form {
                        pairs.append_pair(key, value);
                    }
                }
                outbound::json(api.client.get(url).bearer_auth(&s.token)).await?
            } else {
                api.form(&s.token, method, &refs).await?
            };
            ok(&reply)?;
            Ok(reply)
        }
        _ => Err(Fault::Invalid),
    }
}

fn scalar(v: &Value) -> Result<String, Fault> {
    match v {
        Value::String(s) if s.len() <= MAX_API_BYTES => Ok(s.clone()),
        Value::String(_) => Err(Fault::Invalid),
        Value::Null => Ok(String::new()),
        Value::Bool(_) | Value::Number(_) => Ok(v.to_string()),
        Value::Array(_) | Value::Object(_) => {
            let encoded = v.to_string();
            (encoded.len() <= MAX_API_BYTES)
                .then_some(encoded)
                .ok_or(Fault::Invalid)
        }
    }
}

pub(crate) async fn platform_read(
    _pool: &sqlx::PgPool,
    _c: &Connection,
    s: &Secrets,
    op: &Operation,
) -> Result<File, Fault> {
    let api = api()?;
    let id = op
        .payload
        .as_ref()
        .and_then(Value::as_str)
        .filter(|id| super::object(id, b"F"))
        .ok_or(Fault::Invalid)?;
    let reply = verify_files(&api, &s.token, op).await?;
    let ts = required(op, "message")?;
    let file = reply
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|m| string(m, "ts") == Some(ts))
        .and_then(|m| m.get("files"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|f| string(f, "id") == Some(id))
        .ok_or(Fault::Forbidden)?;
    let url = string(file, "url_private_download")
        .or_else(|| string(file, "url_private"))
        .ok_or(Fault::Unavailable)?;
    let bytes = download(&api, Some(&s.token), url).await?;
    Ok(File {
        name: string(file, "name").unwrap_or("file").to_owned(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use axum::{
        Router,
        body::Bytes,
        extract::{Path, State},
        http::{HeaderMap, StatusCode, header},
        response::IntoResponse,
        routing::{get, post},
    };
    use serde_json::{Value, json};
    use sqlx::postgres::PgPoolOptions;

    use super::*;
    use crate::channels::commands::Operation;
    use crate::channels::platform::permission;
    use crate::channels::slack::{TEST_API, tests as platform};

    type RecordedApi = (String, String, String);
    type RecordedUpload = (String, Vec<u8>);

    #[derive(Clone)]
    struct Mock {
        api: Arc<Mutex<Vec<RecordedApi>>>,
        uploads: Arc<Mutex<Vec<RecordedUpload>>>,
        next: Arc<AtomicUsize>,
        upload_url: String,
        fail_upload: bool,
        history: Value,
        /// Whether the room is a group direct message.
        group: bool,
    }

    async fn api_call(
        State(mock): State<Mock>,
        Path(method): Path<String>,
        headers: HeaderMap,
        body: Bytes,
    ) -> impl IntoResponse {
        let auth = headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let form = String::from_utf8_lossy(&body).into_owned();
        mock.api
            .lock()
            .expect("API lock")
            .push((method.clone(), auth, form));
        let reply = match method.as_str() {
            "files.getUploadURLExternal" => {
                let n = mock.next.fetch_add(1, Ordering::SeqCst);
                json!({"ok":true,"file_id":format!("F{n:08}"),"upload_url":mock.upload_url})
            }
            "files.completeUploadExternal" => json!({"ok":true,"files":[]}),
            "conversations.info" => json!({"ok": true, "channel": {
                "id": "C0TESTROOM", "is_im": false, "is_mpim": mock.group,
            }}),
            "conversations.history" | "conversations.replies" => mock.history.clone(),
            _ => json!({"ok":true}),
        };
        (StatusCode::OK, reply.to_string())
    }

    async fn upload(
        State(mock): State<Mock>,
        headers: HeaderMap,
        body: Bytes,
    ) -> impl IntoResponse {
        let auth = headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        mock.uploads
            .lock()
            .expect("upload lock")
            .push((auth, body.to_vec()));
        if mock.fail_upload {
            (StatusCode::INTERNAL_SERVER_ERROR, "failure").into_response()
        } else {
            (StatusCode::OK, "ok").into_response()
        }
    }

    async fn serve(history: Value, fail_upload: bool) -> (Mock, url::Url) {
        serve_room(history, fail_upload, false).await
    }

    async fn serve_room(history: Value, fail_upload: bool, group: bool) -> (Mock, url::Url) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let addr = listener.local_addr().expect("mock address");
        let mock = Mock {
            api: Arc::default(),
            uploads: Arc::default(),
            next: Arc::new(AtomicUsize::new(1)),
            upload_url: format!("http://{addr}/upload/file"),
            fail_upload,
            history,
            group,
        };
        let app = Router::new()
            .route("/api/{method}", get(api_call).post(api_call))
            .route("/upload/{*path}", post(upload))
            .with_state(mock.clone());
        tokio::spawn(async move {
            crate::server::serve(
                listener,
                app,
                crate::ingress::IngressPolicy::default(),
                std::future::pending(),
            )
            .await
            .expect("serve mock");
        });
        (
            mock,
            url::Url::parse(&format!("http://{addr}/api/")).expect("mock URL"),
        )
    }

    fn connection() -> Connection {
        Connection {
            id: "0".repeat(32),
            revision: 1,
            sponsor: 1,
            identity: "U0TESTBOT".into(),
            generation: String::new(),
            config: serde_json::from_value(json!({
                "name": "test",
                "provider": "slack",
                "owner": 1,
                "enabled": true,
                "rooms": ["C0TESTROOM"],
            }))
            .expect("config"),
        }
    }

    fn secrets() -> Secrets {
        Secrets {
            token: "xoxb-test-token".into(),
            app_token: "xapp-unused".into(),
        }
    }

    fn pool() -> sqlx::PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgres://test:test@127.0.0.1/test")
            .expect("lazy pool")
    }

    fn operation(op: &str) -> Operation {
        Operation {
            op: op.to_owned(),
            channel: "C0TESTROOM".to_owned(),
            message: "1700000000.000200".to_owned(),
            ..Operation::default()
        }
    }

    fn rich(text: &str, payload: Value) -> Operation {
        Operation {
            op: "rich".to_owned(),
            channel: "C0TESTROOM".to_owned(),
            text: text.to_owned(),
            payload: Some(payload),
            ..Operation::default()
        }
    }

    #[test]
    fn rich_takes_blocks_with_a_fallback_and_nothing_to_click_but_links() {
        let allowed = |text: &str, payload: Value| {
            permission("slack", &rich(text, payload)).as_deref() == Ok("messages.rich")
        };
        let blocks = |block: Value| json!({ "blocks": [block] });
        let button = |url: Value| json!({"type": "button", "text": {"type": "plain_text", "text": "Open"}, "url": url});
        let link = button(json!("https://example.com/"));
        let text = |text: &str| json!({"type": "mrkdwn", "text": text});
        let image =
            json!({"type": "image", "image_url": "https://example.com/a.png", "alt_text": "a"});

        for block in [
            json!({"type": "divider"}),
            json!({"type": "actions", "elements": [link, link]}),
            json!({"type": "section", "text": text("hi <@U0TESTUSER>"), "accessory": link}),
            json!({"type": "section", "text": text("hi"), "accessory": image}),
            json!({"type": "card", "body": text("hi"), "actions": [link]}),
        ] {
            assert!(allowed("Status", blocks(block.clone())), "{block}");
            assert!(!allowed(" ", blocks(block.clone())), "no fallback: {block}");
            assert!(!allowed("<!here> Status", blocks(block)));
        }
        assert!(allowed(
            "",
            json!({"attachments": [{"fallback": "a", "text": "b"}]})
        ));

        let select = json!({"type": "static_select", "action_id": "a", "options": []});
        let press = button(Value::Null);
        for block in [
            json!({"type": "actions", "elements": [link, press]}),
            json!({"type": "actions", "elements": [select]}),
            json!({"type": "actions", "elements": [{"type": "workflow_button"}]}),
            json!({"type": "context_actions", "elements": [{"type": "feedback_buttons"}]}),
            json!({"type": "section", "text": text("hi"), "accessory": press}),
            json!({"type": "section", "text": text("hi"), "accessory": {"type": "overflow"}}),
            json!({"type": "input", "label": "a", "element": {"type": "plain_text_input"}}),
            json!({"type": "container", "child_blocks": [{"type": "actions", "elements": [select]}]}),
            json!({"type": "data_table", "rows": [[{"type": "action_cell", "element": press}]]}),
            // Calls to everyone, however deep.
            json!({"type": "section", "fields": [text("hi"), text("<!channel> hi")]}),
            json!({"type": "context", "elements": [text("<!here|here>")]}),
            json!({"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
                {"type": "broadcast", "range": "everyone"},
            ]}]}),
        ] {
            let attached = json!({"attachments": [{ "blocks": [block] }]});
            assert!(!allowed("Status", attached), "attached: {block}");
            assert!(!allowed("Status", blocks(block.clone())), "{block}");
        }
        let old = json!({"attachments": [{"text": "a", "actions": [{"type": "select"}]}]});
        assert!(!allowed("Status", old));

        let many = |n: usize| json!({ "blocks": vec![json!({"type": "divider"}); n] });
        assert!(allowed("Status", many(MAX_BLOCKS)));
        for refused in [
            many(MAX_BLOCKS + 1),
            many(0),
            json!({"blocks": {}}),
            json!({}),
        ] {
            assert!(!allowed("Status", refused));
        }
    }

    #[tokio::test]
    async fn blocks_slack_refuses_are_invalid_and_only_an_outage_is_unavailable() {
        let op = rich("Status", json!({"blocks": [{"type": "nothing"}]}));
        for (error, expected) in [
            ("invalid_blocks", Fault::Invalid),
            ("too_many_attachments", Fault::Invalid),
            // Slack may have posted it.
            ("internal_error", Fault::Unavailable),
            ("fatal_error", Fault::Unavailable),
        ] {
            let reply = json!({"ok": false, "error": error});
            let (mock, slack) = platform::serve(platform::opened(), reply, Vec::new()).await;
            let (pool, c, s) = (pool(), connection(), secrets());
            let sent = platform_execute(&pool, &c, &s, &op, Vec::new());
            let sent = TEST_API.scope(slack.api.url.clone(), sent).await;
            assert_eq!(sent, Err(expected), "{error}");
            assert_eq!(mock.calls().len(), 1);
        }
    }

    #[test]
    fn only_exact_secure_slack_file_hosts_are_accepted() {
        for host in ["files.slack.com", "downloads.slack-edge.com"] {
            assert!(approved_file_url(&format!("https://{host}/upload/v1/x")).is_ok());
        }
        for url in [
            "http://files.slack.com/x",
            "https://files.slack.com.attacker.test/x",
            "https://attacker.test/files.slack.com/x",
            "https://user@files.slack.com/x",
            "https://files.slack.com:444/x",
            "https://files.slack.com/x#fragment",
        ] {
            assert!(approved_file_url(url).is_err());
        }
    }

    #[tokio::test]
    async fn upload_runs_all_three_stages_without_bearer_on_signed_uploads() {
        let (mock, url) = serve(json!({"ok":true,"messages":[]}), false).await;
        let c = connection();
        let s = secrets();
        let files = vec![
            File {
                name: "first.bin".into(),
                bytes: vec![0, 1, 2],
            },
            File {
                name: "second.bin".into(),
                bytes: vec![3, 4, 5, 6],
            },
        ];
        let result = TEST_API
            .scope(
                url,
                platform_execute(&pool(), &c, &s, &operation("upload"), files),
            )
            .await
            .expect("upload");
        assert_eq!(result["files"].as_array().map(Vec::len), Some(2));
        let calls = mock.api.lock().expect("API lock");
        assert_eq!(
            calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
            [
                "files.getUploadURLExternal",
                "files.getUploadURLExternal",
                "files.completeUploadExternal",
            ]
        );
        assert!(
            calls
                .iter()
                .all(|(_, auth, _)| auth == "Bearer xoxb-test-token")
        );
        assert!(calls[0].2.contains("filename=first.bin"));
        assert!(calls[0].2.contains("length=3"));
        assert!(calls[1].2.contains("filename=second.bin"));
        assert!(calls[1].2.contains("length=4"));
        let completion = url::form_urlencoded::parse(calls[2].2.as_bytes())
            .find(|(key, _)| key == "files")
            .map(|(_, value)| serde_json::from_str::<Vec<Value>>(&value).expect("file list"))
            .expect("completion files field");
        assert_eq!(
            completion
                .iter()
                .filter_map(|file| file["id"].as_str())
                .collect::<Vec<_>>(),
            ["F00000001", "F00000002"]
        );
        drop(calls);
        let uploads = mock.uploads.lock().expect("upload lock");
        assert_eq!(uploads.len(), 2);
        assert!(uploads.iter().all(|(auth, _)| auth.is_empty()));
        assert_eq!(uploads[0].1, [0, 1, 2]);
        assert_eq!(uploads[1].1, [3, 4, 5, 6]);
    }

    #[tokio::test]
    async fn dotted_web_api_methods_support_get_queries() {
        let (mock, url) = serve(json!({"ok":true,"messages":[]}), false).await;
        let c = connection();
        let s = secrets();
        let op = Operation {
            op: "api".into(),
            payload: Some(json!({"method":"files.info","query":{"file":"F00000001"}})),
            ..Operation::default()
        };
        let result = TEST_API
            .scope(url, platform_execute(&pool(), &c, &s, &op, Vec::new()))
            .await
            .expect("API method");
        assert!(result["ok"].as_bool().is_some_and(|ok| ok));
        let calls = mock.api.lock().expect("API lock");
        assert_eq!(calls[0].0, "files.info");
        assert_eq!(calls[0].1, "Bearer xoxb-test-token");
        assert!(calls[0].2.is_empty());
    }

    #[tokio::test]
    async fn failed_signed_upload_never_completes() {
        let (mock, url) = serve(json!({"ok":true,"messages":[]}), true).await;
        let c = connection();
        let s = secrets();
        let result = TEST_API
            .scope(
                url,
                platform_execute(
                    &pool(),
                    &c,
                    &s,
                    &operation("upload"),
                    vec![File {
                        name: "one.bin".into(),
                        bytes: vec![1],
                    }],
                ),
            )
            .await;
        assert_eq!(result, Err(Fault::Unavailable));
        let calls = mock.api.lock().expect("API lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "files.getUploadURLExternal");
    }

    #[tokio::test]
    async fn foreign_attachment_is_rejected_before_download() {
        let (mock, url) = serve(
            json!({
                "ok": true,
                "messages": [{
                    "ts": "1700000000.000200",
                    "files": [{
                        "id": "F00000002",
                        "name": "other.txt",
                        "url_private_download": "https://files.slack.com/private",
                    }],
                }],
            }),
            false,
        )
        .await;
        let c = connection();
        let s = secrets();
        let mut op = operation("read_file");
        op.payload = Some(json!("F00000001"));
        let result = TEST_API
            .scope(url, platform_read(&pool(), &c, &s, &op))
            .await;
        assert_eq!(result.err(), Some(Fault::Forbidden));
        let calls = mock.api.lock().expect("API lock");
        let methods: Vec<_> = calls.iter().map(|call| call.0.as_str()).collect();
        assert_eq!(methods, ["conversations.info", "conversations.history"]);
        assert!(calls[1].2.contains("channel=C0TESTROOM"));
        assert!(mock.uploads.lock().expect("upload lock").is_empty());
    }

    /// The ID of a group direct message looks like a channel's.
    #[tokio::test]
    async fn files_of_a_group_direct_message_are_not_read() {
        let files = json!([{"id": "F00000001", "name": "private.txt", "size": 1}]);
        let history = json!({
            "ok": true, "messages": [{"ts": "1700000000.000200", "files": files}],
        });
        let (mock, url) = serve_room(history, false, true).await;
        let (c, s) = (connection(), secrets());
        let mut read = operation("read_file");
        read.payload = Some(json!("F00000001"));
        let (pool, list) = (pool(), operation("attachments"));
        let listed = platform_execute(&pool, &c, &s, &list, Vec::new());
        let listed = TEST_API.scope(url.clone(), listed).await;
        assert_eq!(listed, Err(Fault::Forbidden));
        let read = TEST_API
            .scope(url, platform_read(&pool, &c, &s, &read))
            .await;
        assert_eq!(read.err(), Some(Fault::Forbidden));
        let calls = mock.api.lock().expect("API lock");
        assert!(calls.iter().all(|call| call.0 == "conversations.info"));
    }
}
