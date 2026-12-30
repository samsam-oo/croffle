//! Resolve saved references, browse metadata or apply a paired device's edit.
//! Credentials and edits never fall back to another host.

use std::sync::LazyLock;
use std::time::Duration;

use croffle_provider::{Browse, Config, Edit, Failure, Listing, Registry, Schema};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use zeroize::Zeroizing;

use super::store::{self, Entry};
use super::{Provider, StoredProvider, covers};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::node_wire::MCP;
use crate::nodes::{Hub, TASK_TIMEOUT};

static ENGINE: LazyLock<Registry> = LazyLock::new(|| Registry::load(false));

#[derive(Serialize)]
pub(super) struct Available {
    node: Option<i64>,
    #[serde(flatten)]
    schema: Schema,
}

/// The workspace binding, never a directory role or a provider supplied by
/// the client, decides which engine readers may receive its credentials.
pub(super) struct Readers<'a> {
    pool: &'a PgPool,
    nodes: &'a Hub,
    primary: bool,
}

enum Target {
    Engine,
    Node { node: i64, conn: u64 },
}

fn matches_schema(provider: &Provider, schema: &Schema) -> bool {
    schema.kind == provider.kind
        && schema.fields.len() == provider.fields.len()
        && schema
            .fields
            .iter()
            .zip(&provider.fields)
            .all(|(a, b)| a.id == b.id && a.label == b.label && a.kind == b.kind)
}

/// What a node may take beyond the reader's own limit.
pub(crate) const LINK: Duration = Duration::from_secs(15);

impl Request<'_> {
    /// How long to wait for a node's answer. Only a list of a whole account
    /// may take longer than any other task.
    pub(crate) fn limit(&self) -> Duration {
        match &self.operation {
            Operation::Live(Live::Browse { browse, .. }) => browse.limit() + LINK,
            _ => TASK_TIMEOUT,
        }
    }
}

/// Names the reason, which says nothing about the account, and no more.
fn failed(kind: &str, reason: &'static str) -> Fault {
    tracing::warn!(kind, reason, "vault lookup failed");
    Fault::Unavailable
}

impl<'a> Readers<'a> {
    pub(super) fn new(pool: &'a PgPool, nodes: &'a Hub) -> Result<Self, Fault> {
        let account = crate::accounts::for_pool(pool).ok_or(Fault::Unavailable)?;
        let primary = account.is_primary();
        match (primary, nodes.member_pool()) {
            (true, None) => {}
            (false, Some(member)) if std::ptr::eq(pool.options(), member.options()) => {}
            _ => return Err(Fault::Forbidden),
        }
        Ok(Self {
            pool,
            nodes,
            primary,
        })
    }

    // A replacement operator reader can have the same kind and schema.
    // Check the current registry even for a previously saved connection.
    pub(super) fn allows_engine(&self, kind: &str) -> bool {
        self.primary || ENGINE.is_managed_login(kind)
    }

    pub(super) fn available(&self) -> Vec<Available> {
        let mut available = Vec::new();
        let mut add = |node, schema: &Schema| {
            // Even metadata supplied by a paired node is untrusted.
            if super::label(&schema.kind).is_ok()
                && schema.fields.iter().all(|field| {
                    crate::guard::check(&field.id).is_ok() && super::label(&field.label).is_ok()
                })
            {
                available.push(Available {
                    node,
                    schema: schema.clone(),
                });
            }
        };
        for schema in ENGINE.schemas() {
            if self.allows_engine(&schema.kind) {
                add(None, schema);
            }
        }
        self.nodes
            .provider_catalog(self.pool, |node, schema| add(Some(node), schema));
        available.sort_unstable_by_key(|item| item.node);
        available
    }

