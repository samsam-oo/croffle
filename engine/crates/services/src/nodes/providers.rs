//! Private provider frames on one authenticated, TLS-protected node link.
//! No provider operation or reply is a command, a tool or an MCP request.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::db::PgPool;
use croffle_provider::Schema;
use zeroize::Zeroizing;

use super::{Expected, Hub, Link, Shared};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::node_wire::{Frame, MAX_VAULT_REQUEST, MCP};
use crate::vault::providers::{Request, recheck};

// Only public authorization data survives in the pending task table.
#[derive(Clone, Copy)]
pub(super) struct Dispatch {
    device: i64,
    epoch: i64,
    bot: i64,
    revision: [u8; 32],
}

// Node and device numbers repeat across accounts. Retain the authenticated
// link's actual workspace pool, not a name or a client-supplied ID.
pub(super) struct Catalog {
    pool: PgPool,
    schemas: Vec<Schema>,
}

impl Link {
    fn provider_catalog(&self, pool: &PgPool) -> Option<&Catalog> {
        self.providers
            .as_ref()
            .filter(|catalog| pool.same_workspace(&catalog.pool))
    }
}

// One bit per recent public revision, scoped to this workspace's Hub. No
// references, values, error text or stable identifiers survive an edit.
#[derive(Default)]
pub(super) struct Outcomes(VecDeque<(String, Option<u64>, bool)>);

impl Outcomes {
    fn get(&self, revision: &str, conn: Option<u64>) -> &'static str {
        match self
            .0
            .iter()
            .find(|(id, link, _)| id == revision && *link == conn)
        {
            Some((_, _, true)) => "ready",
            Some((_, _, false)) => "failed",
            None => "untested",
        }
    }
}

impl Hub {
    pub fn member(pool: &PgPool) -> Self {
        Self {
            shared: Arc::new(Shared {
                member_pool: Some(pool.clone()),
                ..Shared::default()
            }),
            ..Self::default()
        }
    }

    pub(crate) fn member_pool(&self) -> Option<&PgPool> {
        self.shared.member_pool.as_ref()
    }

    pub(super) fn register_providers(
        &self,
        pool: &PgPool,
        node: i64,
        conn: u64,
        https: bool,
        data: &[u8],
    ) -> Result<(), Fault> {
        if !https {
            return Err(Fault::Forbidden);
        }
        let catalog = croffle_provider::parse_catalog(data).ok_or(Fault::Invalid)?;
        let mut table = self.table();
        let link = table
            .links
            .get_mut(&node)
            .filter(|link| {
                link.conn == conn
                    && link.kick.is_some()
                    && link.scopes & MCP != 0
                    && link.providers.is_none()
            })
            .ok_or(Fault::Forbidden)?;
        link.providers = Some(Catalog {
            pool: pool.clone(),
            schemas: catalog,
        });
        Ok(())
    }

    pub(crate) fn record_provider(&self, revision: &str, conn: Option<u64>, ok: bool) {
        let mut table = self.table();
        let outcomes = &mut table.provider_outcomes.0;
        if let Some(index) = outcomes
            .iter()
            .position(|(id, link, _)| id == revision && *link == conn)
            && let Some((id, _, _)) = outcomes.remove(index)
        {
            outcomes.push_back((id, conn, ok));
            return;
        }
        if outcomes.len() == 32 {
            outcomes.pop_front();
        }
        outcomes.push_back((revision.to_owned(), conn, ok));
    }

