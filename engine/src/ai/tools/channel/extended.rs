//! Fine-grained files, message operations, and explicitly privileged provider APIs.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

use super::sources::Source;
use super::{PlatformDestination, answering, holds};
use crate::ai::tools::{self, Context, Focus};
use crate::auth::Auth;
use crate::channels::commands::Operation;
use crate::channels::platform;
use crate::channels::registry::{self, Connection};
use crate::config::ApprovalMode;
use crate::nodes::ToolOutput;
use crate::{Fault, guard};

const MAX_ACTION: usize = 128 * 1024;
const PAGE: usize = 4 * 1024;
const OPS: &[&str] = &[
    "upload",
    "attachments",
    "read_file",
    "rich",
    "edit",
    "delete",
    "pin",
    "unpin",
    "link",
    "info",
    "api",
];

/// A request of an automatic reply, for the place of the reply.
struct Bound<'a> {
    destination: &'a PlatformDestination,
    /// What an `upload` posts instead of the `files` of its request.
    pictures: Vec<Source>,
}

fn parse(body: Value) -> Result<Map<String, Value>, Fault> {
    match body {
        Value::Object(map) if map.len() <= 24 => Ok(map),
        _ => Err(Fault::Invalid),
    }
}

fn fields(op: &str, map: &Map<String, Value>) -> Result<(), Fault> {
    let allowed: &[&str] = match op {
        "permissions" => &["connection_id"],
        "upload" => &["connection_id", "channel", "thread", "text", "files"],
        "attachments" => &["connection_id", "channel", "thread", "message"],
        "read_file" => &[
            "connection_id",
            "channel",
            "thread",
            "message",
            "payload",
            "offset",
        ],
        "rich" => &["connection_id", "channel", "thread", "text", "payload"],
        "edit" => &["connection_id", "channel", "thread", "message", "text"],
        "delete" | "pin" | "unpin" | "link" => &["connection_id", "channel", "thread", "message"],
        "info" => &["connection_id", "channel"],
        "api" => &["connection_id", "payload"],
        _ => return Err(Fault::Invalid),
    };
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(Fault::Invalid);
    }
    for key in ["connection_id", "channel", "thread", "message", "text"] {
        if map.get(key).is_some_and(|value| !value.is_string()) {
            return Err(Fault::Invalid);
        }
    }
    if map
        .get("offset")
        .is_some_and(|value| value.as_u64().is_none())
    {
        return Err(Fault::Invalid);
    }
    if op == "upload" && map.get("files").is_some_and(|value| !value.is_array()) {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn op_from(
    provider: &str,
    op: &str,
    map: &Map<String, Value>,
    destination: Option<&PlatformDestination>,
) -> Result<Operation, Fault> {
    let mut o = Operation {
        op: op.to_owned(),
        ..Operation::default()
    };
    o.connection_id = map
        .get("connection_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(d) = destination {
        o.connection_id = Some(d.connection_id.clone());
        o.channel = d.channel.clone();
        o.thread = if matches!(op, "attachments" | "read_file") {
            d.incoming_thread.clone()
        } else {
            d.thread.clone()
        };
        o.message = if matches!(
            op,
            "attachments" | "read_file" | "edit" | "delete" | "pin" | "unpin" | "link"
        ) {
            d.message.clone()
        } else {
            String::new()
        };
        o.dm = d.dm;
        o.bound = true;
    } else {
        o.channel = map
            .get("channel")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        o.thread = map.get("thread").and_then(Value::as_str).map(str::to_owned);
        o.message = map
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
    }
    o.text = map
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    o.payload = map.get("payload").cloned();
    if provider == "discord" || provider == "slack" {
        Ok(o)
    } else {
        Err(Fault::Invalid)
    }
}

async fn mode(context: &Context<'_>, commands: bool) -> Result<ApprovalMode, Fault> {
    let approvals = context.approvals().await?;
    Ok(if commands {
        approvals.commands
    } else {
        approvals.channels
    })
}

async fn choose(
    context: &Context<'_>,
    provider: &str,
    map: &Map<String, Value>,
    op: &str,
    destination: Option<&PlatformDestination>,
) -> Result<Connection, Fault> {
    let channel = destination
        .map(|d| d.channel.as_str())
        .or_else(|| map.get("channel").and_then(Value::as_str));
    let id = destination
        .map(|d| d.connection_id.as_str())
        .or_else(|| map.get("connection_id").and_then(Value::as_str));
    let write = matches!(
        op,
        "upload" | "rich" | "edit" | "delete" | "pin" | "unpin" | "link"
    );
    let mut found = super::visible(context.pool, context.bot, provider).await?;
    found.retain(|c| {
        id.is_none_or(|id| c.id == id)
            && (op == "api"
                || destination.is_some_and(|d| d.dm)
                || channel.is_none_or(|channel| c.config.allows_room(channel)))
            && (holds(c, context.bot, |g| if write { g.send } else { g.history })
                || answering(c, context.bot)
                || c.config.has_permissions(context.bot))
    });
    match found.pop() {
        None => Err(Fault::Forbidden),
        Some(_) if !found.is_empty() => Err(Fault::Conflict),
        Some(c) => Ok(c),
    }
}

/// Runs an extended provider operation.
pub(super) async fn execute(
    context: &Context<'_>,
    focus: &Focus,
    verb: &str,
    op: &str,
    body: Value,
) -> Result<Value, Fault> {
    execute_bound(context, focus, verb, op, body, None).await
}

async fn execute_bound(
    context: &Context<'_>,
    focus: &Focus,
    verb: &str,
    op: &str,
    body: Value,
    bound: Option<Bound<'_>>,
) -> Result<Value, Fault> {
    let mut approval = None;
    let result = execute_inner(context, focus, verb, op, body, bound, &mut approval).await;
    tools::record(
        context,
        approval.map_or(context.device, |allowed| allowed.device),
        approval.map_or(0, |allowed| allowed.approval),
        result.as_ref().map(|_| "ok").map_err(|fault| *fault),
    )
    .await?;
    result
}

async fn execute_inner(
    context: &Context<'_>,
    focus: &Focus,
    verb: &str,
    op: &str,
    body: Value,
    bound: Option<Bound<'_>>,
    approval_slot: &mut Option<tools::Allowed>,
) -> Result<Value, Fault> {
    let (destination, pictures) = bound.map_or((None, Vec::new()), |bound| {
        (Some(bound.destination), bound.pictures)
    });
    if op == "permissions" {
        let mut map = parse(body)?;
        if map
            .remove("op")
            .is_some_and(|request_op| request_op.as_str() != Some(op))
        {
            return Err(Fault::Invalid);
        }
        fields(op, &map)?;
        if map.keys().any(|k| k != "connection_id") {
            return Err(Fault::Invalid);
        }
        let provider = match verb {
            "/discord" => "discord",
            "/slack" => "slack",
            _ => return Err(Fault::Invalid),
        };
        let connections = super::visible(context.pool, context.bot, provider).await?;
        let listed: Vec<_> = connections.iter().filter(|c| map.get("connection_id").and_then(Value::as_str).is_none_or(|id| c.id == id)).map(|c| json!({"connection_id": c.id, "permissions": c.config.permissions.get(&context.bot).cloned().unwrap_or_default()})).collect();
        return Ok(json!({"connections":listed}));
    }
    if !OPS.contains(&op) {
        return Err(Fault::Invalid);
    }
    let mut map = parse(body)?;
    if map
        .remove("op")
        .is_some_and(|request_op| request_op.as_str() != Some(op))
    {
        return Err(Fault::Invalid);
    }
    fields(op, &map)?;
    let provider = match verb {
        "/discord" => "discord",
        "/slack" => "slack",
        _ => return Err(Fault::Invalid),
    };
    let operation = op_from(provider, op, &map, destination)?;
    let c = choose(context, provider, &map, op, destination).await?;
    if op == "api" && (!c.config.all_rooms || !c.config.blocked_rooms.is_empty()) {
        return Err(Fault::Forbidden);
    }
    if !c.config.permits(
        context.bot,
        &crate::channels::platform::permission(provider, &operation)?,
    ) {
        return Err(Fault::Forbidden);
    }
    let (files, reviews) = if op == "upload" {
        let files = if pictures.is_empty() {
            map.get("files")
                .and_then(Value::as_array)
                .filter(|v| (1..=10).contains(&v.len()))
                .ok_or(Fault::Invalid)?
                .iter()
                .map(|value| serde_json::from_value(value.clone()).map_err(|_| Fault::Invalid))
                .collect::<Result<Vec<Source>, _>>()?
        } else {
            pictures
        };
        if files
            .iter()
            .any(|source| !c.config.permits(context.bot, source.permission()))
        {
            return Err(Fault::Forbidden);
        }
        let reviews: Vec<Value> = files.iter().map(Source::review).collect::<Result<_, _>>()?;
        (Some(files), Some(reviews))
    } else {
        (None, None)
    };
    if op == "api" {
        let payload = operation.payload.as_ref().ok_or(Fault::Invalid)?;
        guard::check(&payload.to_string())?;
        crate::documents::guarded(payload)?;
    }
    let review = if op == "api" {
        let payload = operation.payload.as_ref().ok_or(Fault::Invalid)?;
        json!({"op":op,"provider":provider,"connection_id":c.id,"connection":c.config.name,"method":payload.get("method"),"path":payload.get("path"),"query":payload.get("query"),"body":payload.get("body")})
    } else {
        json!({"op":op,"provider":provider,"connection_id":c.id,"connection":c.config.name,"channel":if operation.channel.is_empty(){Value::Null}else{json!(operation.channel)},"thread":operation.thread,"message":if operation.message.is_empty(){Value::Null}else{json!(operation.message)},"text":if operation.text.is_empty(){Value::Null}else{json!(operation.text)},"payload":&operation.payload,"sources":reviews})
    };
    let command_source = files.as_ref().is_some_and(|sources| {
        sources.iter().any(|source| {
            matches!(
                source.permission(),
                "files.source.node" | "files.source.url"
            )
        })
    });
    let needs_approval = op == "api"
        || matches!(
            op,
            "upload" | "rich" | "edit" | "delete" | "pin" | "unpin" | "link"
        )
        || command_source;
    let approval = if needs_approval {
        let auth = Auth::new(context.pool.clone());
        let action = if op == "api" {
            format!(
                "{verb} api {provider}: this uses the full bot-token scope, including non-channel reads and account/workspace data. Whoever the connection answers can request admin or moderator actions, and raw API calls can perform equivalent tasks. Review method/path: {review}"
            )
        } else {
            format!("{verb} {review}")
        };
        let channel_manual = matches!(
            op,
            "api" | "upload" | "rich" | "edit" | "delete" | "pin" | "unpin" | "link"
        ) && mode(context, false).await? == ApprovalMode::Manual;
        let commands_manual = command_source && mode(context, true).await? == ApprovalMode::Manual;
        if channel_manual || commands_manual {
            Some(
                tools::ask(
                    context,
                    &auth,
                    &action,
                    operation
                        .channel
                        .is_empty()
                        .then_some("API")
                        .or(Some(operation.channel.as_str())),
                )
                .await?,
            )
        } else {
            None
        }
    } else {
        None
    };
    let opens = destination
        .filter(|_| matches!(op, "upload" | "rich"))
        .and_then(|destination| destination.opens.as_deref());
    *approval_slot = approval;
    async {
        tools::running(context.pool, context).await?;
        tools::active(context, approval.map_or(context.device, |allowed| allowed.device))
            .await?;
        registry::current(context.pool, &c).await?;
        if let Some(sources) = files {
            let mut loaded = Vec::with_capacity(sources.len());
            let device = approval.map_or(context.device, |a| a.device);
            let mut total = 0usize;
            for source in sources {
                let file = source.load(context, focus, device).await?;
                total = total.checked_add(file.bytes.len()).ok_or(Fault::Limited)?;
                if total > crate::channels::platform::MAX_BYTES {
                    return Err(Fault::Limited);
                }
                loaded.push(file);
            }
            tools::running(context.pool, context).await?;
            tools::active(context, approval.map_or(context.device, |allowed| allowed.device))
                .await?;
            registry::current(context.pool, &c).await?;
            if let Some(thread) = opens {
                thread.open(context.pool, &c).await?;
            }
            platform::execute(context.pool, &c, &operation, loaded).await
        } else if op == "read_file" {
            tools::active(context, context.device).await?;
            registry::current(context.pool, &c).await?;
            let file = platform::read(context.pool, &c, &operation).await?;
            let offset = map
                .get("offset")
                .map(|value| {
                    value
                        .as_u64()
                        .and_then(|offset| usize::try_from(offset).ok())
                        .ok_or(Fault::Invalid)
                })
                .transpose()?
                .unwrap_or(0);
            if offset > file.bytes.len() {
                return Err(Fault::Invalid);
            }
            let mut end = (offset + PAGE).min(file.bytes.len());
            let extension = file
                .name
                .rsplit_once('.')
                .map(|(_, extension)| extension.to_ascii_lowercase());
            if matches!(
                extension.as_deref(),
                Some("txt" | "md" | "markdown" | "json" | "csv" | "log" | "xml" | "yaml" | "yml")
            ) && let Ok(text) = std::str::from_utf8(&file.bytes)
            {
                if !text.is_char_boundary(offset) {
                    return Err(Fault::Invalid);
                }
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                return Ok(json!({"name":file.name,"size":file.bytes.len(),"offset":offset,"next_offset":(end < file.bytes.len()).then_some(end),"text":&text[offset..end]}));
            }
            if offset == 0 && file.bytes.len() <= crate::node_wire::MAX_IMAGE
            {
                let mime = match file
                    .name
                    .rsplit_once('.')
                    .map(|(_, ext)| ext.to_ascii_lowercase())
                    .as_deref()
                {
                    Some("png") => Some("image/png"),
                    Some("jpg" | "jpeg") => Some("image/jpeg"),
                    _ => None,
                };
            if let Some(mime) = mime.filter(|mime| match *mime {
                "image/png" => file.bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                "image/jpeg" => file.bytes.starts_with(&[0xff, 0xd8, 0xff]),
                _ => false,
            }) {
                return Ok(json!({"name":file.name,"size":file.bytes.len(),"image":{"mime":mime,"data":STANDARD.encode(&file.bytes)}}));
            }
            }
            Ok(json!({"name":file.name,"size":file.bytes.len(),"offset":offset,"next_offset":(end < file.bytes.len()).then_some(end),"data":STANDARD.encode(&file.bytes[offset..end])}))
        } else {
            tools::active(context, approval.map_or(context.device, |allowed| allowed.device))
                .await?;
            registry::current(context.pool, &c).await?;
            if let Some(thread) = opens {
                thread.open(context.pool, &c).await?;
            }
            platform::execute(context.pool, &c, &operation, Vec::new()).await
        }
    }
    .await
}

pub(in crate::ai::tools) fn image_output(text: &str) -> Option<ToolOutput> {
    let value: Value = serde_json::from_str(text).ok()?;
    let image = value.get("image")?;
    let mime = match image.get("mime")?.as_str()? {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        _ => return None,
    };
    Some(ToolOutput {
        text: json!({"name":value.get("name")?,"size":value.get("size")?}).to_string(),
        image: Some(crate::nodes::Image {
            mime,
            data: image.get("data")?.as_str()?.to_owned(),
        }),
        observation: false,
    })
}

/// Runs an operation of an automatic reply that names no channel. Whatever
/// it says of a place is replaced by that of the accepted incoming event.
pub(super) async fn platform_action(
    context: &Context<'_>,
    focus: &Focus,
    action: &str,
    destination: &PlatformDestination,
) -> Result<Option<ToolOutput>, Fault> {
    let Some((verb, body)) = action.split_once(char::is_whitespace) else {
        return Ok(None);
    };
    if !matches!(verb, "/discord" | "/slack") {
        return Ok(None);
    }
    if body.len() > MAX_ACTION || body.contains('\0') {
        return Err(Fault::Invalid);
    }
    guard::check(action)?;
    let Ok(Value::Object(mut map)) = serde_json::from_str(body) else {
        return Err(Fault::Invalid);
    };
    let Some(op) = map.remove("op").and_then(|v| v.as_str().map(str::to_owned)) else {
        return Err(Fault::Invalid);
    };
    if !OPS.contains(&op.as_str()) {
        return Ok(None);
    }
    fields(&op, &map)?;
    map.remove("channel");
    map.remove("thread");
    map.remove("message");
    map.remove("connection_id");
    let provider = verb.trim_start_matches('/');
    let bound = Bound {
        destination,
        pictures: Vec::new(),
    };
    let value = answer(context, focus, provider, &op, map, bound).await?;
    if op == "read_file" {
        let text = value.to_string();
        if let Some(image) = image_output(&text) {
            return Ok(Some(image));
        }
    }
    Ok(Some(tools::answer(value)?.into()))
}

/// Posts `pictures` at `destination` as one `upload` under `caption`, with
/// the permissions and approvals of any other.
pub(super) async fn show(
    context: &Context<'_>,
    focus: &Focus,
    pictures: Vec<Source>,
    caption: String,
    destination: &PlatformDestination,
) -> Result<(), Fault> {
    let caption = Map::from_iter([("text".to_owned(), caption.into())]);
    let bound = Bound {
        destination,
        pictures,
    };
    answer(
        context,
        focus,
        &destination.provider,
        "upload",
        caption,
        bound,
    )
    .await
    .map(drop)
}

/// Whether [`show`] may post a picture at `destination`, `Forbidden` if not. It
/// logs nothing and asks nobody.
pub(super) async fn postable(
    context: &Context<'_>,
    destination: &PlatformDestination,
) -> Result<(), Fault> {
    let provider = destination.provider.as_str();
    let map = Map::new();
    let operation = op_from(provider, "upload", &map, Some(destination))?;
    let c = choose(context, provider, &map, "upload", Some(destination)).await?;
    registry::current(context.pool, &c).await?;
    let permits = |permission: &str| c.config.permits(context.bot, permission);
    if permits(&platform::permission(provider, &operation)?) && permits("files.source.image") {
        Ok(())
    } else {
        Err(Fault::Forbidden)
    }
}

/// Runs `op` of `provider` at the destination of `bound`, once the connection
/// there still permits it, and logs it.
async fn answer(
    context: &Context<'_>,
    focus: &Focus,
    provider: &str,
    op: &str,
    map: Map<String, Value>,
    bound: Bound<'_>,
) -> Result<Value, Fault> {
    let operation = op_from(provider, op, &map, Some(bound.destination))?;
    let id = &bound.destination.connection_id;
    let c = registry::list(context.pool)
        .await?
        .into_iter()
        .find(|c| &c.id == id)
        .ok_or(Fault::Forbidden)?;
    registry::current(context.pool, &c).await?;
    if c.config.provider != provider
        || !c
            .config
            .permits(context.bot, &platform::permission(provider, &operation)?)
    {
        return Err(Fault::Forbidden);
    }
    let verb = format!("/{provider}");
    tools::logged(context, &format!("{verb} {op}")).await?;
    execute_bound(context, focus, &verb, op, Value::Object(map), Some(bound)).await
}
