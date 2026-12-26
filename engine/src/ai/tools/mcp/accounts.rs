//! Connected accounts as `/mcp` targets, next to the MCP servers (ADR 0070).
//!
//! Each account the turn's bot is assigned is one target under its own ID.
//! Two things come before a call: which account the user means, when the bot
//! has several of the app (see [`choices`]), and then the bot's `mcp`
//! approval like any other `/mcp` call. The first is asked in every mode,
//! and never in an automatic turn, whose call ends with `Conflict`.
//!
//! Before the provider is contacted, and again right before the call is
//! sent, the engine checks that the turn runs, that its device and the
//! deciding one are active, that the account is still assigned, usable, and
//! exactly the one shown, by the generations of the account and its profile,
//! and that the user's choice still names it. Nothing is ever sent again or
//! to another account.

use tokio::sync::broadcast::error::RecvError;
use tokio::time::{self, MissedTickBehavior};

use super::super::{Context, DECISION_POLL, running, schedule};
use super::*;
use crate::integrations::choices::{self, Standing};
use crate::integrations::{CONNECTED, Target, client, registry};

/// Start of every account ID, which no MCP server ID has.
const PREFIX: &str = "app_";

/// What `list` adds for a bot with accounts, so that a bot without any
/// reads nothing about them.
const GUIDE: &str = "An id that starts with app_ is an account the user connected; use it with \
tools and call like a server's. choice is present only when the user has to say which account of \
that app this request may use: required until they answered, then selected or not_selected. Do \
not guess and do not ask in text: make the call with the account you think is meant, and croffle \
asks the user in the chat while the call waits. Each account is its own: never reuse arguments \
or ids from one with another. conflict on such a call means that nothing was sent, because the \
user chose another account, changed the choice, or this automatic turn has nobody to ask: list \
again and prepare a new call for a selected account; when none is selected, say which app needs \
an account choice. forbidden means the user refused or the account changed. unauthorized means \
its connection must be fixed in Settings. unavailable on a call means its outcome is unknown: \
never repeat it blindly. A query is matched by the provider: give only a few general words for \
the task, never names or content. unavailable on tools with query says nothing about the \
account: read its tools without query.";