    pub(crate) fn provider_outcome(&self, revision: &str, conn: Option<u64>) -> &'static str {
        self.table().provider_outcomes.get(revision, conn)
    }

    pub(crate) fn provider_state(
        &self,
        pool: &PgPool,
        node: i64,
        revision: &str,
        matches: impl FnMut(&Schema) -> bool,
    ) -> &'static str {
        let table = self.table();
        let Some(link) = table.links.get(&node).filter(|link| link.kick.is_some()) else {
            return "offline";
        };
        if !link
            .provider_catalog(pool)
            .is_some_and(|catalog| catalog.schemas.iter().any(matches))
        {
            return "unavailable";
        }
        table.provider_outcomes.get(revision, Some(link.conn))
    }

    fn provider_pending(&self, id: u64, node: i64, conn: u64) -> Option<Dispatch> {
        let table = self.table();
        let task = table.tasks.get(&id)?;
        let Expected::Vault(dispatch) = task.expected else {
            return None;
        };
        let link = table.links.get(&node)?;
        (task.node == node
            && task.conn == conn
            && link.conn == conn
            && link.kick.is_some()
            && link.providers.is_some())
        .then_some(dispatch)
    }

    /// Waiting behind unrelated traffic can outlive a grant, device or
    /// request. Check the database at dequeue, then check cancellation and
    /// the exact link again after the awaits, before handing bytes to TLS.
    pub(super) async fn provider_ready(
        &self,
        pool: &PgPool,
        id: u64,
        node: i64,
        conn: u64,
    ) -> bool {
        let Some(dispatch) = self.provider_pending(id, node, conn) else {
            return false;
        };
        let revision = str::from_utf8(&dispatch.revision).expect("copied from a revision string");
        if recheck(
            pool,
            dispatch.device,
            dispatch.epoch,
            revision,
            Some((node, dispatch.bot)),
        )
        .await
        .is_err()
        {
            self.table().tasks.remove(&id);
            return false;
        }
        self.provider_pending(id, node, conn).is_some()
    }

    pub(crate) fn provider_catalog(&self, pool: &PgPool, mut visit: impl FnMut(i64, &Schema)) {
        let table = self.table();
        for (&node, link) in &table.links {
            if let Some(catalog) = link.provider_catalog(pool)
                && link.kick.is_some()
            {
                for schema in &catalog.schemas {
                    visit(node, schema);
                }
            }
        }
    }

    /// Pin the *same* link that offered the configured schema. Reconnection
    /// must not allow a different process to receive an in-flight credential.
    pub(crate) fn provider_connection(
        &self,
        pool: &PgPool,
        node: i64,
        accepts: impl FnMut(&Schema) -> bool,
    ) -> Option<u64> {
        let table = self.table();
        let link = table.links.get(&node)?;
        (link.kick.is_some() && link.provider_catalog(pool)?.schemas.iter().any(accepts))
            .then_some(link.conn)
    }

    fn provider_link(&self, pool: &PgPool, node: i64, conn: u64) -> bool {
        self.table().links.get(&node).is_some_and(|link| {
            link.conn == conn && link.kick.is_some() && link.provider_catalog(pool).is_some()
        })
    }

    pub(crate) async fn provider_value(
        &self,
        pool: &PgPool,
        (device, epoch): (i64, i64),
        bot: i64,
        node: i64,
        conn: u64,
        request: Request<'_>,
    ) -> Result<String, Fault> {
        if !self.provider_link(pool, node, conn) {
            return Err(Fault::Unavailable);
        }
        let auth = Auth::new(pool.clone());
        auth.check(device, Kind::Device).await?;
        self.allowed_for(pool, node, MCP, bot).await?;
        let dispatch = Dispatch {
            device,
            epoch,
            bot,
            revision: request
                .revision
                .as_bytes()
                .try_into()
                .map_err(|_| Fault::Invalid)?,
        };
        let limit = request.limit();
        let mut data = Zeroizing::new(serde_json::to_vec(&request).map_err(|_| Fault::Invalid)?);
        if data.len() > MAX_VAULT_REQUEST {
            return Err(Fault::Invalid);
        }
        let frame = Frame {
            id: self.next_id(),
            kind: "vault".to_owned(),
            data: std::mem::take(&mut *data),
            ..Frame::default()
        };
        let (sent, _) = self
            .queue(node, Some(conn), MCP, Expected::Vault(dispatch), frame)
            .await?;
        let mut data = Zeroizing::new(sent.answer(limit).await?.data);
        if data.is_empty() || data.contains(&0) {
            return Err(Fault::Unavailable);
        }
        auth.check(device, Kind::Device).await?;
        self.allowed_for(pool, node, MCP, bot).await?;
        if !self.provider_link(pool, node, conn) {
            return Err(Fault::Unavailable);
        }
        String::from_utf8(std::mem::take(&mut *data)).map_err(|_| Fault::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    const CATALOG: &[u8] = br#"[{"kind":"demo","fields":[]}]"#;

    fn workspace() -> PgPool {
        PgPool::connect_lazy("postgres://localhost/workspace").expect("lazy workspace")
    }

    #[tokio::test]
    async fn discovery_needs_opt_in_on_this_workspace_and_link_only() {
        let backing = workspace();
        let pool = backing.workspace(&"a".repeat(32));
        let hub = Hub::member(&pool);
        let (tx, _rx) = mpsc::channel(1);
        let pending = hub.attach(1, 0, 0, tx.clone());
        assert_eq!(
            hub.register_providers(&pool, 1, pending.conn, true, CATALOG),
            Err(Fault::Forbidden)
        );
        let link = hub.attach(1, MCP, MCP, tx.clone());
        assert_eq!(
            hub.register_providers(&pool, 1, link.conn, false, CATALOG),
            Err(Fault::Forbidden)
        );
        assert_eq!(hub.provider_connection(&pool, 1, |_| true), None);
        hub.register_providers(&pool, 1, link.conn, true, CATALOG)
            .expect("announced");
        assert!(hub.provider_link(&pool.clone(), 1, link.conn));
        let other = backing.workspace(&"b".repeat(32));
        let other_hub = Hub::member(&other);
        let other_link = other_hub.attach(1, MCP, MCP, tx.clone());
        other_hub
            .register_providers(&other, 1, other_link.conn, true, CATALOG)
            .expect("other workspace announced the same node number");
        assert!(other_hub.provider_link(&other.clone(), 1, other_link.conn));
        assert!(!hub.provider_link(&other, 1, link.conn));
        assert_eq!(hub.provider_connection(&other, 1, |_| true), None);
        hub.provider_catalog(&other, |_, _| panic!("foreign advertisement"));
        assert!(!other_hub.provider_link(&pool, 1, other_link.conn));
        assert_eq!(other_hub.provider_connection(&pool, 1, |_| true), None);
        assert!(!hub.provider_link(&workspace(), 1, link.conn));
        assert_eq!(
            hub.provider_connection(&pool, 1, |s| s.kind == "demo"),
            Some(link.conn)
        );
        assert_eq!(
            hub.register_providers(&pool, 1, link.conn, true, CATALOG),
            Err(Fault::Forbidden)
        );
        let _next = hub.attach(1, MCP, MCP, tx);
        assert_eq!(hub.provider_connection(&pool, 1, |_| true), None);
    }

    #[tokio::test]
    async fn status_does_not_probe_or_reuse_a_different_workspace_revision_or_link() {
        let pool = workspace();
        let hub = Hub::member(&pool);
        let (tx, mut rx) = mpsc::channel(1);
        let status = || hub.provider_state(&pool, 1, "revision", |schema| schema.kind == "demo");
        assert_eq!(status(), "offline");
        let link = hub.attach(1, MCP, MCP, tx.clone());
        assert_eq!(status(), "unavailable");
        hub.register_providers(&pool, 1, link.conn, true, CATALOG)
            .expect("catalog");
        assert_eq!(status(), "untested");
        hub.record_provider("revision", Some(link.conn), false);
        assert_eq!(status(), "failed");
        hub.record_provider("revision", Some(link.conn), true);
        assert_eq!(status(), "ready");
        assert_eq!(
            hub.provider_state(&workspace(), 1, "revision", |_| true),
            "unavailable"
        );
        assert_eq!(
            hub.provider_state(&pool, 1, "revision", |_| false),
            "unavailable"
        );
        assert_eq!(hub.provider_state(&pool, 1, "edited", |_| true), "untested");
        let replacement = hub.attach(1, MCP, MCP, tx);
        hub.register_providers(&pool, 1, replacement.conn, true, CATALOG)
            .expect("reconnected");
        assert_eq!(status(), "untested");
        hub.record_provider("revision", Some(replacement.conn), true);
        // A late failure from the previous link cannot replace the new result.
        hub.record_provider("revision", Some(link.conn), false);
        assert_eq!(status(), "ready");
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_secret_cannot_answer_a_tool_or_a_tool_answer_a_secret() {
        let hub = Hub::default();
        let (tx, mut rx) = mpsc::channel(2);
        let link = hub.attach(1, MCP, MCP, tx);
        hub.register_providers(&workspace(), 1, link.conn, true, CATALOG)
            .expect("announced");
        let (_tool, _) = hub.send(1, MCP, "tools/list", None).await.expect("tool");
        let tool = rx.recv().await.expect("request");
        assert!(hub.provider_pending(tool.id, 1, link.conn).is_none());
        let reply = Frame {
            kind: "vault_result".into(),
            id: tool.id,
            data: b"private".to_vec(),
            ..Frame::default()
        };
        assert!(matches!(
            hub.inbound(1, link.conn, reply).await,
            Err(Fault::Invalid)
        ));
        let frame = Frame {
            id: hub.next_id(),
            kind: "vault".into(),
            data: b"{}".to_vec(),
            ..Frame::default()
        };
        let expected = Expected::Vault(Dispatch {
            device: 2,
            epoch: 7,
            bot: 3,
            revision: [b'a'; 32],
        });
        for (session, kind) in [(Some(link.conn), Expected::Tool), (None, expected)] {
            assert!(matches!(
                hub.queue(1, session, MCP, kind, frame.clone()).await,
                Err(Fault::Forbidden)
            ));
        }
        assert!(rx.try_recv().is_err());
        let (secret, _) = hub
            .queue(1, Some(link.conn), MCP, expected, frame)
            .await
            .expect("vault");
        let request = rx.recv().await.expect("request");
        let pending = hub
            .provider_pending(request.id, 1, link.conn)
            .expect("pinned request");
        assert_eq!((pending.device, pending.epoch, pending.bot), (2, 7, 3));
        assert_eq!(pending.revision, [b'a'; 32]);
        assert!(hub.provider_pending(request.id, 1, link.conn + 1).is_none());
        let reply = Frame {
            kind: "result".into(),
            id: request.id,
            text: "{}".into(),
            ..Frame::default()
        };
        assert!(matches!(
            hub.inbound(1, link.conn, reply).await,
            Err(Fault::Invalid)
        ));
        drop(secret);
        assert!(hub.provider_pending(request.id, 1, link.conn).is_none());
    }
}
