//! One caller's contact list. No remote workspace reads: even a large
//! unchanged poll consults just profile revisions and grant metadata.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;

use crate::http::{self, AppState};
use crate::{Fault, api};

pub(super) async fn load(state: &AppState, headers: &HeaderMap) -> Result<Response, Fault> {
    api::device(state, headers).await?;
    let me = state.accounts.id().await?;
    let mut tx = state.accounts.control().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let tag = validator(&mut tx, &me).await?;
    let mut response = if headers.get(header::IF_NONE_MATCH) == Some(&tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let body: String = sqlx::query_scalar(CONTACTS)
            .bind(&me)
            .fetch_one(&mut *tx)
            .await?;
        http::json(StatusCode::OK, body)
    };
    tx.commit().await?;
    response.headers_mut().insert(header::ETAG, tag);
    Ok(response)
}

// Only a grant's author sees its revision. A friend's rule-only edit must
// not even invalidate the recipient's cache. Include the frozen label in
// case revocation and a new grant for the same bot happened between polls.
async fn validator(db: &mut PgConnection, me: &str) -> Result<HeaderValue, Fault> {
    let stamp: String = sqlx::query_scalar(
        "SELECT COALESCE(json_agg((c.id, c.relation, c.revision, \
            ARRAY(SELECT s.revision FROM croffle.bot_shares s \
                  WHERE s.owner_id = $1 AND s.friend_id = c.id ORDER BY s.bot_id), \
            ARRAY(SELECT json_build_array(s.bot_id, s.bot_name, s.allow_bots) \
                  FROM croffle.bot_shares s WHERE s.owner_id = c.id AND s.friend_id = $1 \
                  ORDER BY s.bot_id)) ORDER BY c.id), '[]')::text \
         FROM croffle.social_contacts c WHERE c.me = $1 \
         HAVING EXISTS (SELECT FROM croffle.users WHERE id = $1 AND provisioned AND NOT suspended)",
    )
    .bind(me)
    .fetch_optional(db)
    .await?
    .ok_or(Fault::Forbidden)?;
    let digest = Sha256::new()
        .chain_update(me)
        .chain_update(stamp)
        .finalize();
    HeaderValue::from_str(&format!("W/\"{}\"", hex::encode(digest))).map_err(|_| Fault::Unavailable)
}

// Project both directions separately. Only the owner's array contains rules;
// an incoming grant publishes exactly the bot's label, ID and permission.
const CONTACTS: &str = "\
    SELECT json_build_object('contacts', COALESCE(json_agg(contact ORDER BY username), '[]'))::text \
    FROM ( \
        SELECT c.id, c.name, c.username, c.status, c.avatar, c.relation, \
            COALESCE((SELECT json_agg(json_build_object( \
                'id', s.bot_id, 'name', s.bot_name, 'allow_bots', s.allow_bots) ORDER BY s.bot_id) \
                FROM croffle.bot_shares s WHERE s.owner_id = c.id AND s.friend_id = $1), '[]') AS bots, \
            COALESCE((SELECT json_agg(json_build_object( \
                'bot_id', s.bot_id, 'allow_bots', s.allow_bots, 'rules', s.rules) ORDER BY s.bot_id) \
                FROM croffle.bot_shares s WHERE s.owner_id = $1 AND s.friend_id = c.id), '[]') AS sharing \
        FROM croffle.social_contacts c WHERE c.me = $1 \
    ) AS contact";
