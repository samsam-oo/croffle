//! Closed, account-bound app operations. The enum selects a concrete domain
//! function, never a router, URL, HTTP method, or caller-supplied headers.
//!
//! Existing device adapters retain their input schemas, transaction checks and
//! structured status bodies, just as when invoked by the AI management tool.
//! The authenticated workspace is fixed before this module is entered.

use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Extension;
use axum::body::{Body, to_bytes};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use croffle_proto::v1::{RpcInvoke, RpcMethod, RpcReply};
use croffle_proto::{MAX_RPC_ARGUMENT_BYTES, MAX_RPC_REPLY_BYTES};
use serde_json::{Map, Value};
use tokio::time;

use super::Origin;
use crate::ai::{self, data, tools};
use crate::events::posts::Known;
use crate::http::{self, AppState};
use crate::services::Services;
use crate::state::Base;
use crate::{
    Fault, accounts, api, channels, chat, connect, documents, federation, images, inbox,
    integrations, mcp, nodes, notifications, people, telemetry, usage, vault,
};

const MAX_COOKIE: usize = 4096;

/// `input` is the complete, credited argument, with `meta.data` moved out by
/// the transport. Replies are complete; the transport owns bounded framing.
pub(super) async fn invoke(
    state: &AppState,
    device: i64,
    origin: &Origin,
    meta: RpcInvoke,
    input: Vec<u8>,
) -> Result<RpcReply, Fault> {
    let method = RpcMethod::try_from(meta.method).map_err(|_| Fault::Invalid)?;
    validate(method, &meta, input.len())?;
    let state = state.acting(device);
    let headers = headers(origin, method, &meta)?;
    api::device(&state, &headers).await?;
    if matches!(
        method,
        RpcMethod::VaultGet
            | RpcMethod::VaultChange
            | RpcMethod::VaultRequestsGet
            | RpcMethod::VaultRequestsChange
    ) && !http::vault_transport(&headers, &origin.client)
    {
        return Err(Fault::Forbidden);
    }

    let body = if method == RpcMethod::ImageUpload || input.is_empty() {
        input
    } else {
        croffle_proto::decode_value(&input).map_err(|_| Fault::Invalid)?
    };
    // Enforce each original domain bound on the decoded representation, not
    // only the binary envelope (escaping can make the former much larger).
    if body.len() > body_limit(method) {
        return reply(
            http::json(
                StatusCode::PAYLOAD_TOO_LARGE,
                r#"{"error":"payload_too_large"}"#,
            ),
            method,
            browser(origin),
        )
        .await;
    }
    validate_arguments(method, &meta, &body)?;
    let changes = changes(method, &body);
    let uri = query(method, &body)?;
    let mut request = Request::new(Body::from(body));
    *request.headers_mut() = headers;
    *request.uri_mut() = uri;
    request.extensions_mut().insert(origin.client);
    if origin.rooms.load(Ordering::Acquire) {
        request.extensions_mut().insert(Known);
    }

    // The domain's original bound still applies when the RPC caller grants a
    // longer deadline. Collection is inside it too, including node databases.
    let operation = async {
        let response = dispatch(State(state.clone()), origin, method, &meta, request).await;
        if response.status().is_success() && changes {
            state.changes.publish(method);
        }
        reply(response, method, browser(origin)).await
    };
    match time::timeout(time_limit(method), operation).await {
        Ok(answer) => answer,
        Err(_) => reply(http::timed_out(), method, browser(origin)).await,
    }
}

fn browser(origin: &Origin) -> bool {
    origin.headers.contains_key(header::ORIGIN) || origin.headers.contains_key("sec-fetch-site")
}

