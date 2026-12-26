//! A route selects a candidate workspace, never a principal. Keep the
//! original database's unprefixed credentials working; all later workspaces
//! use a random, non-secret eight-byte prefix, unrelated to user IDs.
//! Every channel still verifies the entire credential in the selected DB.

use axum::http::HeaderMap;

use crate::Fault;
use crate::api;
use crate::auth::{Contact, Credentials, Kind};
use crate::http::AppState;

pub(crate) const ROUTE_BYTES: usize = 8;

/// Only device-authenticated endpoints use the HTTP bearer. In particular,
/// a WebSocket's upgrade headers cannot choose the workspace for its frames.
pub(crate) async fn select(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<AppState>, Fault> {
    match api::bearer(headers) {
        Ok(key) => member(state, key).await,
        Err(_) => Ok(None), // The endpoint handles malformed/missing credentials.
    }
}

/// The limiter is engine-wide, including malformed and wrong-kind tokens.
/// Charge it before the first lookup, not again in the destination DB.
pub(crate) async fn pair(
    state: &AppState,
    token: &str,
    kind: Kind,
    from: Contact,
) -> Result<Credentials, Fault> {
    state.auth.admit(from.ip).await?;
    let workspace = member(state, token).await?;
    workspace
        .as_ref()
        .unwrap_or(state)
        .auth
        .redeem_admitted(token, kind, from)
        .await
}

/// Select and verify from the first auth frame before accessing the hub,
/// event log, bot roster, session, node grant or any other workspace data.
pub(crate) async fn authenticate(
    state: &mut AppState,
    key: &str,
    kind: Kind,
) -> Result<i64, Fault> {
    if let Some(workspace) = member(state, key).await? {
        *state = workspace;
    }
    let principal = state.auth.verify(key).await?;
    if principal.kind != kind {
        return Err(Fault::Forbidden);
    }
    Ok(principal.id)
}

/// Hex credentials and public webhook IDs carry the same prefix. Do not
/// accept an account ID or a database name in lieu of a credential.
pub(crate) async fn member(state: &AppState, text: &str) -> Result<Option<AppState>, Fault> {
    let mut route = [0; ROUTE_BYTES];
    let Some(prefix) = text.get(..2 * ROUTE_BYTES) else {
        return Ok(None);
    };
    if hex::decode_to_slice(prefix, &mut route).is_err() {
        return Ok(None);
    }
    by_route(state, &route).await
}

pub(crate) async fn by_route(
    state: &AppState,
    route: &[u8; ROUTE_BYTES],
) -> Result<Option<AppState>, Fault> {
    // A suspended workspace can still verify a key. Only an actual holder
    // gets Forbidden instead of Unauthorized, so clients keep their keys.
    let id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM croffle.users WHERE route = $1 AND NOT is_primary AND provisioned",
    )
    .bind(route.as_slice())
    .fetch_optional(state.accounts.control())
    .await?;
    match id {
        Some(id) => state.accounts.workspace_for_auth(&id).await.map(Some),
        None => Ok(None),
    }
}