    // Never open credentials, inspect external records or ping an endpoint for
    // the overview. A matching advertisement alone doesn't prove authentication.
    pub(super) fn state(&self, stored: &StoredProvider) -> &'static str {
        if !stored.registered() {
            return "unavailable";
        }
        let provider = &stored.provider;
        let matches = |schema: &Schema| matches_schema(provider, schema);
        match provider.node {
            Some(node) => self
                .nodes
                .provider_state(self.pool, node, &provider.id, matches),
            None if self.allows_engine(&provider.kind) && ENGINE.schemas().any(matches) => {
                self.nodes.provider_outcome(&provider.id, None)
            }
            None => "unavailable",
        }
    }

    fn target(&self, provider: &Provider, config: &Config) -> Option<Target> {
        let matches = |schema: &Schema| matches_schema(provider, schema) && schema.accepts(config);
        match provider.node {
            Some(node) => self
                .nodes
                .provider_connection(self.pool, node, matches)
                .map(|conn| Target::Node { node, conn }),
            None if self.allows_engine(&provider.kind) && ENGINE.schemas().any(matches) => {
                Some(Target::Engine)
            }
            None => None,
        }
    }

    pub(super) fn validate(&self, provider: &Provider, config: &Config) -> Result<(), Fault> {
        self.target(provider, config).ok_or(Fault::Invalid)?;
        Ok(())
    }
}

