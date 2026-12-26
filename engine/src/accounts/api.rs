//! The account is selected by the authenticated device, never an input field.
//! A manager sees the directory, not any other workspace's devices or data.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::directory::{self, Action};
use crate::http::{self, AppState};
use crate::images::Picture;
use crate::{Fault, api, guard};

#[derive(Serialize, sqlx::FromRow)]
struct User {
    id: String,
    name: String,
    username: String,
    role: String,
    suspended: bool,
    avatar: String,
    status: String,
}

#[derive(Serialize)]
struct Snapshot<'a> {
    me: &'a User,
    members: &'a [User],
    can_invite: bool,
}

pub(crate) async fn get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match snapshot(&state, &headers).await {
        Ok(response) => response,
        Err(fault) => http::fault(fault),
    }
}

async fn snapshot(state: &AppState, headers: &HeaderMap) -> Result<Response, Fault> {
    api::device(state, headers).await?;
    let me = state.accounts.id().await?;
    let pool = state.accounts.control();
    // Read the validator first: unchanged polls never fetch avatar data. The
    // full read checks the caller's authority again in its own snapshot.
    let versions: Vec<(String, i64)> = sqlx::query_as(
        "SELECT u.id, u.revision FROM croffle.users me JOIN croffle.users u \
         ON u.id = me.id OR me.role IN ('owner', 'admin') \
         WHERE me.id = $1 AND me.provisioned AND NOT me.suspended AND u.provisioned \
         ORDER BY u.id",
    )
    .bind(&me)
    .fetch_all(pool)
    .await?;
    if versions.is_empty() {
        return Err(Fault::Forbidden);
    }
    let mut hash = Sha256::new();
    hash.update(&me);
    for (id, revision) in versions {
        hash.update(id);
        hash.update(revision.to_be_bytes());
    }
    let tag = HeaderValue::from_str(&format!("W/\"{}\"", hex::encode(hash.finalize())))
        .map_err(|_| Fault::Unavailable)?;
    let mut response = if headers.get(header::IF_NONE_MATCH) == Some(&tag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let users: Vec<User> = sqlx::query_as(
            "SELECT u.id, u.name, u.username, u.role, u.suspended, u.avatar, u.status \
             FROM croffle.users me JOIN croffle.users u \
             ON u.id = me.id OR me.role IN ('owner', 'admin') \
             WHERE me.id = $1 AND me.provisioned AND NOT me.suspended AND u.provisioned \
             ORDER BY u.username",
        )
        .bind(&me)
        .fetch_all(pool)
        .await?;
        let me = users
            .iter()
            .find(|user| user.id == me)
            .ok_or(Fault::Forbidden)?;
        let can_invite = matches!(me.role.as_str(), "owner" | "admin");
        api::respond(
            StatusCode::OK,
            &Snapshot {
                me,
                members: if can_invite { &users } else { &[] },
                can_invite,
            },
        )
    };
    response.headers_mut().insert(header::ETAG, tag);
    Ok(response)
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Update {
        username: String,
        name: String,
        status: String,
        avatar: String,
    },
    Invite {
        username: String,
        name: String,
    },
    Pair {},
    Role {
        user: String,
        role: String,
    },
    Transfer {
        user: String,
    },
    Suspend {
        user: String,
        suspended: bool,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum Receipt {
    Token { token: String },
    Done {},
}

pub(crate) async fn post(State(state): State<AppState>, request: Request) -> Response {
    let device = match api::device(&state, request.headers()).await {
        Ok(device) => device,
        Err(fault) => return http::fault(fault),
    };
    let change = match api::read_json_within(request, http::MAX_ACCOUNTS_BYTES).await {
        Ok(change) => change,
        Err(response) => return response,
    };
    match apply(&state, device, change).await {
        Ok(receipt) => api::respond(StatusCode::OK, &receipt),
        Err(fault) => http::fault(fault),
    }
}

async fn apply(state: &AppState, device: i64, change: Change) -> Result<Receipt, Fault> {
    let _pass = state.drain().interactive()?;
    let me = state.accounts.id().await?;
    let (user, action) = match change {
        Change::Update {
            username,
            name,
            status,
            avatar,
        } => {
            let username = directory::username(&username)?;
            let name = display_name(&name)?;
            let status = status.trim();
            if status.len() > 280 || status.chars().any(char::is_control) {
                return Err(Fault::Invalid);
            }
            guard::check(status)?;
            check_avatar(&avatar).await?;
            let mut tx = directory::writer(state, device).await?;
            let updated = sqlx::query(
                "UPDATE croffle.users SET username = $2, name = $3, status = $4, avatar = $5 \
                 WHERE id = $1 AND provisioned AND NOT suspended",
            )
            .bind(&me)
            .bind(username)
            .bind(name)
            .bind(status)
            .bind(avatar)
            .execute(&mut **tx.control())
            .await
            .map_err(|err| match err.as_database_error() {
                Some(error) if error.is_unique_violation() => Fault::Conflict,
                _ => Fault::from(err),
            })?;
            if updated.rows_affected() == 0 {
                return Err(Fault::Forbidden);
            }
            tx.commit().await?;
            return Ok(Receipt::Done {});
        }
        Change::Invite { username, name } => {
            let username = directory::username(&username)?;
            let name = display_name(&name)?;
            let token = directory::invite(state, device, &me, &username, name).await?;
            return Ok(Receipt::Token { token });
        }
        Change::Pair {} => {
            let token = directory::pair(state, device, &me).await?;
            return Ok(Receipt::Token { token });
        }
        Change::Role { user, role } => (user, Action::Role(role)),
        Change::Transfer { user } => (user, Action::Transfer),
        Change::Suspend { user, suspended } => (user, Action::Suspend(suspended)),
    };
    directory::manage(state, device, &me, user, action).await?;
    Ok(Receipt::Done {})
}

fn display_name(input: &str) -> Result<&str, Fault> {
    let name = input.trim();
    if name.is_empty() || name.len() > 80 || name.chars().any(char::is_control) {
        return Err(Fault::Invalid);
    }
    guard::check(name)?;
    Ok(name)
}

async fn check_avatar(avatar: &str) -> Result<(), Fault> {
    if avatar.is_empty() {
        return Ok(());
    }
    if avatar.len() > 96 * 1024 {
        return Err(Fault::Invalid);
    }
    let (mime, encoded) = avatar
        .strip_prefix("data:")
        .and_then(|data| data.split_once(";base64,"))
        .ok_or(Fault::Invalid)?;
    let data = STANDARD.decode(encoded).map_err(|_| Fault::Invalid)?;
    Picture::decode_bounded(mime, data, 256).await?;
    Ok(())
}
