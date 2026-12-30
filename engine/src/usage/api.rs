//! `GET /api/usage`: a [`Report`](super::Report) for the query's `zone`,
//! `from`, `to`, and `by` (see [`Query::new`]).

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse as _, Response};
use sha2::{Digest as _, Sha256};
use url::form_urlencoded;

use super::{Query, prices};
use crate::http::{self, AppState};
use crate::{Fault, api};

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap, uri: Uri) -> Response {
    match answer(&state, &headers, uri.query().unwrap_or_default()).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

async fn answer(state: &AppState, headers: &HeaderMap, query: &str) -> Result<Response, Fault> {
    api::device(state, headers).await?;
    let asked = parse(query)?;
    // Before the report: a run stored in between then changes the next tag.
    let stamp = super::stamp(&state.pool).await?;
    let digest = Sha256::new()
        .chain_update(state.accounts.id().await?)
        .chain_update(stamp.newest.to_be_bytes())
        .chain_update(stamp.recent.to_be_bytes())
        .chain_update(stamp.bots)
        .chain_update(prices::AS_OF)
        .chain_update(query)
        .finalize();
    let tag = HeaderValue::from_str(&format!("W/\"{}\"", hex::encode(digest)))
        .map_err(|_| Fault::Unavailable)?;
    let mut response = if headers.get(header::IF_NONE_MATCH) == Some(&tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        api::respond(StatusCode::OK, &super::report(&state.pool, &asked).await?)
    };
    response.headers_mut().insert(header::ETAG, tag);
    Ok(response)
}

/// Refuses a field that is unknown or repeated.
fn parse(query: &str) -> Result<Query, Fault> {
    let (mut zone, mut from, mut to, mut by) = (None, None, None, None);
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        let field = match &*name {
            "zone" => &mut zone,
            "from" => &mut from,
            "to" => &mut to,
            "by" => &mut by,
            _ => return Err(Fault::Invalid),
        };
        if field.replace(value).is_some() {
            return Err(Fault::Invalid);
        }
    }
    Query::new(
        &zone.ok_or(Fault::Invalid)?,
        from.as_deref(),
        to.as_deref(),
        by.as_deref(),
    )
}