pub(super) fn validate_reference(provider: &Provider, reference: &str) -> Result<(), Fault> {
    if croffle_provider::valid_reference(&provider.kind, reference) {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

/// Only this module can construct a private provider request. Ordinary tool
/// callers cannot hand arbitrary bytes to the node's secret reader.
#[derive(Serialize)]
pub(crate) struct Request<'a> {
    // Recheck at dequeue, never send a workspace revision to the reader.
    #[serde(skip)]
    pub(crate) revision: &'a str,
    kind: &'a str,
    config: &'a Config,
    #[serde(flatten)]
    operation: Operation<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Operation<'a> {
    Resolve { reference: &'a str },
    Live(Live<'a>),
}

// Only browsing can run on a bot's behalf. Neither the browse grammar nor
// the private wire accepts an edit nested inside a browse request.
#[derive(Clone, Copy, Serialize)]
#[serde(untagged)]
enum Live<'a> {
    Browse {
        browse: &'a Browse,
        #[serde(skip)]
        requesting_bot: Option<i64>,
    },
    Edit {
        edit: &'a Edit,
    },
}

// Pick one existing bot in the intersection of the two grants. On return,
// check only that same bot; a different grant cannot authorize this reply.
pub(super) async fn granted_bot(
    tx: &mut Transaction<'_, Postgres>,
    node: i64,
    bots: Option<&[i64]>,
) -> Result<i64, Fault> {
    sqlx::query_scalar(
        "SELECT b.id FROM croffle.devices d \
         JOIN croffle.node_grants g ON g.node_id = d.id \
         JOIN croffle.bots b ON g.bot_ids IS NULL OR b.id = ANY(g.bot_ids) \
         WHERE d.id = $1 AND d.kind = 'node' AND (g.scopes & $2) <> 0 \
         AND ($3 IS NULL OR b.id = ANY($3)) ORDER BY b.id LIMIT 1 FOR SHARE",
    )
    .bind(node)
    .bind(MCP as i32)
    .bind(bots)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Fault::Forbidden)
}

fn safe(text: &str) -> bool {
    crate::guard::check(text).is_ok()
}

/// Takes what looks like a credential out of `listing`. In a list of vaults,
/// items or logins one of them must not hide the others: a name or username is
/// dropped, or the row if nothing else helps. Any other list is refused as a
/// whole.
fn guarded(mut listing: Listing, browse: &Browse) -> Option<Listing> {
    let untitled = match browse {
        Browse::Vaults => Some("Untitled vault"),
        Browse::Items { .. } => Some("Untitled item"),
        Browse::Logins { .. }
        | Browse::OtherLogins { .. }
        | Browse::AllLogins
        | Browse::Usernames { .. } => Some("Untitled login"),
        Browse::Test | Browse::Fields { .. } => None,
    };
    let before = listing.entries.len();
    listing.entries.retain_mut(|entry| {
        if let Some(untitled) = untitled {
            entry.username.take_if(|name| !safe(name));
            if !safe(&entry.label) {
                untitled.clone_into(&mut entry.label);
            }
        }
        safe(&entry.id)
            && safe(&entry.label)
            && entry.username.as_deref().is_none_or(safe)
            && entry.reference.as_deref().is_none_or(safe)
            && entry.sites.iter().all(|site| safe(site))
    });
    let dropped = listing.entries.len() < before;
    listing.partial |= dropped;
    (untitled.is_some() || !dropped).then_some(listing)
}

fn node_listing(
    raw: String,
    kind: &str,
    config: &Config,
    browse: &Browse,
) -> Result<Listing, Failure> {
    let raw = Zeroizing::new(raw);
    if raw.len() > browse.max_reply() {
        return Err(Failure::TooLarge);
    }
    let listing: Listing = serde_json::from_str(&raw).map_err(|_| Failure::Unreadable)?;
    // Validate against the requested vault and item, not just the wire shape.
    // Check decoded strings too: a node could JSON-escape the credential.
    if !listing.valid_for(kind, browse) || config.values().any(|secret| listing.contains(secret)) {
        return Err(Failure::Unreadable);
    }
    guarded(listing, browse).ok_or(Failure::Unreadable)
}

/// Pin a live connection under the caller's shared Vault lock. A bot may
/// not borrow another bot's node grant, even on a shared connection.
pub(super) async fn connection(
    tx: &mut Transaction<'_, Postgres>,
    id: &str,
    requesting_bot: Option<i64>,
) -> Result<(Entry, Provider), Fault> {
    let row = Entry::get(tx, "provider", id).await?;
    let stored: StoredProvider = row.parse()?;
    if !stored.registered() || !croffle_provider::is_live(&stored.provider.kind) {
        return Err(Fault::Invalid);
    }
    let provider = stored.provider;
    if let Some(bot) = requesting_bot {
        if !covers(provider.bots.as_deref(), bot) {
            return Err(Fault::Forbidden);
        }
        match provider.node {
            Some(node) => granted_bot(tx, node, Some(&[bot])).await.map(drop)?,
            None => store::active_bot(tx, bot).await?,
        }
    }
    Ok((row, provider))
}

pub(super) async fn browse(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    epoch: i64,
    requesting_bot: Option<i64>,
    id: &str,
    browse: &Browse,
) -> Result<Listing, Fault> {
    live(
        pool,
        nodes,
        device,
        epoch,
        id,
        Live::Browse {
            browse,
            requesting_bot,
        },
    )
    .await?
    .ok_or(Fault::Unavailable)
}

pub(super) async fn edit(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    epoch: i64,
    id: &str,
    edit: &Edit,
) -> Result<(), Fault> {
    if !edit.valid() {
        return Err(Fault::Invalid);
    }
    if let Some(title) = &edit.title {
        crate::guard::check(title)?;
    }
    if let Some(website) = &edit.website {
        crate::guard::check(website)?;
    }
    let edited = live(pool, nodes, device, epoch, id, Live::Edit { edit }).await;
    // Even a lost or rejected receipt may follow a change.
    nodes.login_names().outdate(id);
    edited.map(drop)
}

async fn live(
    pool: &PgPool,
    nodes: &Hub,
    device: i64,
    epoch: i64,
    id: &str,
    action: Live<'_>,
) -> Result<Option<Listing>, Fault> {
    let requesting_bot = match action {
        Live::Browse { requesting_bot, .. } => requesting_bot,
        Live::Edit { .. } => None,
    };
    Auth::new(pool.clone()).check(device, Kind::Device).await?;
    let (mut tx, files) = store::reader(pool, device).await?;
    super::require_unlocked(&mut tx, epoch).await?;
    let (row, provider) = connection(&mut tx, id, requesting_bot).await?;
    match action {
        Live::Browse { browse, .. } if !browse.valid_for(&provider.kind) => {
            return Err(Fault::Invalid);
        }
        Live::Edit { .. } if provider.kind != "op" => return Err(Fault::Invalid),
        _ => {}
    }
    let readers = Readers::new(pool, nodes)?;
    let config = row.open(&files)?;
    drop(files);
    let link = match readers
        .target(&provider, &config.0)
        .ok_or(Fault::Unavailable)?
    {
        Target::Engine => None,
        Target::Node { node, conn } => {
            let bot = match requesting_bot {
                Some(bot) => bot,
                None => granted_bot(&mut tx, node, provider.bots.as_deref()).await?,
            };
            Some((node, conn, bot))
        }
    };
    tx.commit().await?;

    let result = if let Some((node, conn, bot)) = link {
        let request = Request {
            revision: id,
            kind: &provider.kind,
            config: &config.0,
            operation: Operation::Live(action),
        };
        nodes
            .provider_value(pool, (device, epoch), bot, node, conn, request)
            .await
            .inspect_err(|fault| {
                // The node's own log has the reason.
                if *fault == Fault::Unavailable {
                    failed(&provider.kind, "no answer from node");
                }
            })
            .and_then(|raw| match action {
                Live::Browse { browse, .. } => node_listing(raw, &provider.kind, &config.0, browse)
                    .map(Some)
                    .map_err(|failure| failed(&provider.kind, failure.reason())),
                Live::Edit { .. } => (Zeroizing::new(raw).as_str() == "edited")
                    .then_some(None)
                    .ok_or(Fault::Unavailable),
            })
    } else {
        match action {
            Live::Browse { browse, .. } => ENGINE
                .browse(&provider.kind, &config.0, browse)
                .await
                .and_then(|listing| guarded(listing, browse).ok_or(Failure::Unreadable))
                .map(Some),
            Live::Edit { edit } => ENGINE
                .edit(&provider.kind, &config.0, edit)
                .await
                .map(|()| None)
                .ok_or(Failure::Exit),
        }
        .map_err(|failure| failed(&provider.kind, failure.reason()))
    };
    drop(config);

    // No lock or connection spans the call. A lost or rejected edit receipt
    // is ambiguous: never retry the write or switch readers.
    recheck(pool, device, epoch, id, link.map(|(n, _, b)| (n, b))).await?;
    if let Some((node, conn, _)) = link
        && nodes.provider_connection(pool, node, |schema| matches_schema(&provider, schema))
            != Some(conn)
    {
        return Err(Fault::Unavailable);
    }
    // One login that can't be read says nothing about the connection.
    let usernames = matches!(
        action,
        Live::Browse {
            browse: Browse::Usernames { .. },
            ..
        }
    );
    if result.is_ok() || (matches!(result, Err(Fault::Unavailable)) && !usernames) {
        nodes.record_provider(id, link.map(|(_, conn, _)| conn), result.is_ok());
    }
    result
}

/// Before releasing a queued request or accepting a reply, pin the same
/// revision (including its grants) and the same selected node grant.
pub(crate) async fn recheck(
    pool: &PgPool,
    device: i64,
    epoch: i64,
    id: &str,
    grant: Option<(i64, i64)>,
) -> Result<(), Fault> {
    Auth::new(pool.clone()).check(device, Kind::Device).await?;
    let mut tx = store::authorized(pool, device).await?;
    super::require_unlocked(&mut tx, epoch).await?;
    Entry::get(&mut tx, "provider", id).await?;
    if let Some((node, bot)) = grant {
        granted_bot(&mut tx, node, Some(&[bot])).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn resolve(
    pool: &PgPool,
    nodes: &Hub,
    (device, epoch): (i64, i64),
    bot: i64,
    provider: &Provider,
    config: &Config,
    reference: &str,
) -> Result<String, Fault> {
    if !covers(provider.bots.as_deref(), bot) {
        return Err(Fault::Forbidden);
    }
    validate_reference(provider, reference)?;
    let readers = Readers::new(pool, nodes)?;
    match readers.target(provider, config).ok_or(Fault::Unavailable)? {
        Target::Engine => {
            let auth = Auth::new(pool.clone());
            auth.check(device, Kind::Device).await?;
            if super::unlocked(pool).await? != epoch {
                return Err(Fault::Forbidden);
            }
            let result = ENGINE.resolve(&provider.kind, config, reference).await;
            nodes.record_provider(&provider.id, None, result.is_some());
            let mut value = Zeroizing::new(result.ok_or(Fault::Unavailable)?);
            auth.check(device, Kind::Device).await?;
            Ok(std::mem::take(&mut *value))
        }
        Target::Node { node, conn } => {
            let request = Request {
                revision: &provider.id,
                kind: &provider.kind,
                config,
                operation: Operation::Resolve { reference },
            };
            let result = nodes
                .provider_value(pool, (device, epoch), bot, node, conn, request)
                .await;
            if matches!(result, Ok(_) | Err(Fault::Unavailable)) {
                nodes.record_provider(&provider.id, Some(conn), result.is_ok());
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_cannot_return_credentials_in_a_login_username() {
        let config = Config::from([("token".into(), "private-fixture".into())]);
        let browse = Browse::Items {
            vault: "a".repeat(26),
        };
        let raw = |label: &str, username: &str| {
            format!(
                r#"{{"entries":[{{"id":"{}","label":"{label}","username":"{username}"}}]}}"#,
                "b".repeat(26)
            )
        };
        for username in [r"prefix-private\u002dfixture", r"login\nname"] {
            assert!(matches!(
                node_listing(raw("Site", username), "op", &config, &browse),
                Err(Failure::Unreadable)
            ));
        }
        // What looks like one is left out and doesn't hide the item.
        let credential = "Bearer abcdef1234567890";
        for (label, username, shown) in [
            ("Site", credential, ("Site", None)),
            (
                "password: hunter2hunter2",
                "alex",
                ("Untitled item", Some("alex")),
            ),
        ] {
            let list = node_listing(raw(label, username), "op", &config, &browse).expect("item");
            let row = &list.entries[0];
            assert_eq!((row.label.as_str(), row.username.as_deref()), shown);
        }
    }

    #[test]
    fn a_vault_named_like_a_credential_does_not_hide_the_others() {
        let config = Config::from([("token".into(), "private-fixture".into())]);
        let (team, odd) = ("a".repeat(26), "b".repeat(26));
        let list = |name: &str| {
            let raw = serde_json::json!({"entries":[
                {"id":team,"label":"Team"},
                {"id":odd,"label":name}
            ]});
            node_listing(raw.to_string(), "op", &config, &Browse::Vaults)
        };
        let shown = list("password: hunter2hunter2").expect("vaults");
        assert!(!shown.partial);
        let names: Vec<_> = shown
            .entries
            .iter()
            .map(|row| (row.id.as_str(), row.label.as_str()))
            .collect();
        assert_eq!(
            names,
            [(team.as_str(), "Team"), (odd.as_str(), "Untitled vault")]
        );
        // The connection's own credential still refuses the list.
        assert!(list("private-fixture").is_err());
    }

    #[test]
    fn a_login_that_looks_like_a_credential_does_not_hide_the_others() {
        let config = Config::from([("token".into(), "private-fixture".into())]);
        let origin = "https://example.com";
        let id = |n: u8| {
            format!(
                "{}/{}/1",
                "a".repeat(26),
                char::from(n).to_string().repeat(26)
            )
        };
        let raw = serde_json::json!({"entries":[
            {"id":id(b'b'),"label":"Site","username":"Bearer abcdef1234567890"},
            {"id":id(b'c'),"label":"password: hunter2hunter2","username":"alex"},
            {"id":id(b'd'),"label":"Other","username":"sam"}
        ]});
        let browse = Browse::Logins {
            origin: origin.into(),
        };
        let list = node_listing(raw.to_string(), "op", &config, &browse).expect("logins");
        assert!(!list.partial);
        let names: Vec<_> = list
            .entries
            .iter()
            .map(|row| (row.label.as_str(), row.username.as_deref()))
            .collect();
        assert_eq!(
            names,
            [
                ("Site", None),
                ("Untitled login", Some("alex")),
                ("Other", Some("sam"))
            ]
        );
        let echoed = raw.to_string().replace("sam", "private-fixture");
        assert!(node_listing(echoed, "op", &config, &browse).is_err());
    }
}
