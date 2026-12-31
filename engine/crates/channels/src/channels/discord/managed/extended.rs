//! Binary files and explicitly permitted Discord REST operations.

use reqwest::{Method, multipart};
use serde_json::{Value, json};
use url::Url;

use super::super::{Link, snowflake};
use super::{COMPONENTS_V2, link, place};
use crate::channels::commands::Operation;
use crate::channels::mocked;
use crate::channels::platform::File;
use crate::channels::registry::{Connection, Secrets};
use crate::{Fault, outbound};

/// Discord attachment ceiling is deliberately bounded below the shared tool cap.
const MAX_DOWNLOAD: usize = super::super::super::platform::MAX_BYTES;
/// Most components Discord takes in one message, nested ones included.
const MAX_COMPONENTS: usize = 40;
/// The type of a button, and of a component that shows text.
const BUTTON: u64 = 2;
const TEXT: u64 = 10;

/// Whether the `rich` operation `op` holds what croffle posts: either
/// embeds, or components with no mass mention and nothing to click but
/// links. The rest of Discord's rules is left to Discord.
pub fn postable(op: &Operation) -> bool {
    let Some(fields) = op.payload.as_ref().and_then(Value::as_object) else {
        return false;
    };
    if fields
        .keys()
        .any(|key| !matches!(key.as_str(), "embeds" | "components"))
    {
        return false;
    }
    match (fields.get("embeds"), fields.get("components")) {
        (Some(_), Some(_)) => false,
        (Some(embeds), None) => embeds.is_array(),
        (None, Some(components)) => {
            components
                .as_array()
                .is_some_and(|components| !components.is_empty())
                && count(components) + usize::from(!op.text.trim().is_empty()) <= MAX_COMPONENTS
                && !calls_everyone(&op.text)
                && passive(components)
        }
        (None, None) => !op.text.is_empty(),
    }
}

/// How many components `value` holds, nested ones included.
fn count(value: &Value) -> usize {
    match value {
        Value::Array(values) => values.iter().map(count).sum(),
        Value::Object(fields) => {
            usize::from(value["type"].is_u64()) + fields.values().map(count).sum::<usize>()
        }
        _ => 0,
    }
}

/// Whether nothing in `value` calls everyone or waits for a click. croffle
/// handles none, so of what can be pressed only links are left: all else has
/// a `custom_id`, or is a button without a `url`.
fn passive(value: &Value) -> bool {
    match value {
        Value::String(text) => !calls_everyone(text),
        Value::Array(values) => values.iter().all(passive),
        Value::Object(fields) => {
            !fields.contains_key("custom_id")
                && (value["type"] != BUTTON
                    || value["url"].as_str().is_some_and(|url| !url.is_empty()))
                && fields.values().all(passive)
        }
        _ => true,
    }
}

/// Whether `text` mentions `@everyone` or `@here`, which is no part of a
/// longer word or an address.
fn calls_everyone(text: &str) -> bool {
    ["@everyone", "@here"].iter().any(|mention| {
        text.match_indices(mention).any(|(at, _)| {
            let ends = |next: Option<char>| next.is_none_or(|c| !c.is_alphanumeric());
            ends(text[..at].chars().next_back()) && ends(text[at + mention.len()..].chars().next())
        })
    })
}

