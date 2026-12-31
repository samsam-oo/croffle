//! What the operations on MCP servers, vaults, nodes and integrations of one
//! workspace work with, and how a credential selects its workspace.

use std::ops::Deref;

use crate::Fault;
use crate::accounts::ROUTE_BYTES;
use crate::auth::Kind;
use crate::integrations::api::Flows as Integrations;
use crate::mcp::oauth::Flows;
use crate::nodes::Hub;
use crate::state::Base;

/// [`Base`] with the services of the workspace. Cheap to clone.
#[derive(Clone)]
pub struct Services {
    pub(crate) base: Base,
    pub(crate) nodes: Hub,
    /// In-progress MCP OAuth flows, held in memory only.
    pub(crate) oauth: Flows,
    /// In-progress integration sign-ins, held in memory only.
    pub(crate) integrations: Integrations,
}

impl Services {
    pub(crate) fn new(base: Base, nodes: Hub) -> Self {
        Self {
            base,
            nodes,
            oauth: Flows::default(),
            integrations: Integrations::default(),
        }
    }
}

impl Deref for Services {
    type Target = Base;

    fn deref(&self) -> &Base {
        &self.base
    }
}

/// The state of a request whose workspace is known only once its credential
/// is read.
pub(crate) trait Route: Clone + Send + Sync + 'static {
    fn services(&self) -> &Services;

    /// The other workspace `route` names; `None` stays in this one.
    fn by_route(
        &self,
        route: &[u8; ROUTE_BYTES],
    ) -> impl Future<Output = Result<Option<Self>, Fault>> + Send;
}

/// Hex credentials and public webhook IDs carry the same prefix. Do not
/// accept an account ID or a database name in lieu of a credential.
pub(crate) async fn member<S: Route>(state: &S, text: &str) -> Result<Option<S>, Fault> {
    let mut route = [0; ROUTE_BYTES];
    let Some(prefix) = text.get(..2 * ROUTE_BYTES) else {
        return Ok(None);
    };
    if hex::decode_to_slice(prefix, &mut route).is_err() {
        return Ok(None);
    }
    state.by_route(&route).await
}

/// Select and verify from the first auth frame before accessing the hub,
/// event log, bot roster, session, node grant or any other workspace data.
pub(crate) async fn authenticate<S: Route>(
    state: &mut S,
    key: &str,
    kind: Kind,
) -> Result<i64, Fault> {
    if let Some(workspace) = member(state, key).await? {
        *state = workspace;
    }
    let principal = state.services().auth.verify(key).await?;
    if principal.kind != kind {
        return Err(Fault::Forbidden);
    }
    Ok(principal.id)
}