/// Metadata is method-specific. Ignoring an unexpected target, cookie or
/// argument would let malformed calls silently act on a different capability.
fn validate(method: RpcMethod, meta: &RpcInvoke, size: usize) -> Result<(), Fault> {
    use RpcMethod::*;
    if method == Unspecified
        || size > MAX_RPC_ARGUMENT_BYTES
        || usize::try_from(meta.size).ok() != Some(size)
        || !meta.data.is_empty()
    {
        return Err(Fault::Invalid);
    }
    let targeted = matches!(
        method,
        NodeSetScopes
            | NodeSetName
            | NodeUpdateStatus
            | NodeUpdateStart
            | NodeBotImport
            | NodeMcpCatalog
            | DeviceRevoke
            | ImageDownload
            | JobGet
            | JobStop
            | BotWaitReply
    );
    if (targeted && meta.target <= 0) || (!targeted && meta.target != 0) {
        return Err(Fault::Invalid);
    }
    if (method != ImageDownload && meta.index != 0)
        || (method == ImageDownload && meta.index as usize >= images::MAX_IMAGES)
        || (meta.scopes != 0
            && !matches!(method, NodesList | NodeSetScopes | NodeSetName)
            && !from_installed_app(method, meta.scopes))
        || meta.scopes & !crate::node_wire::ALL != 0
        || (!meta.etag.is_empty()
            && !matches!(
                method,
                AccountsGet | SocialGet | PeopleGet | UsageGet | InboxGet
            ))
        || meta.etag.len() > http::MAX_URI_LEN
        || (!meta.mime.is_empty() && method != ImageUpload)
        || meta.mime.len() > 128
        || (meta.port != 0
            && (!matches!(method, McpOauthChange | McpOauthNativeComplete | Manage)
                || !(1024..=65535).contains(&meta.port)))
        || (!meta.cookie.is_empty() && method != McpOauthNativeComplete)
        || meta.cookie.len() > MAX_COOKIE
        || (method == McpOauthNativeComplete && meta.port == 0)
        || (read_only(method) && !queried(method) && method != PeopleGet && size != 0)
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

/// The desktop app up to 1.0.4 sends every scope with all it asks about its
/// own node. Here they mean nothing: [`headers`] drops them.
fn from_installed_app(method: RpcMethod, scopes: u32) -> bool {
    use RpcMethod::*;
    scopes == crate::node_wire::ALL
        && matches!(
            method,
            LinkedNodeGet | LinkedNodeInvite | BotsList | DeviceRevoke
        )
}

/// Preserve only trusted handshake context; the argument cannot introduce
/// forwarded addresses, authorization, origin, host, or arbitrary headers.
fn headers(origin: &Origin, method: RpcMethod, meta: &RpcInvoke) -> Result<HeaderMap, Fault> {
    let is_browser = browser(origin);
    if is_browser && (meta.port != 0 || !meta.cookie.is_empty()) {
        return Err(Fault::Forbidden);
    }
    let mut headers = origin.headers.clone();
    for name in [
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::IF_NONE_MATCH,
        mcp::oauth::PORT_HEADER,
        header::HeaderName::from_static(nodes::SCOPES_HEADER),
    ] {
        headers.remove(name);
    }
    // Browsers retain the HttpOnly upgrade binding for OAuth (including a
    // /manage approval). Native callbacks must supply their own flow cookie.
    if !is_browser {
        headers.remove(header::COOKIE);
    }
    headers.insert(
        header::CONTENT_TYPE,
        if method == RpcMethod::ImageUpload {
            HeaderValue::from_str(&meta.mime).map_err(|_| Fault::Invalid)?
        } else {
            HeaderValue::from_static("application/json")
        },
    );
    if matches!(
        method,
        RpcMethod::NodesList | RpcMethod::NodeSetScopes | RpcMethod::NodeSetName
    ) {
        headers.insert(
            nodes::SCOPES_HEADER,
            HeaderValue::from_str(&meta.scopes.to_string()).map_err(|_| Fault::Invalid)?,
        );
    }
    if !meta.etag.is_empty() {
        headers.insert(
            header::IF_NONE_MATCH,
            HeaderValue::from_str(&meta.etag).map_err(|_| Fault::Invalid)?,
        );
    }
    if meta.port != 0 {
        headers.insert(
            mcp::oauth::PORT_HEADER,
            HeaderValue::from_str(&meta.port.to_string()).map_err(|_| Fault::Invalid)?,
        );
    }
    if !meta.cookie.is_empty() {
        // One native flow binding, never a cookie list or Set-Cookie syntax.
        let (name, value) = meta.cookie.split_once('=').ok_or(Fault::Invalid)?;
        if name.is_empty()
            || value.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(Fault::Invalid);
        }
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&meta.cookie).map_err(|_| Fault::Invalid)?,
        );
    }
    Ok(headers)
}