/// Performs `op`, which [`platform::permission`] has checked.
///
/// [`platform::permission`]: crate::channels::platform::permission
pub async fn platform_execute(
    _pool: &crate::db::PgPool,
    c: &Connection,
    s: &Secrets,
    op: &Operation,
    files: Vec<File>,
) -> Result<Value, Fault> {
    let link = link(s)?;
    match op.op.as_str() {
        "upload" => upload(&link, c, op, files).await,
        "attachments" => {
            let place = place(&link, c, op).await?;
            let msg = message(&link, place.channel, &op.message).await?;
            Ok(json!({"files": attachments(&msg)}))
        }
        "read_file" => Err(Fault::Invalid),
        "rich" => {
            let p = place(&link, c, op).await?;
            let payload = op.payload.as_ref().ok_or(Fault::Invalid)?;
            let mut body = json!({"allowed_mentions": {"parse": [], "replied_user": false}});
            if let Some(components) = payload["components"].as_array() {
                // Such a message has no `content`, so the text is one, too.
                let text =
                    (!op.text.trim().is_empty()).then(|| json!({"type": TEXT, "content": op.text}));
                body["flags"] = json!(COMPONENTS_V2);
                body["components"] = text.into_iter().chain(components.iter().cloned()).collect();
            } else {
                body["content"] = json!(op.text);
                if let Some(embeds) = payload.get("embeds") {
                    body["embeds"] = embeds.clone();
                }
            }
            let request = link.request(Method::POST, &["channels", p.channel, "messages"])?;
            let sent = outbound::composed(request.json(&body)).await?;
            Ok(
                json!({"message": sent["id"].as_str().filter(|v| snowflake(v)).ok_or(Fault::Unavailable)?}),
            )
        }
        "edit" => {
            require_message(op)?;
            let p = place(&link, c, op).await?;
            let body = json!({"content": op.text, "allowed_mentions": {"parse": [], "replied_user": false}});
            let sent = link
                .call(
                    Method::PATCH,
                    &["channels", p.channel, "messages", &op.message],
                    Some(&body),
                )
                .await?;
            Ok(
                json!({"message": sent["id"].as_str().filter(|v| snowflake(v)).ok_or(Fault::Unavailable)?}),
            )
        }
        "delete" | "pin" | "unpin" => {
            require_message(op)?;
            let p = place(&link, c, op).await?;
            let path = if op.op == "delete" {
                vec!["channels", p.channel, "messages", &op.message]
            } else {
                vec!["channels", p.channel, "pins", &op.message]
            };
            let method = if op.op == "pin" {
                Method::PUT
            } else {
                Method::DELETE
            };
            link.call(method, &path, None).await?;
            Ok(json!({"message": "done"}))
        }
        "link" => {
            require_message(op)?;
            let p = place(&link, c, op).await?;
            message(&link, p.channel, &op.message).await?;
            let channel = link.channel(p.channel).await?;
            let guild = channel["guild_id"].as_str().filter(|v| snowflake(v));
            let destination = guild.unwrap_or("@me");
            Ok(
                json!({"url": format!("https://discord.com/channels/{destination}/{}/{}", p.channel, op.message)}),
            )
        }
        "info" => {
            let p = place(&link, c, op).await?;
            let channel = link.channel(p.channel).await?;
            Ok(json!({"id": p.channel, "name": channel["name"], "type": channel["type"]}))
        }
        "api" => raw(&link, op).await,
        _ => Err(Fault::Invalid),
    }
}

pub async fn platform_read(
    _pool: &crate::db::PgPool,
    c: &Connection,
    s: &Secrets,
    op: &Operation,
) -> Result<File, Fault> {
    let link = link(s)?;
    let p = place(&link, c, op).await?;
    let msg = message(&link, p.channel, &op.message).await?;
    let id = op
        .payload
        .as_ref()
        .and_then(Value::as_str)
        .ok_or(Fault::Invalid)?;
    let attachment = msg["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(id))
        .ok_or(Fault::Forbidden)?;
    let name = safe_name(attachment["filename"].as_str().ok_or(Fault::Unavailable)?);
    let raw = attachment["url"].as_str().ok_or(Fault::Unavailable)?;
    let url = Url::parse(raw).map_err(|_| Fault::Unavailable)?;
    let trusted_cdn = (url.scheme() == "https" && url.host_str() == Some("cdn.discordapp.com"))
        || (mocked()
            && url.scheme() == "http"
            && url.port().is_some()
            && url
                .host_str()
                .is_some_and(|host| host == "127.0.0.1" || host == "localhost"));
    if !trusted_cdn || url.username() != "" || url.password().is_some() {
        return Err(Fault::Unavailable);
    }
    // CDN URLs are only used after re-fetching this exact message and matching its attachment ID.
    let response = link
        .client
        .get(url)
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|n| n > MAX_DOWNLOAD as u64)
    {
        return Err(Fault::Unavailable);
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Fault::Unavailable)?;
        if bytes.len().saturating_add(chunk.len()) > MAX_DOWNLOAD {
            return Err(Fault::Invalid);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(File { name, bytes })
}

async fn upload(
    link: &Link,
    c: &Connection,
    op: &Operation,
    files: Vec<File>,
) -> Result<Value, Fault> {
    if files.is_empty()
        || files.len() > 10
        || files.iter().any(|f| f.bytes.len() > MAX_DOWNLOAD)
        || files
            .iter()
            .fold(0usize, |n, f| n.saturating_add(f.bytes.len()))
            > MAX_DOWNLOAD
    {
        return Err(Fault::Invalid);
    }
    let p = place(link, c, op).await?;
    let mut form = multipart::Form::new();
    let mut payload = json!({"allowed_mentions": {"parse": [], "replied_user": false}});
    if !op.text.is_empty() {
        payload["content"] = json!(op.text);
    }
    form = form.text("payload_json", payload.to_string());
    for (i, f) in files.into_iter().enumerate() {
        let part = multipart::Part::bytes(f.bytes)
            .file_name(safe_name(&f.name))
            .mime_str("application/octet-stream")
            .map_err(|_| Fault::Invalid)?;
        form = form.part(format!("files[{i}]"), part);
    }
    let value = outbound::json(
        link.request(Method::POST, &["channels", p.channel, "messages"])?
            .multipart(form),
    )
    .await?;
    let id = value["id"]
        .as_str()
        .filter(|v| snowflake(v))
        .ok_or(Fault::Unavailable)?;
    Ok(json!({"message": id}))
}

async fn message(link: &Link, channel: &str, id: &str) -> Result<Value, Fault> {
    if !snowflake(id) {
        return Err(Fault::Invalid);
    }
    let msg = link
        .call(Method::GET, &["channels", channel, "messages", id], None)
        .await?;
    if msg["id"] != id || msg["channel_id"] != channel {
        return Err(Fault::Forbidden);
    }
    Ok(msg)
}

fn attachments(msg: &Value) -> Vec<Value> {
    msg["attachments"].as_array().into_iter().flatten().filter_map(|a| {
        Some(json!({"id": a["id"].as_str()?.to_owned(), "name": safe_name(a["filename"].as_str()?), "size": a["size"].as_u64()?}))
    }).collect()
}

fn require_message(op: &Operation) -> Result<(), Fault> {
    snowflake(&op.message).then_some(()).ok_or(Fault::Invalid)
}

fn safe_name(name: &str) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let clean: String = leaf.chars().filter(|c| !c.is_control()).take(180).collect();
    if clean.is_empty() {
        "file".into()
    } else {
        clean
    }
}

