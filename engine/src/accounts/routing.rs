//! A route selects a candidate workspace, never a principal. Keep the
//! original workspace's unprefixed credentials working; all later workspaces
//! use a random, non-secret eight-byte prefix, unrelated to user IDs.
//! Every channel still verifies the entire credential in the selected scope.

use super::{ROUTE_BYTES, Workspaces as _, directory};
use crate::Fault;
use crate::auth::{self, Contact, Credentials, Kind};
use crate::http::AppState;
use crate::services::{Route, Services};
pub(crate) use crate::services::{authenticate, member};

/// The limiter is engine-wide, including malformed and wrong-kind tokens.
/// Charge it before the first lookup, not again in the destination workspace.
/// Only an unspent signup link can ask for a profile (`Ok(None)`).
pub(crate) async fn pair(
    state: &AppState,
    token: &str,
    kind: Kind,
    profile: Option<(&str, &str)>,
    from: Contact,
    claim_id: Option<&str>,
) -> Result<Option<Credentials>, directory::SignupError> {
    state.auth.admit(from.ip).await?;
    let claim = match claim_id {
        Some(id) if kind == Kind::Device && super::valid_id(id) => {
            Some(auth::digest(id.as_bytes()))
        }
        Some(_) => return Err(Fault::Invalid.into()),
        None => None,
    };
    let hash = auth::decode(token).ok_or(Fault::Unauthorized)?;
    if kind == Kind::Device
        && let Some(invitation) = directory::pending(state.accounts.control(), &hash).await?
    {
        let Some((username, name)) = profile else {
            return Ok(None);
        };
        return directory::join(state, invitation, &hash, username, name, from, claim)
            .await
            .map(Some);
    }
    // A submission from the onboarding form must never redeem an ordinary
    // device or node token, even when the supplied token is otherwise valid.
    if profile.is_some() {
        return Err(Fault::Unauthorized.into());
    }
    let workspace = member(state, token).await?;
    workspace
        .as_ref()
        .unwrap_or(state)
        .auth
        .redeem_admitted(&hash, kind, from, claim)
        .await
        .map(Some)
        .map_err(Into::into)
}

impl Route for AppState {
    fn services(&self) -> &Services {
        self
    }

    async fn by_route(&self, route: &[u8; ROUTE_BYTES]) -> Result<Option<Self>, Fault> {
        // A suspended workspace can still verify a key. Only an actual holder
        // gets Forbidden instead of Unauthorized, so clients keep their keys.
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id FROM croffle.users WHERE route = $1 AND NOT is_primary AND provisioned",
        )
        .bind(route.as_slice())
        .fetch_optional(self.accounts.control())
        .await?;
        match id {
            Some(id) => self.accounts.workspace_for_auth(&id).await.map(Some),
            None => Ok(None),
        }
    }
}