/// A callback port is meaningful only on the exact native start/approval,
/// never on a review or another action that would silently ignore it.
fn validate_arguments(method: RpcMethod, meta: &RpcInvoke, body: &[u8]) -> Result<(), Fault> {
    if meta.port == 0 || method == RpcMethod::McpOauthNativeComplete {
        return Ok(());
    }
    let body: Map<String, Value> = serde_json::from_slice(body).map_err(|_| Fault::Invalid)?;
    let expected = match method {
        RpcMethod::McpOauthChange => ("op", "start"),
        RpcMethod::Manage => ("action", "approve"),
        _ => return Err(Fault::Invalid),
    };
    if body.get(expected.0).and_then(Value::as_str) != Some(expected.1) {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn queried(method: RpcMethod) -> bool {
    matches!(
        method,
        RpcMethod::BotWaitsList
            | RpcMethod::BotWaitReply
            | RpcMethod::UsageGet
            | RpcMethod::JobsList
    )
}

/// Only four fixed query schemas are adapted to the existing domain parsers.
/// No query text, URL, path or verb is ever accepted from the caller.
fn query(method: RpcMethod, body: &[u8]) -> Result<Uri, Fault> {
    if !queried(method) || body.is_empty() {
        return Ok(Uri::from_static("/"));
    }
    let fields: Map<String, Value> = serde_json::from_slice(body).map_err(|_| Fault::Invalid)?;
    let names: &[&str] = match method {
        RpcMethod::BotWaitsList => &["session_id", "limit", "before"],
        RpcMethod::BotWaitReply => &["session_id", "offset"],
        RpcMethod::UsageGet => &["zone", "from", "to", "by"],
        RpcMethod::JobsList => &["session_id"],
        _ => return Err(Fault::Invalid),
    };
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in fields {
        if !names.contains(&name.as_str()) {
            return Err(Fault::Invalid);
        }
        query.append_pair(&name, value.as_str().ok_or(Fault::Invalid)?);
    }
    let query = query.finish();
    if query.len() > http::MAX_URI_LEN {
        return Err(Fault::Invalid);
    }
    format!("/?{query}").parse().map_err(|_| Fault::Invalid)
}

fn read_only(method: RpcMethod) -> bool {
    use RpcMethod::*;
    matches!(
        method,
        AccountsGet
            | LinksList
            | SocialGet
            | FederationGet
            | BotsList
            | PeopleGet
            | PeoplePending
            | NodesList
            | NodeUpdateStatus
            | LinkedNodeGet
            | NodeMcpCatalog
            | DevicesList
            | HiddenChatsGet
            | ImageDownload
            | ChatTreeGet
            | TelemetryGet
            | InboxGet
            | AlertPolicyGet
            | NotificationsGet
            | WebNotificationsGet
            | NotificationBinding
            | AiGet
            | AiHelperGet
            | AiImagesGet
            | AiApprovalsGet
            | AiLearningGet
            | AiDreamsGet
            | AiPermissionsGet
            | AiAskingGet
            | JobsList
            | JobGet
            | UsageGet
            | SchedulesGet
            | McpGet
            | McpOauthGet
            | IntegrationsGet
            | VaultGet
            | VaultRequestsGet
            | QuestionsGet
            | ChannelsGet
            | BotWaitsList
            | BotWaitReply
            | AutoOrganizeGet
            | SecurityNotificationsGet
    )
}

fn body_limit(method: RpcMethod) -> usize {
    use RpcMethod::*;
    match method {
        BotImport => http::MAX_BOT_IMPORT_BYTES,
        BotProfile => http::MAX_BOT_PROFILE_BYTES,
        AccountsChange => http::MAX_ACCOUNTS_BYTES,
        SocialChange => http::MAX_SOCIAL_BYTES,
        FederationChange => federation::settings::MAX_BYTES,
        PeopleChange => http::MAX_PEOPLE_BYTES,
        NodeSetScopes => http::MAX_NODE_GRANT_BYTES,
        NodeBotImport => http::MAX_NODE_IMPORT_BYTES,
        ImageUpload => images::MAX_BYTES,
        ChatTreeChange => http::MAX_TREE_BYTES,
        InboxChange => inbox::MAX_BYTES,
        NotificationsSet | WebNotificationsSet => http::MAX_NOTIFICATIONS_BYTES,
        AiSettingsSet => http::MAX_AI_SETTINGS_BYTES,
        AiDreamsChange | Skills => http::MAX_IDEA_BYTES,
        SchedulesChange => http::MAX_SCHEDULE_BYTES,
        Manage => http::MAX_MANAGE_BYTES,
        Documents => http::MAX_DOCUMENT_BYTES,
        McpChange => http::MAX_MCP_BYTES,
        McpOauthChange | McpOauthNativeComplete => http::MAX_MCP_OAUTH_BYTES,
        IntegrationsChange => http::MAX_INTEGRATIONS_BYTES,
        VaultChange | VaultRequestsChange => vault::MAX_BYTES,
        QuestionAnswer => tools::asking::MAX_BYTES,
        ChannelsChange => http::MAX_CHANNELS_BYTES,
        ConnectedApps => http::MAX_CONNECT_BYTES,
        ChatArchived => chat::archived::MAX_BYTES,
        AcpInstruct | AcpAnswer => chat::acp::MAX_BYTES,
        BotWaitsList | BotWaitReply | UsageGet | JobsList => http::MAX_URI_LEN,
        _ => http::MAX_JSON_BYTES,
    }
}

fn time_limit(method: RpcMethod) -> Duration {
    use RpcMethod::*;
    match method {
        BotImport => http::BOT_IMPORT_TIMEOUT,
        NodeBotImport => http::NODE_IMPORT_TIMEOUT,
        McpOauthChange | McpOauthNativeComplete => http::MCP_OAUTH_TIMEOUT,
        IntegrationsChange => http::INTEGRATIONS_TIMEOUT,
        ChannelsChange => http::CHANNELS_TIMEOUT,
        PeopleChange => http::PEOPLE_TIMEOUT,
        ChatTreeChange => http::TREE_TIMEOUT,
        ChatRewind | ChatFork => http::BRANCH_TIMEOUT,
        Manage => http::MANAGE_TIMEOUT,
        VaultRequestsChange => http::SECRET_REQUESTS_TIMEOUT,
        VaultChange => http::VAULT_TIMEOUT,
        ImageUpload => http::IMAGE_TIMEOUT,
        NotificationTest => notifications::trial::TIMEOUT,
        _ => http::REQUEST_TIMEOUT,
    }
}

/// Read variants sharing a method never publish an invalidation, otherwise a
/// settings subscriber refreshing its view could cause an endless refresh loop.
fn changes(method: RpcMethod, body: &[u8]) -> bool {
    use RpcMethod::*;
    if read_only(method)
        || matches!(
            method,
            Unspecified
                | ChatHistory
                | ChatReact
                | AcpList
                | AcpDetail
                | AcpBody
                | ChatContext
                | ChatSearch
                | ChatQuotes
                | NotificationPreview
                | NotificationTest
                | AiModels
                | NodeBotImport
                | ChatArchived
                | AiAskingAnswersList
                | TelemetryReport
        )
    {
        return false;
    }
    let field = match method {
        BotProfile | Skills | Documents | SchedulesChange | ChannelsChange | ConnectedApps
        | ConnectedAppConsent | IntegrationsChange | VaultChange | PeopleChange
        | ChatTreeChange => "op",
        Manage | AiLogin | VaultRequestsChange => "action",
        _ => return true,
    };
    let Ok(body) = serde_json::from_slice::<Map<String, Value>>(body) else {
        return false;
    };
    match (method, body.get(field).and_then(Value::as_str)) {
        (BotProfile, Some("save" | "save_proxy" | "edit" | "forget"))
        | (
            Skills,
            Some(
                "create" | "update" | "enable" | "disable" | "promote" | "demote" | "delete"
                | "visibility" | "batch",
            ),
        )
        | (Documents, Some("create" | "edit" | "link"))
        | (Manage, Some("approve" | "complete"))
        | (ChannelsChange, Some("save" | "remove"))
        | (ConnectedAppConsent, Some("allow" | "deny")) => true,
        (BotProfile | Skills | Documents | Manage | ChannelsChange | ConnectedAppConsent, _) => {
            false
        }
        // The event it logs tells every device already.
        (ChatTreeChange, Some("fold"))
        | (SchedulesChange, Some("list" | "now" | "runs"))
        | (ConnectedApps, Some("get"))
        | (IntegrationsChange, Some("apps" | "existing" | "poll"))
        | (VaultChange, Some("browse_provider"))
        | (VaultRequestsChange, Some("other_logins"))
        | (PeopleChange, Some("typing" | "unsent"))
        | (AiLogin, Some("poll" | "check")) => false,
        _ => true,
    }
}

/// The part of `state` the services take.
fn services(state: &AppState) -> State<Services> {
    State(Services::clone(state))
}

/// Box only the selected operation. An async match would embed the largest
/// unrelated handler future in every call, including simple reads.
fn dispatch(
    state: State<AppState>,
    origin: &Origin,
    method: RpcMethod,
    meta: &RpcInvoke,
    request: Request,
) -> Pin<Box<dyn Future<Output = Response> + Send>> {
    use RpcMethod::*;
    // All targets were checked before constructing these typed arguments;
    // image indices are bounded before their narrowing conversion.
    let target = Ok(Path(meta.target));
    let client = Extension(origin.client);
    macro_rules! headers {
        () => {
            request.into_parts().0.headers
        };
    }
    macro_rules! query {
        ($handler:path) => {
            query!($handler, state)
        };
        ($handler:path, $state:expr) => {{
            let (parts, _) = request.into_parts();
            Box::pin($handler($state, parts.headers, parts.uri))
        }};
    }
    match method {
        Unspecified => Box::pin(async { http::fault(Fault::Invalid) }),
        AccountsGet => Box::pin(accounts::api::get(state, headers!())),
        LinksList => Box::pin(accounts::links::list(state, headers!())),
        AccountsChange => Box::pin(accounts::api::post(state, request)),
        SocialGet => Box::pin(accounts::social::get(state, headers!())),
        SocialChange => Box::pin(accounts::social::post(state, request)),
        FederationGet => Box::pin(federation::settings::get(state, headers!())),
        FederationChange => Box::pin(federation::settings::post(state, client, request)),
        BotsList => Box::pin(api::bots(state, headers!())),
        BotCreate => Box::pin(api::create_bot(state, request)),
        BotImport => Box::pin(api::import_bot(state, request)),
        BotDelete => Box::pin(api::delete_bot(state, request)),
        BotProfile => Box::pin(documents::profile::handle(services(&state), request)),
        PeopleGet => Box::pin(people::get(state, request)),
        PeopleChange => Box::pin(people::post(state, request)),
        PeoplePending => Box::pin(people::pending(state, headers!())),
        NodesList => Box::pin(nodes::list(services(&state), headers!())),
        NodeInvite => Box::pin(api::pair_node(state, request)),
        LinkedNodeGet => Box::pin(api::linked_node(state, headers!())),
        LinkedNodeInvite => Box::pin(api::invite_linked_node(state, request)),
        NodeSetScopes => Box::pin(nodes::set_scopes(services(&state), target, request)),
        NodeSetName => Box::pin(nodes::set_name(services(&state), target, request)),
        NodeBotImport => Box::pin(nodes::bot_import(services(&state), target, request)),
        NodeMcpCatalog => Box::pin(nodes::mcp::catalog(services(&state), target, headers!())),
        NodeUpdateStatus => Box::pin(nodes::update::status(services(&state), target, headers!())),
        NodeUpdateStart => Box::pin(nodes::update::start(services(&state), target, request)),
        DevicesList => Box::pin(api::devices(state, headers!())),
        DeviceRevoke => Box::pin(api::revoke_device(state, target, request)),
        ChatHistory => Box::pin(api::chat_history(state, request)),
        ChatReact => Box::pin(chat::reactions::post(services(&state), request)),
        AcpList | AcpDetail | AcpBody | AcpInstruct | AcpLink | AcpAnswer | AcpDecide | AcpStop => {
            Box::pin(chat::acp::post(services(&state), method, request))
        }
        ChatContext => Box::pin(ai::compact::api::context(State(state.ai_state()), request)),
        ChatCompact => Box::pin(ai::compact::api::compact(State(state.ai_state()), request)),
        ChatContextSettings => {
            Box::pin(ai::compact::api::settings(State(state.ai_state()), request))
        }
        ChatSearch => Box::pin(chat::search::post(services(&state), request)),
        ChatQuotes => Box::pin(chat::quote::post(services(&state), request)),
        ChatRewind => Box::pin(chat::rewind::post(state, request)),
        ChatRewindUndo => Box::pin(chat::rewind::undo(state, request)),
        ChatFork => Box::pin(chat::fork::post(state, request)),
        HiddenChatsGet => Box::pin(chat::hidden::get(services(&state), headers!())),
        HiddenChatsChange => Box::pin(chat::hidden::post(services(&state), request)),
        ImageUpload => Box::pin(images::upload(State(Base::clone(&state)), request)),
        ImageDownload => {
            let place = Ok(Path((meta.target, meta.index as i16)));
            let base = State(Base::clone(&state));
            let cursor = meta.target;
            let bring = async move { people::files::bring(&state, cursor).await };
            Box::pin(images::read(base, place, headers!(), bring))
        }
        ChatTreeGet => Box::pin(chat::tree::get(services(&state), request)),
        ChatTreeChange => Box::pin(chat::tree::organize::post(state, request)),
        TelemetryGet => Box::pin(telemetry::get(state, headers!())),
        TelemetrySet => Box::pin(telemetry::set(state, request)),
        TelemetryReport => Box::pin(telemetry::report(state, request)),
        InboxGet => Box::pin(inbox::get(state, headers!())),
        InboxChange => Box::pin(inbox::post(state, request)),
        AlertPolicyGet => Box::pin(notifications::policy::get(state, headers!())),
        AlertPolicySet => Box::pin(notifications::policy::set(state, request)),
        NotificationsGet => Box::pin(notifications::get(state, headers!())),
        NotificationsSet => Box::pin(notifications::set(state, request)),
        WebNotificationsGet => Box::pin(notifications::get_web(state, client, headers!())),
        WebNotificationsSet => Box::pin(notifications::set_web(state, client, request)),
        NotificationBinding => Box::pin(notifications::live::binding(state, headers!())),
        NotificationPreview => Box::pin(notifications::live::preview(state, request)),
        NotificationTest => Box::pin(notifications::trial::send(state, client, request)),
        AiGet => Box::pin(data::list(State(state.ai_state()), headers!())),
        AiAccountCreate => Box::pin(data::create(State(state.ai_state()), request)),
        AiAccountRename => Box::pin(data::rename(State(state.ai_state()), request)),
        AiSettingsSet => Box::pin(data::settings(State(state.ai_state()), request)),
        AiHelperGet => Box::pin(data::get_helper(State(state.ai_state()), headers!())),
        AiHelperSet => Box::pin(data::set_helper(State(state.ai_state()), request)),
        AiImagesGet => Box::pin(data::images(State(state.ai_state()), headers!())),
        AiImagesSet => Box::pin(data::set_images(State(state.ai_state()), request)),
        AiApprovalsGet => Box::pin(data::approvals(State(state.ai_state()), headers!())),
        AiApprovalsSet => Box::pin(data::set_approvals(State(state.ai_state()), request)),
        AiLearningGet => Box::pin(data::learning(State(state.ai_state()), headers!())),
        AiLearningSet => Box::pin(data::set_learning(State(state.ai_state()), request)),
        AiDreamsGet => Box::pin(data::dreams(State(state.ai_state()), headers!())),
        AiDreamsChange => Box::pin(ai::tools::ideas::handle(State(state.ai_state()), request)),
        AiPermissionsGet => Box::pin(data::permissions(State(state.ai_state()), headers!())),
        AiPermissionsSet => Box::pin(data::set_permissions(State(state.ai_state()), request)),
        AiAskingGet => Box::pin(crate::chat::preferences::get(services(&state), headers!())),
        AiAskingSet => Box::pin(crate::chat::preferences::set(services(&state), request)),
        AiAskingAnswersList => Box::pin(crate::chat::preferences::list(services(&state), request)),
        AiAskingAnswerDelete => {
            Box::pin(crate::chat::preferences::delete(services(&state), request))
        }
        AiAccountRemove => Box::pin(data::remove(State(state.ai_state()), request)),
        AiModels => Box::pin(ai::catalog::handle(State(state.ai_state()), request)),
        AiLogin => Box::pin(ai::login::handle(State(state.ai_state()), request)),
        TurnCancel => Box::pin(chat::cancel(state, request)),
        JobsList => query!(chat::job::api::get, services(&state)),
        JobGet => Box::pin(chat::job::api::get_one(
            services(&state),
            target,
            headers!(),
        )),
        JobStop => Box::pin(chat::job::api::post_stop(services(&state), target, request)),
        UsageGet => query!(usage::api::get),
        SchedulesGet => Box::pin(tools::schedule::get(services(&state), headers!())),
        SchedulesChange => Box::pin(tools::schedule::handle(services(&state), request)),
        Skills => Box::pin(tools::skill::device::handle(services(&state), request)),
        Manage => Box::pin(tools::manage::handle(state, client, request)),
        Documents => Box::pin(documents::handle(services(&state), request)),
        McpGet => Box::pin(mcp::get(services(&state), headers!())),
        McpChange => Box::pin(mcp::post(services(&state), request)),
        McpOauthGet => Box::pin(mcp::oauth::get(services(&state), request)),
        McpOauthChange => Box::pin(mcp::oauth::post(services(&state), request)),
        IntegrationsGet => Box::pin(integrations::api::get(services(&state), request)),
        IntegrationsChange => Box::pin(integrations::api::post(services(&state), request)),
        VaultGet => Box::pin(vault::get(services(&state), request)),
        VaultChange => Box::pin(vault::post(services(&state), request)),
        VaultRequestsGet => Box::pin(tools::secret_input::get(services(&state), headers!())),
        VaultRequestsChange => Box::pin(tools::secret_input::post(services(&state), request)),
        QuestionsGet => Box::pin(tools::asking::get(services(&state), headers!())),
        QuestionAnswer => Box::pin(tools::asking::post(services(&state), request)),
        ChannelsGet => Box::pin(channels::api::get(state, request)),
        ChannelsChange => Box::pin(channels::api::post(state, request)),
        ConnectedApps => Box::pin(connect::manage::handle(state, request)),
        ConnectedAppConsent => Box::pin(connect::oauth::consent(state, client, request)),
        McpOauthNativeComplete => Box::pin(mcp::oauth::native_callback(services(&state), request)),
        BotWaitsList => query!(chat::waits::get, services(&state)),
        BotWaitReply => {
            let (parts, _) = request.into_parts();
            Box::pin(chat::waits::get_reply(
                services(&state),
                target,
                parts.headers,
                parts.uri,
            ))
        }
        AutoOrganizeGet => Box::pin(chat::auto_organize::get(services(&state), headers!())),
        AutoOrganizeSet => Box::pin(chat::auto_organize::post(services(&state), request)),
        ChatArchived => Box::pin(chat::archived::post(services(&state), request)),
        SecurityNotificationsGet => Box::pin(notifications::security::get(state, headers!())),
        SecurityNotificationsSet => Box::pin(notifications::security::post(state, request)),
    }
}

async fn reply(response: Response, method: RpcMethod, is_browser: bool) -> Result<RpcReply, Fault> {
    let (parts, body) = response.into_parts();
    let text_header = |name| -> Result<String, Fault> {
        parts.headers.get(name).map_or(Ok(String::new()), |value| {
            value
                .to_str()
                .map(str::to_owned)
                .map_err(|_| Fault::Unavailable)
        })
    };
    let binary = match method {
        RpcMethod::ImageDownload if parts.status.is_success() => {
            match parts
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
            {
                Some("image/png" | "image/jpeg") => true,
                _ => return Err(Fault::Unavailable),
            }
        }
        RpcMethod::NodeBotImport if parts.status.is_success() => parts
            .headers
            .get(header::CONTENT_TYPE)
            .is_some_and(|value| value == "application/octet-stream"),
        _ => false,
    };
    let bytes = to_bytes(body, MAX_RPC_REPLY_BYTES)
        .await
        .map_err(|_| Fault::Unavailable)?;
    let data = if bytes.is_empty() {
        Vec::new()
    } else if binary {
        bytes.to_vec()
    } else {
        croffle_proto::encode_value(&bytes).map_err(|_| Fault::Unavailable)?
    };
    if data.len() > MAX_RPC_REPLY_BYTES {
        return Err(Fault::Unavailable);
    }
    Ok(RpcReply {
        status: u32::from(parts.status.as_u16()),
        etag: text_header(header::ETAG)?,
        browser: method == RpcMethod::NodesList
            && parts.headers.contains_key(nodes::BROWSER_HEADER),
        mime: if binary {
            text_header(header::CONTENT_TYPE)?
        } else {
            String::new()
        },
        cookie: if is_browser {
            String::new()
        } else {
            text_header(header::SET_COOKIE)?
        },
        size: u32::try_from(data.len()).map_err(|_| Fault::Unavailable)?,
        offset: 0,
        data,
    })
}

#[cfg(test)]
mod tests;
