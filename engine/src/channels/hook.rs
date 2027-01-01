//! Takes the deliveries of `incoming` webhooks ([`super::webhook`]).

use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;

use super::policy::Incoming;
use super::webhook::{MAX_BYTES, canonical, delivery, is_json, signature, verify};
use super::{registry, runtime};
use crate::Fault;
use crate::http::{self, AppState};

/// `POST /hooks/{id}`.
pub(crate) async fn receive(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    if !is_json(&parts.headers) {
        return http::json(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            r#"{"error":"unsupported_media_type"}"#,
        );
    }
    let Ok(body) = axum::body::to_bytes(body, MAX_BYTES).await else {
        return http::json(
            StatusCode::PAYLOAD_TOO_LARGE,
            r#"{"error":"payload_too_large"}"#,
        );
    };
    match deliver(&state, &id, &parts.headers, &body).await {
        Ok(()) => http::json(StatusCode::ACCEPTED, r#"{"status":"accepted"}"#),
        Err(fault) => http::fault(fault),
    }
}

async fn deliver(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), Fault> {
    let signature = signature(headers).ok_or(Fault::Unauthorized)?;
    let member = crate::accounts::routing::member(state, id).await?;
    let state = member.as_ref().unwrap_or(state);
    let hook = match registry::get(&state.pool, id).await {
        Ok(hook) if hook.config.provider == "incoming" => hook,
        Err(Fault::Unavailable) => return Err(Fault::Unavailable),
        _ => return Err(Fault::Unauthorized),
    };
    verify(
        &registry::secrets(&state.pool, &hook)?.token,
        body,
        &signature,
    )?;
    state.auth.active().await?;
    let message = Incoming {
        id: delivery(headers).ok_or(Fault::Invalid)?.to_owned(),
        room: "hook".to_owned(),
        sender: "webhook".to_owned(),
        text: canonical(body)?,
        ..Incoming::default()
    };
    runtime::accept(state, &hook, message).await
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::hmac;
    use axum::Router;
    use axum::http::header::CONTENT_TYPE;
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::channels::registry::{Config, Secrets};
    use crate::channels::webhook::{DELIVERIES, JSON, SIGNATURE};
    use crate::db::PgPool;
    use crate::ingress::IngressPolicy;
    use crate::testing::Database;

    fn secrets(token: &str) -> Secrets {
        Secrets {
            token: token.to_owned(),
            app_token: String::new(),
        }
    }

    /// Serves `app` on loopback; answers its base URL.
    async fn serve(app: Router) -> (String, JoinHandle<std::io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let server = tokio::spawn(crate::server::serve(
            listener,
            app,
            IngressPolicy::default(),
            std::future::pending(),
        ));
        (base, server)
    }

    /// The hook of one connection on a real router and database.
    struct Hook {
        client: reqwest::Client,
        base: String,
        id: String,
        pool: PgPool,
    }

    impl Hook {
        /// The status of delivering `body` as `delivery` to `id`, signed
        /// with `secret`.
        async fn deliver(&self, id: &str, secret: &str, delivery: &str, body: &str) -> u16 {
            let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
            let tag = hex::encode(hmac::sign(&key, body.as_bytes()));
            self.client
                .post(format!("{}/hooks/{id}", self.base))
                .header(CONTENT_TYPE, JSON)
                .header(SIGNATURE, format!("sha256={tag}"))
                .header(DELIVERIES[1], delivery)
                .body(body.to_owned())
                .send()
                .await
                .expect("answer")
                .status()
                .as_u16()
        }

        /// The IDs of the stored deliveries, oldest first.
        async fn stored(&self) -> Vec<String> {
            sqlx::query_scalar(
                "SELECT message_id FROM croffle.channel_inbox \
                 WHERE connection_id = $1 AND room = 'hook' ORDER BY position",
            )
            .bind(&self.id)
            .fetch_all(&self.pool)
            .await
            .expect("stored deliveries")
        }
    }

    #[tokio::test]
    async fn an_event_is_stored_once_and_only_when_signed() {
        const SECRET: &str = "not-a-real-signing-secret-0123456789";
        let database = Database::create().await;
        let pool = database.pool.clone();
        let device = database.pair().await;
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.bots (name, created_by) VALUES ('Bot', $1) RETURNING id",
        )
        .bind(device)
        .fetch_one(&pool)
        .await
        .expect("add a bot");
        let config = Config {
            name: "Builds".to_owned(),
            provider: "incoming".to_owned(),
            owner,
            enabled: true,
            ..Config::default()
        };
        let connection = registry::insert(&pool, device, config.clone(), secrets(SECRET), "")
            .await
            .expect("add a hook");
        let (base, server) = serve(http::router(AppState::new(pool.clone()))).await;
        let hook = Hook {
            client: crate::outbound::client().expect("client"),
            base,
            id: connection.id.clone(),
            pool: pool.clone(),
        };
        let id = hook.id.as_str();

        let (first, second) = (r#"{"run": 1, "ok": true}"#, r#"{"run":2}"#);
        assert_eq!(hook.deliver(id, SECRET, "d-1", first).await, 202);
        // Sent again, replayed under a fresh ID, and a used ID with a new
        // body are answered alike and not stored.
        for (delivery, body) in [("d-1", first), ("d-2", first), ("d-1", second)] {
            assert_eq!(hook.deliver(id, SECRET, delivery, body).await, 202);
        }
        assert_eq!(hook.stored().await, ["d-1"]);

        // An unknown hook answers like a wrong signature.
        let unknown = "0".repeat(32);
        let forged = SECRET.replace("real", "true");
        for (id, secret) in [(id, forged.as_str()), (unknown.as_str(), SECRET)] {
            assert_eq!(hook.deliver(id, secret, "d-3", second).await, 401);
        }
        assert_eq!(hook.deliver(id, SECRET, "d-3", "[1]").await, 400);
        assert_eq!(hook.deliver(id, SECRET, "d 3", second).await, 400);
        // None of that used up the delivery ID or the body.
        assert_eq!(hook.deliver(id, SECRET, "d-3", second).await, 202);
        assert_eq!(hook.stored().await, ["d-1", "d-3"]);

        let paused = Config {
            enabled: false,
            ..config
        };
        registry::save(&pool, device, Some(id), Some(1), paused, None)
            .await
            .expect("disable the hook");
        assert_eq!(hook.deliver(id, SECRET, "d-4", r#"{"run":3}"#).await, 403);
        assert_eq!(hook.stored().await, ["d-1", "d-3"]);

        // The existing router reads the new signing key and configuration
        // on its next delivery; no channel or engine restart is involved.
        const REPLACEMENT: &str = "not-a-real-replacement-secret-0123456789";
        let mut resumed = connection.config.clone();
        resumed.instructions = "Read the updated build settings".into();
        registry::save(
            &pool,
            device,
            Some(id),
            Some(2),
            resumed,
            Some(secrets(REPLACEMENT)),
        )
        .await
        .expect("rotate and resume the hook");
        assert_eq!(hook.deliver(id, SECRET, "d-4", r#"{"run":3}"#).await, 401);
        assert_eq!(
            hook.deliver(id, REPLACEMENT, "d-4", r#"{"run":3}"#).await,
            202
        );
        assert_eq!(hook.deliver(id, REPLACEMENT, "d-5", first).await, 202);
        assert_eq!(hook.stored().await, ["d-1", "d-3", "d-4"]);

        server.abort();
        database.drop().await;
    }
}