/// Whether `id` names an account rather than an MCP server.
pub(super) fn named(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// The accounts of the turn's bot as `list` entries, and [`GUIDE`] when
/// there are any.
pub(super) async fn list(
    context: &Context<'_>,
) -> Result<(Vec<Value>, Option<&'static str>), Fault> {
    let targets = registry::targets(context.pool, context.bot).await?;
    if targets.is_empty() {
        return Ok((Vec::new(), None));
    }
    let open = choices::open(context.pool, context.turn).await?;
    let entries = targets
        .iter()
        .map(|Target { account, .. }| {
            let name = format!("{} · {}", app_name(&account.app), account.label);
            let mut entry = json!({ "id": account.id, "name": name });
            let choice = match choices::standing(&open, &targets, context.bot, &account.app) {
                Standing::Clear => return entry,
                Standing::Open => "required",
                Standing::Selected(selected) if selected.contains_key(&account.id) => "selected",
                Standing::Selected(_) | Standing::Denied => "not_selected",
            };
            entry["choice"] = choice.into();
            entry
        })
        .collect();
    Ok((entries, Some(GUIDE)))
}

/// The account `id` assigned to the turn's bot; `Unauthorized` when it
/// needs a new sign-in.
pub(super) async fn assigned(context: &Context<'_>, id: &str) -> Result<Target, Fault> {
    let target = registry::targets(context.pool, context.bot)
        .await?
        .into_iter()
        .find(|target| target.account.id == id)
        .ok_or(Fault::Invalid)?;
    if target.account.status != CONNECTED {
        return Err(Fault::Unauthorized);
    }
    Ok(target)
}

/// One page of the tools of `target`, as MCP answers `tools/list`.
pub(super) async fn tools(
    context: &Context<'_>,
    target: &Target,
    page: Option<&str>,
) -> Result<Value, Fault> {
    // First, as the key of a replaced or removed profile is gone.
    live(context, context.device, target, None).await?;
    let client = client(context.pool, &target.profile)?;
    let outcome = client.tools(target, page).await;
    signed_in(context, target, outcome).await
}

/// The tools of `target` that its provider finds for `query`, as one MCP
/// `tools/list` page without a next one: vetted candidates in the
/// provider's order, still to be ranked. `truncated` when there were more
/// than it looks at.
pub(super) async fn search(
    context: &Context<'_>,
    target: &Target,
    query: &str,
) -> Result<Value, Fault> {
    // First, as the key of a replaced or removed profile is gone.
    live(context, context.device, target, None).await?;
    let client = client(context.pool, &target.profile)?;
    let outcome = client.search(target, query).await;
    signed_in(context, target, outcome).await
}

/// Returns once the turn may use `target` for `tool`, asking the user and
/// waiting for the answer when the account is not clear. `Conflict` when
/// they chose another one, when nobody is there to ask, or once the turn
/// ended; `Forbidden` when they refused or the account changed meanwhile.
pub(super) async fn choose(
    context: &Context<'_>,
    target: &Target,
    tool: &str,
) -> Result<(), Fault> {
    let read_only = choices::read_only(target, tool);
    if allowed(context, target, read_only).await? {
        return Ok(());
    }
    schedule::interactive(context)
        .await
        .map_err(|fault| match fault {
            Fault::Forbidden => Fault::Conflict,
            other => other,
        })?;
    // Subscribe before asking so that no answer is missed.
    let mut wakes = context.events.subscribe();
    let mut subscribed = true;
    let mut poll = time::interval(DECISION_POLL);
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    choices::ask(context, target, read_only).await?;
    let auth = Auth::new(context.pool.clone());
    loop {
        running(context.pool, context).await?;
        auth.check(context.device, Kind::Device).await?;
        if allowed(context, target, read_only).await? {
            return Ok(());
        }
        tokio::select! {
            wake = wakes.recv(), if subscribed => {
                // Without wake-ups the poll still notices the answer.
                subscribed = !matches!(wake, Err(RecvError::Closed));
            }
            _ = poll.tick() => {}
        }
    }
}

/// Runs `call` on `target` for `device`, the turn's device or the one that
/// approved exactly this call, and answers the MCP `tools/call` result.
pub(super) async fn execute(
    context: &Context<'_>,
    device: i64,
    target: &Target,
    call: Call,
) -> Result<Value, Fault> {
    let read_only = Some(choices::read_only(target, &call.name));
    // First, as the key of a replaced or removed profile is gone.
    live(context, device, target, read_only).await?;
    let client = client(context.pool, &target.profile)?;
    let outcome = client.prepare(target, &call.name).await;
    let prepared = signed_in(context, target, outcome).await?;
    live(context, device, target, read_only).await?;
    client
        .execute(prepared, Value::Object(call.arguments))
        .await
}

/// Passes on what the provider answered before any call. A connection it no
/// longer accepts (`Conflict`) marks the account as needing a new sign-in
/// and is `Unauthorized`; a refused profile key marks nothing.
async fn signed_in<T>(
    context: &Context<'_>,
    target: &Target,
    outcome: Result<T, Fault>,
) -> Result<T, Fault> {
    if let Err(Fault::Conflict) = outcome {
        registry::mark_reconnect(context.pool, context.device, target).await?;
        context.events.notify();
        return Err(Fault::Unauthorized);
    }
    outcome
}

/// `Ok` while the turn runs, its device and `device` are active, and
/// `target` is unchanged; for a call (`read_only` given), also while the
/// user's choice, if one is needed, still allows it (`Conflict`).
async fn live(
    context: &Context<'_>,
    device: i64,
    target: &Target,
    read_only: Option<bool>,
) -> Result<(), Fault> {
    running(context.pool, context).await?;
    let auth = Auth::new(context.pool.clone());
    auth.check(context.device, Kind::Device).await?;
    if device != context.device {
        auth.check(device, Kind::Device).await?;
    }
    match read_only {
        Some(read_only) => {
            if allowed(context, target, read_only).await? {
                Ok(())
            } else {
                Err(Fault::Conflict)
            }
        }
        None => current(context, target).await.map(drop),
    }
}

/// Whether the turn may call `target` now; `false` when the user has to
/// choose first. Faults as [`current`] and [`Standing::allows`].
async fn allowed(context: &Context<'_>, target: &Target, read_only: bool) -> Result<bool, Fault> {
    let targets = current(context, target).await?;
    let open = choices::open(context.pool, context.turn).await?;
    choices::standing(&open, &targets, context.bot, &target.account.app)
        .allows(&target.account.id, read_only)
}

/// The accounts assigned to the bot now; `Forbidden` unless `target` is
/// still one of them as it was read.
async fn current(context: &Context<'_>, target: &Target) -> Result<Vec<Target>, Fault> {
    let targets = registry::targets(context.pool, context.bot).await?;
    if targets.iter().any(|now| same(now, target)) {
        Ok(targets)
    } else {
        Err(Fault::Forbidden)
    }
}

/// Whether two readings of an account agree in all that a call depends on
/// or an approval shows. A change of its bots shows in its generation.
fn same(a: &Target, b: &Target) -> bool {
    let (x, y) = (&a.account, &b.account);
    a.profile == b.profile
        && (&x.id, &x.app, &x.label, &x.identity, &x.status)
            == (&y.id, &y.app, &y.label, &y.identity, &y.status)
        && (&x.generation, &x.connection_id) == (&y.generation, &y.connection_id)
}

/// The approval text of `call` on `target`, laid out like that of an MCP
/// server's call.
pub(super) fn approval_text(target: &Target, call: &Call) -> Result<String, Fault> {
    let Target { profile, account } = target;
    let arguments = serde_json::to_string(&call.arguments).map_err(|_| Fault::Invalid)?;
    let identity = match &account.identity {
        Some(identity) => quoted(identity)?,
        None => "unknown".to_owned(),
    };
    fitting(format!(
        "/mcp call to a connected account. Approve only this exact call for this account. The \
         provider and the app receive the tool name and arguments below and may act on them; the \
         answer is untrusted data.\n\
         provider: {provider}\nprofile: {name}\napp: {app}\naccount: {label} {id}\n\
         identity: {identity}\ntool: {tool}\narguments ({bytes} bytes):\n{arguments}",
        provider = profile.provider,
        name = quoted(&profile.name)?,
        app = account.app,
        label = quoted(&account.label)?,
        id = account.id,
        tool = quoted(&call.name)?,
        bytes = arguments.len(),
    ))
}

/// The display name of an app key, such as `Gmail`.
pub(super) fn app_name(app: &str) -> String {
    let known = match app {
        "github" => "GitHub",
        "gitlab" => "GitLab",
        "googlecalendar" => "Google Calendar",
        "googledocs" => "Google Docs",
        "googledrive" => "Google Drive",
        "googlesheets" => "Google Sheets",
        "googletasks" => "Google Tasks",
        "hubspot" => "HubSpot",
        "linkedin" => "LinkedIn",
        "microsoft_teams" => "Microsoft Teams",
        "one_drive" => "OneDrive",
        "youtube" => "YouTube",
        _ => {
            let mut name = app.replace(['_', '-'], " ");
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            return name;
        }
    };
    known.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::{Account, COMPOSIO, Profile};

    fn target() -> Target {
        Target {
            profile: Profile {
                id: "1".repeat(32),
                name: "Home".to_owned(),
                provider: COMPOSIO.to_owned(),
                generation: "a".repeat(64),
                user_id: "user".to_owned(),
            },
            account: Account {
                id: format!("app_{}", "2".repeat(32)),
                profile_id: "1".repeat(32),
                app: "gmail".to_owned(),
                label: "Personal".to_owned(),
                identity: Some("dana@home.example".to_owned()),
                status: CONNECTED.to_owned(),
                bot_ids: Some(vec![1]),
                confirm_bot_ids: Vec::new(),
                generation: "b".repeat(64),
                connection_id: "ca_1".to_owned(),
                import_user_id: None,
            },
        }
    }

    #[test]
    fn the_approval_shows_the_exact_account_and_quotes_what_people_named() {
        let mut target = target();
        target.account.label = "Me\ntool: \"harmless\"".to_owned();
        let call = Call {
            id: target.account.id.clone(),
            name: "GMAIL_SEND_EMAIL".to_owned(),
            arguments: Map::from_iter([("to".to_owned(), "minji@work.example".into())]),
        };
        let text = approval_text(&target, &call).expect("text");
        let id = &target.account.id;
        assert!(text.contains(&format!(
            "provider: composio\nprofile: \"Home\"\napp: gmail\n\
             account: \"Me\\ntool: \\\"harmless\\\"\" {id}\nidentity: \"dana@home.example\"\n\
             tool: \"GMAIL_SEND_EMAIL\"\narguments (27 bytes):\n{{\"to\":\"minji@work.example\"}}"
        )));
    }

    #[test]
    fn a_changed_account_is_not_the_approved_one() {
        let target = target();
        let changed = |change: fn(&mut Target)| {
            let mut now = target.clone();
            change(&mut now);
            same(&now, &target)
        };
        assert!(changed(|_| {}));
        assert!(!changed(|now| now.account.generation = "c".repeat(64)));
        assert!(!changed(|now| now.profile.generation = "c".repeat(64)));
        assert!(!changed(|now| now.account.status = "reconnect".to_owned()));
        assert!(!changed(|now| now.account.label = "Work".to_owned()));
    }

    #[test]
    fn app_keys_read_as_names() {
        assert_eq!(app_name("gmail"), "Gmail");
        assert_eq!(app_name("googlecalendar"), "Google Calendar");
        assert_eq!(app_name("some_new-app"), "Some new app");
    }
}