async fn raw(link: &Link, op: &Operation) -> Result<Value, Fault> {
    let payload = op.payload.as_ref().ok_or(Fault::Invalid)?;
    let method = payload["method"]
        .as_str()
        .ok_or(Fault::Invalid)?
        .to_ascii_uppercase();
    let method = Method::from_bytes(method.as_bytes()).map_err(|_| Fault::Invalid)?;
    let path = payload["path"].as_str().ok_or(Fault::Invalid)?;
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['?', '#', '%', '\\']) {
        return Err(Fault::Invalid);
    }
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if parts.iter().any(|p| {
        p.is_empty()
            || *p == "."
            || *p == ".."
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'@')
    }) {
        return Err(Fault::Invalid);
    }
    let query = payload.get("query").and_then(Value::as_object);
    let body = payload.get("body");
    let mut request = link.request(method, &parts)?;
    if let Some(query) = query {
        request = request.query(query);
    }
    if let Some(body) = body {
        request = request.json(body);
    }
    outbound::json(request).await
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{MAX_COMPONENTS, platform_execute, platform_read, safe_name};
    use crate::Fault;
    use crate::channels::commands::Operation;
    use crate::channels::platform::{File, permission};

    fn rich(text: &str, payload: Value) -> Operation {
        Operation {
            op: "rich".into(),
            channel: "100".into(),
            text: text.into(),
            payload: Some(payload),
            ..Operation::default()
        }
    }

    #[test]
    fn rich_takes_embeds_or_components_with_nothing_to_click_but_links() {
        let allowed = |text: &str, payload: Value| {
            permission("discord", &rich(text, payload)).as_deref() == Ok("messages.rich")
        };
        let components = |component: Value| json!({ "components": [component] });
        let text = |content: &str| json!({"type": 10, "content": content});
        let link = json!({"type": 2, "style": 5, "label": "Open", "url": "https://example.com/"});
        let media = json!({"url": "https://example.com/a.png"});

        for component in [
            text("Mail a@here.example, ask <@7>"),
            json!({"type": 1, "components": [link]}),
            json!({"type": 9, "components": [text("a")], "accessory": link}),
            json!({"type": 9, "components": [text("a")], "accessory": {"type": 11, "media": media}}),
            json!({"type": 12, "items": [{"media": media}]}),
            json!({"type": 17, "components": [text("a"), {"type": 14}, text("b")]}),
        ] {
            assert!(allowed("", components(component.clone())), "{component}");
            let both = json!({"components": [component], "embeds": []});
            assert!(!allowed("", both), "both kinds");
        }
        let press = json!({"type": 2, "style": 1, "label": "Go", "custom_id": "go"});
        let premium = json!({"type": 2, "style": 6, "sku_id": "1"});
        let select = json!({"type": 3, "custom_id": "pick", "options": []});
        for component in [
            json!({"type": 1, "components": [link, press]}),
            json!({"type": 1, "components": [select]}),
            json!({"type": 1, "components": [premium]}),
            json!({"type": 9, "components": [text("a")], "accessory": press}),
            json!({"type": 17, "components": [{"type": 1, "components": [press]}]}),
            text("@everyone look"),
            json!({"type": 17, "components": [
                {"type": 9, "components": [text("Look, @here!")], "accessory": link},
            ]}),
        ] {
            assert!(!allowed("", components(component.clone())), "{component}");
        }
        assert!(!allowed("@here", components(text("a"))));

        // Nested ones and the text count, too.
        let nested = |n: usize| components(json!({"type": 17, "components": vec![text("a"); n]}));
        assert!(allowed("", nested(MAX_COMPONENTS - 1)));
        assert!(!allowed("a", nested(MAX_COMPONENTS - 1)));
        assert!(!allowed("", nested(MAX_COMPONENTS)));
        for refused in [json!({"components": []}), json!({"flags": 4}), json!({})] {
            assert!(!allowed("", refused.clone()), "{refused}");
        }
    }

    #[tokio::test]
    async fn components_are_sent_alone_and_embeds_as_before() {
        let (mock, api) = super::super::tests::mock().await;
        mock.answer("POST /channels/300/messages", 200, json!({"id": "400"}));
        let row = json!({"type": 1, "components": [
            {"type": 2, "style": 5, "label": "Open", "url": "https://example.com/"},
        ]});
        let embed = json!({"title": "Release"});
        let quiet = json!({"parse": [], "replied_user": false});
        for (text, payload, expected) in [
            (
                "Status",
                json!({"components": [row]}),
                json!({
                    "flags": 32768, "allowed_mentions": quiet,
                    "components": [{"type": 10, "content": "Status"}, row],
                }),
            ),
            (
                "",
                json!({"components": [row]}),
                json!({"flags": 32768, "allowed_mentions": quiet, "components": [row]}),
            ),
            (
                "Status",
                json!({"embeds": [embed]}),
                json!({"content": "Status", "allowed_mentions": quiet, "embeds": [embed]}),
            ),
        ] {
            let mut op = rich(text, payload);
            op.thread = Some("300".into());
            assert_eq!(run(&api, &op).await, Ok(json!({"message": "400"})));
            let raw = std::mem::take(&mut *mock.raw.lock().expect("raw requests"));
            let (call, _, body) = raw.last().expect("a message");
            assert_eq!(call, "POST /channels/300/messages");
            let body: Value = serde_json::from_slice(body).expect("JSON");
            assert_eq!(body, expected);
        }
    }

    #[tokio::test]
    async fn a_message_discord_refuses_is_invalid_and_an_outage_unavailable() {
        for (status, expected) in [(400, Fault::Invalid), (500, Fault::Unavailable)] {
            let (mock, api) = super::super::tests::mock().await;
            let refusal = json!({"code": 50035, "message": "Invalid Form Body"});
            mock.answer("POST /channels/100/messages", status, refusal);
            let op = rich("", json!({"components": [{"type": 14, "spacing": 9}]}));
            assert_eq!(run(&api, &op).await, Err(expected), "{status}");
        }
    }

    async fn run(api: &url::Url, op: &Operation) -> Result<Value, Fault> {
        let pool = crate::db::PgPool::connect_lazy("postgres://postgres:postgres@127.0.0.1/test")
            .expect("lazy test pool");
        let (c, s) = (
            super::super::tests::connection(),
            super::super::tests::secrets(),
        );
        let sent = platform_execute(&pool, &c, &s, op, Vec::new());
        super::super::super::TEST_API.scope(api.clone(), sent).await
    }

    #[test]
    fn attachment_name_is_a_leaf_without_controls() {
        assert_eq!(safe_name("../../private\nsecret.txt"), "privatesecret.txt");
        assert_eq!(safe_name(""), "file");
    }

    #[tokio::test]
    async fn multipart_upload_preserves_bytes_and_checks_thread_placement() {
        let (mock, api) = super::super::tests::mock().await;
        mock.answer(
            "GET /channels/300",
            200,
            json!({"id":"300","type":11,"parent_id":"100"}),
        );
        mock.answer("POST /channels/300/messages", 200, json!({"id":"400"}));
        let c = super::super::tests::connection();
        let pool = crate::db::PgPool::connect_lazy("postgres://postgres:postgres@127.0.0.1/test")
            .expect("lazy test pool");
        let op = Operation {
            op: "upload".into(),
            channel: "100".into(),
            thread: Some("300".into()),
            text: "files".into(),
            ..Operation::default()
        };
        let file_bytes = vec![0, 255, 17, 128, 42];
        let second_bytes = vec![255, 0, 88, 13];
        let result = super::super::super::TEST_API
            .scope(
                api.clone(),
                platform_execute(
                    &pool,
                    &c,
                    &super::super::tests::secrets(),
                    &op,
                    vec![
                        File {
                            name: "asset.bin".into(),
                            bytes: file_bytes.clone(),
                        },
                        File {
                            name: "second.bin".into(),
                            bytes: second_bytes.clone(),
                        },
                    ],
                ),
            )
            .await
            .expect("multipart upload");
        assert_eq!(result["message"], "400");
        {
            let raw = mock.raw.lock().expect("raw requests");
            let (_, content_type, body) = raw
                .iter()
                .find(|(call, _, _)| call == "POST /channels/300/messages")
                .expect("multipart request");
            assert!(
                content_type.starts_with("multipart/form-data; boundary="),
                "{content_type}"
            );
            assert!(
                body.windows(file_bytes.len())
                    .any(|window| window == file_bytes)
            );
            assert!(
                body.windows(second_bytes.len())
                    .any(|window| window == second_bytes)
            );
        }

        mock.answer(
            "GET /channels/301",
            200,
            json!({"id":"301","type":11,"parent_id":"101"}),
        );
        let denied = Operation {
            thread: Some("301".into()),
            ..op
        };
        assert_eq!(
            super::super::super::TEST_API
                .scope(
                    api,
                    platform_execute(
                        &pool,
                        &c,
                        &super::super::tests::secrets(),
                        &denied,
                        vec![File {
                            name: "a".into(),
                            bytes: vec![1]
                        }],
                    )
                )
                .await
                .expect_err("outside thread denied"),
            crate::Fault::Forbidden
        );
        assert!(
            !mock
                .names()
                .iter()
                .any(|call| call == "POST /channels/301/messages")
        );
    }

    /// People who see a room need not see its private threads.
    #[tokio::test]
    async fn files_in_a_private_thread_are_read_only_for_a_message_written_there() {
        let (mock, api) = super::super::tests::mock().await;
        // Not one of the public threads the mock already knows.
        mock.answer(
            "GET /channels/310",
            200,
            json!({"id": "310", "type": 12, "parent_id": "100"}),
        );
        mock.answer(
            "GET /channels/310/messages/201",
            200,
            json!({"id": "201", "channel_id": "310", "attachments": []}),
        );
        let (c, s) = (
            super::super::tests::connection(),
            super::super::tests::secrets(),
        );
        let pool = crate::db::PgPool::connect_lazy("postgres://postgres:postgres@127.0.0.1/test")
            .expect("lazy test pool");
        let mut op = Operation {
            op: "attachments".into(),
            channel: "100".into(),
            thread: Some("310".into()),
            message: "201".into(),
            ..Operation::default()
        };
        for (bound, expected) in [
            (false, Err(crate::Fault::Forbidden)),
            (true, Ok(json!({"files": []}))),
        ] {
            op.bound = bound;
            let listed = platform_execute(&pool, &c, &s, &op, Vec::new());
            let listed = super::super::super::TEST_API
                .scope(api.clone(), listed)
                .await;
            assert_eq!(listed, expected);
        }
    }

    #[tokio::test]
    async fn download_refetches_message_and_returns_matching_attachment_bytes() {
        let (mock, api) = super::super::tests::mock().await;
        let mut attachment_url = api.clone();
        attachment_url.set_path("/cdnfile");
        mock.answer(
            "GET /channels/100/messages/201",
            200,
            json!({
                "id":"201","channel_id":"100",
                "attachments":[{"id":"77","filename":"safe.txt","size":15,"url":attachment_url.to_string()}]
            }),
        );
        let op = Operation {
            op: "read_file".into(),
            channel: "100".into(),
            message: "201".into(),
            payload: Some(Value::String("77".into())),
            ..Operation::default()
        };
        let c = super::super::tests::connection();
        let pool = crate::db::PgPool::connect_lazy("postgres://postgres:postgres@127.0.0.1/test")
            .expect("lazy test pool");
        let file = super::super::super::TEST_API
            .scope(
                api,
                platform_read(&pool, &c, &super::super::tests::secrets(), &op),
            )
            .await
            .expect("verified attachment download");
        assert_eq!(file.name, "safe.txt");
        assert_eq!(file.bytes, b"verified binary");
        assert!(
            mock.names()
                .contains(&"GET /channels/100/messages/201".to_owned())
        );
    }
}
