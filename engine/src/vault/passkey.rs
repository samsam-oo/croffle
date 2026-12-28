//! A passkey approves one submission, grant or Vault control *to croffle*.
//! The destination is bound to the challenge, never used as the relying party.
//! Each workspace has its own registration and short-lived ceremony state.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Extension;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{PgExecutor, Postgres, Transaction};
use url::Url;
use webauthn_rs::prelude::{
    Passkey, PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Uuid, Webauthn, WebauthnBuilder,
};

use crate::Fault;
use crate::ai::tools::{schedule, secret_input};
use crate::api::{device, read_json_within, respond};
use crate::http::{self, AppState};
use crate::ingress::ClientAddr;
use crate::settings::present;

use super::{Item, Provider, control::Action};

pub(crate) const MAX_BYTES: usize = 64 * 1024;
const LIFETIME: Duration = Duration::from_secs(180);
const MAX_PENDING: usize = 64;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Status {},
    BeginRegistration {},
    Register {
        token: Uuid,
        credential: RegisterPublicKeyCredential,
    },
    BeginRemoval {},
    Remove {
        passkey: Assertion,
    },
    Approve {
        id: String,
        origin: String,
        #[serde(default, deserialize_with = "present")]
        item_id: Option<String>,
        #[serde(default)]
        save: bool,
        #[serde(default)]
        once: bool,
    },
    ApproveControl {
        action: Action,
        epoch: i64,
    },
    ApproveGrant {
        epoch: i64,
        #[serde(default, deserialize_with = "present")]
        item: Option<Box<Item>>,
        #[serde(default, deserialize_with = "present")]
        provider: Option<Box<Provider>>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Assertion {
    token: Uuid,
    credential: PublicKeyCredential,
}

#[derive(Serialize)]
struct Prompt<T> {
    token: Uuid,
    options: T,
}

#[derive(Serialize, Deserialize)]
struct Enrollment {
    rp: Url,
    user: Uuid,
    key: Passkey,
}

struct Record {
    revision: i64,
    enrolled: Option<Enrollment>,
    locked: bool,
    epoch: i64,
}

impl Record {
    async fn load(db: impl PgExecutor<'_>, lock: bool) -> Result<Self, Fault> {
        let query = if lock {
            "SELECT revision, credential, locked, epoch FROM croffle.vault_passkey p \
             JOIN croffle.vault_control USING (singleton) WHERE singleton FOR UPDATE OF p"
        } else {
            "SELECT revision, credential, locked, epoch FROM croffle.vault_passkey \
             JOIN croffle.vault_control USING (singleton) WHERE singleton"
        };
        let (revision, enrolled, locked, epoch): (i64, Option<Json<Enrollment>>, bool, i64) =
            sqlx::query_as(query).fetch_one(db).await?;
        Ok(Self {
            revision,
            enrolled: enrolled.map(|Json(key)| key),
            locked,
            epoch,
        })
    }

    // A registration, removal or counter change invalidates every ceremony
    // based on the old key state, even across concurrent engine requests.
    async fn save(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        let result = sqlx::query(
            "UPDATE croffle.vault_passkey SET revision = revision + 1, credential = $1 \
             WHERE singleton AND revision = $2",
        )
        .bind(self.enrolled.as_ref().map(Json))
        .bind(self.revision)
        .execute(&mut **tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Fault::Conflict);
        }
        Ok(())
    }

    async fn change(&self, state: &AppState, device: i64) -> Result<Response, Fault> {
        let mut tx = state.pool.begin().await?;
        schedule::lock_devices(&mut tx, &[device]).await?;
        super::require_unlocked(&mut tx, self.epoch).await?;
        self.save(&mut tx).await?;
        tx.commit().await?;
        Ok(self.status())
    }

    fn status(&self) -> Response {
        respond(
            StatusCode::OK,
            &serde_json::json!({
                "origin": self.enrolled.as_ref().map(|key| key.rp.origin().ascii_serialization()),
                "locked": self.locked,
                "epoch": self.epoch,
            }),
        )
    }
}

/// Hash only typed public metadata. Never accept a client-supplied digest,
/// nor ask the client to send values or external references for a prompt.
pub(crate) fn digest(metadata: impl Serialize) -> Result<[u8; 32], Fault> {
    let bytes = serde_json::to_vec(&metadata).map_err(|_| Fault::Invalid)?;
    Ok(Sha256::digest(bytes).into())
}

#[derive(Serialize)]
pub(super) enum Grant<'a> {
    Item(&'a Item),
    Provider(&'a Provider),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Remove,
    Control(Action),
    Submit([u8; 32]),
    Grant([u8; 32]),
}

enum Ceremony {
    Register {
        user: Uuid,
        state: PasskeyRegistration,
    },
    Authenticate {
        purpose: Purpose,
        state: PasskeyAuthentication,
    },
}

struct Challenge {
    issued: Instant,
    device: i64,
    rp: Url,
    revision: i64,
    ceremony: Ceremony,
}

#[derive(Clone, Default)]
pub(crate) struct Challenges(Arc<Mutex<HashMap<Uuid, Challenge>>>);

impl Challenges {
    fn issue(
        &self,
        device: i64,
        rp: Url,
        revision: i64,
        ceremony: Ceremony,
    ) -> Result<Uuid, Fault> {
        let mut challenges = self.0.lock().map_err(|_| Fault::Unavailable)?;
        challenges.retain(|_, pending| {
            pending.revision >= revision && pending.issued.elapsed() < LIFETIME
        });
        if challenges.len() >= MAX_PENDING {
            return Err(Fault::Limited);
        }
        let token = Uuid::new_v4();
        challenges.insert(
            token,
            Challenge {
                issued: Instant::now(),
                device,
                rp,
                revision,
                ceremony,
            },
        );
        Ok(token)
    }

    // Consume before doing cryptographic verification. A failed attempt is
    // final for that challenge, but never closes the underlying request.
    fn take(&self, token: Uuid, device: i64, rp: &Url, revision: i64) -> Result<Ceremony, Fault> {
        let pending = self
            .0
            .lock()
            .map_err(|_| Fault::Unavailable)?
            .remove(&token)
            .ok_or(Fault::Forbidden)?;
        if pending.device != device
            || pending.rp != *rp
            || pending.revision != revision
            || pending.issued.elapsed() >= LIFETIME
        {
            return Err(Fault::Forbidden);
        }
        Ok(pending.ceremony)
    }
}

// The common guard already checks that Origin, when present, is canonical
// and matches the request authority and proxy-verified scheme. Require it
// here, and pin this exact scheme, DNS host and port at registration.
pub(crate) fn browser_origin(headers: &HeaderMap, client: &ClientAddr) -> Option<Url> {
    if !client.https() && !client.ip().is_loopback() {
        return None;
    }
    let origin = http::own_origin(headers, client)?;
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let claimed = origins.next()?.to_str().ok()?;
    (origins.next().is_none()
        && !origin.domain()?.ends_with('.')
        && claimed == origin.origin().ascii_serialization())
    .then_some(origin)
}

fn relying_party(rp: &Url) -> Result<Webauthn, Fault> {
    WebauthnBuilder::new(rp.domain().ok_or(Fault::Forbidden)?, rp)
        .map_err(|_| Fault::Forbidden)?
        .rp_name("croffle")
        .timeout(LIFETIME)
        .build()
        .map_err(|_| Fault::Unavailable)
}

// In particular, don't accept assertions made inside a cross-origin frame.
// The library also verifies the challenge, ceremony type, RP ID hash, origin,
// user presence and verification flags, signature and signature counter.
fn check_client(rp: &Url, kind: &str, id: &str, raw: &[u8], data: &[u8]) -> Result<(), Fault> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ClientData {
        origin: String,
        #[serde(default)]
        cross_origin: bool,
        top_origin: Option<Url>,
    }
    let client: ClientData = serde_json::from_slice(data).map_err(|_| Fault::Forbidden)?;
    if kind != "public-key"
        || raw.is_empty()
        || raw.len() > 1023
        || id != URL_SAFE_NO_PAD.encode(raw)
        || (client.origin != rp.as_str() && client.origin != rp.origin().ascii_serialization())
        || client.cross_origin
        || client.top_origin.is_some()
    {
        return Err(Fault::Forbidden);
    }
    Ok(())
}

fn register(
    rp: &Url,
    ceremony: Ceremony,
    credential: &RegisterPublicKeyCredential,
) -> Result<Enrollment, Fault> {
    let Ceremony::Register { user, state } = ceremony else {
        return Err(Fault::Forbidden);
    };
    check_client(
        rp,
        &credential.type_,
        &credential.id,
        &credential.raw_id,
        &credential.response.client_data_json,
    )?;
    let key = relying_party(rp)?
        .finish_passkey_registration(credential, &state)
        .map_err(|_| Fault::Forbidden)?;
    if key.cred_id() != &credential.raw_id {
        return Err(Fault::Forbidden);
    }
    Ok(Enrollment {
        rp: rp.clone(),
        user,
        key,
    })
}

impl Enrollment {
    fn authenticate(
        &mut self,
        ceremony: Ceremony,
        target: Purpose,
        credential: &PublicKeyCredential,
    ) -> Result<bool, Fault> {
        let Ceremony::Authenticate { purpose, state } = ceremony else {
            return Err(Fault::Forbidden);
        };
        if purpose != target {
            return Err(Fault::Forbidden);
        }
        check_client(
            &self.rp,
            &credential.type_,
            &credential.id,
            &credential.raw_id,
            &credential.response.client_data_json,
        )?;
        if credential
            .get_user_unique_id()
            .is_some_and(|user| user != self.user.as_bytes())
        {
            return Err(Fault::Forbidden);
        }
        let result = relying_party(&self.rp)?
            .finish_passkey_authentication(credential, &state)
            .map_err(|_| Fault::Forbidden)?;
        if !result.user_verified() {
            return Err(Fault::Forbidden);
        }
        self.key.update_credential(&result).ok_or(Fault::Forbidden)
    }
}

/// An approval cannot survive a change of enrollment during a provider read.
pub(crate) struct Approval(i64);

impl Approval {
    pub(crate) async fn recheck(&self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
        sqlx::query_scalar::<_, i32>(
            "SELECT 1 FROM croffle.vault_passkey WHERE singleton AND revision = $1 FOR SHARE",
        )
        .bind(self.0)
        .fetch_optional(&mut **tx)
        .await?
        .map(drop)
        .ok_or(Fault::Conflict)
    }
}

/// Invalidate all ceremonies (including in-flight registration and removal)
/// atomically with each epoch change, even for counterless authenticators.
pub(super) async fn invalidate(tx: &mut Transaction<'_, Postgres>) -> Result<(), Fault> {
    sqlx::query_scalar::<_, i64>(
        "UPDATE croffle.vault_passkey SET revision = revision + 1 WHERE singleton RETURNING revision",
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn verify_control(
    challenges: &Challenges,
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    rp: Option<Url>,
    action: Action,
    passkey: Option<Assertion>,
) -> Result<(), Fault> {
    authorize(
        challenges,
        tx,
        device,
        rp,
        Purpose::Control(action),
        passkey,
    )
    .await
    .map(drop)
}

pub(super) async fn verify_grant(
    challenges: &Challenges,
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    rp: Option<Url>,
    grant: Grant<'_>,
    passkey: Option<Assertion>,
) -> Result<(), Fault> {
    authorize(
        challenges,
        tx,
        device,
        rp,
        Purpose::Grant(digest(grant)?),
        passkey,
    )
    .await
    .map(drop)
}

pub(crate) async fn verify(
    challenges: &Challenges,
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    rp: Option<Url>,
    target: [u8; 32],
    passkey: Option<Assertion>,
) -> Result<Approval, Fault> {
    authorize(challenges, tx, device, rp, Purpose::Submit(target), passkey).await
}

/// Serialize even unenrolled submissions and grant writes with registration.
/// The caller holds the device lock through the claim or write.
async fn authorize(
    challenges: &Challenges,
    tx: &mut Transaction<'_, Postgres>,
    device: i64,
    rp: Option<Url>,
    purpose: Purpose,
    passkey: Option<Assertion>,
) -> Result<Approval, Fault> {
    let mut record = Record::load(&mut **tx, true).await?;
    let Some(key) = &mut record.enrolled else {
        return if passkey.is_none() {
            Ok(Approval(record.revision))
        } else {
            Err(Fault::Forbidden)
        };
    };
    let proof = passkey.ok_or(Fault::Forbidden)?;
    let rp = rp.ok_or(Fault::Forbidden)?;
    let ceremony = challenges.take(proof.token, device, &rp, record.revision)?;
    if key.rp != rp {
        return Err(Fault::Forbidden);
    }
    if key.authenticate(ceremony, purpose, &proof.credential)? {
        record.save(tx).await?;
        record.revision += 1;
    }
    Ok(Approval(record.revision))
}

pub(crate) async fn post(
    State(state): State<AppState>,
    Extension(client): Extension<ClientAddr>,
    request: Request,
) -> Response {
    let device = match device(&state, request.headers()).await {
        Ok(id) => id,
        Err(error) => return http::fault(error),
    };
    let rp = browser_origin(request.headers(), &client);
    let command = match read_json_within(request, MAX_BYTES).await {
        Ok(command) => command,
        Err(response) => return response,
    };
    handle(&state, device, rp, command)
        .await
        .unwrap_or_else(http::fault)
}

async fn handle(
    state: &AppState,
    device: i64,
    rp: Option<Url>,
    command: Command,
) -> Result<Response, Fault> {
    let mut record = Record::load(&state.pool, false).await?;
    let approval = match &command {
        Command::Status {} => return Ok(record.status()),
        Command::ApproveControl { action, epoch } => {
            if record.epoch != *epoch || record.locked != action.requires_lock() {
                return Err(Fault::Conflict);
            }
            Some(Purpose::Control(*action))
        }
        _ if record.locked => return Err(Fault::Forbidden),
        Command::Approve {
            id,
            origin,
            item_id,
            save,
            once,
        } => Some(Purpose::Submit(
            secret_input::pending_digest(
                state,
                device,
                id,
                origin,
                item_id.as_deref(),
                *save,
                *once,
            )
            .await?,
        )),
        Command::ApproveGrant {
            item,
            provider,
            epoch,
        } => {
            if record.epoch != *epoch {
                return Err(Fault::Conflict);
            }
            let grant = match (item.as_deref(), provider.as_deref()) {
                (Some(item), None) => Grant::Item(item),
                (None, Some(provider)) => Grant::Provider(provider),
                _ => return Err(Fault::Invalid),
            };
            Some(Purpose::Grant(digest(grant)?))
        }
        _ => None,
    };
    if approval.is_some() && record.enrolled.is_none() {
        return Ok(http::json(StatusCode::OK, r#"{"required":false}"#));
    }
    let rp = rp.ok_or(Fault::Forbidden)?;
    if record.enrolled.as_ref().is_some_and(|key| key.rp != rp) {
        return Err(Fault::Forbidden);
    }
    let purpose = match command {
        Command::BeginRegistration {} if record.enrolled.is_none() => {
            let user = Uuid::new_v4();
            let (options, registration) = relying_party(&rp)?
                .start_passkey_registration(user, "croffle", "croffle Vault", None)
                .map_err(|_| Fault::Unavailable)?;
            let token = state.passkeys.issue(
                device,
                rp,
                record.revision,
                Ceremony::Register {
                    user,
                    state: registration,
                },
            )?;
            return Ok(respond(StatusCode::OK, &Prompt { token, options }));
        }
        Command::Register { token, credential } if record.enrolled.is_none() => {
            let ceremony = state.passkeys.take(token, device, &rp, record.revision)?;
            record.enrolled = Some(register(&rp, ceremony, &credential)?);
            return record.change(state, device).await;
        }
        Command::BeginRemoval {} => Purpose::Remove,
        Command::Remove { passkey } => {
            let ceremony = state
                .passkeys
                .take(passkey.token, device, &rp, record.revision)?;
            let key = record.enrolled.as_mut().ok_or(Fault::Conflict)?;
            key.authenticate(ceremony, Purpose::Remove, &passkey.credential)?;
            record.enrolled = None;
            return record.change(state, device).await;
        }
        _ => approval.ok_or(Fault::Conflict)?,
    };
    let key = record.enrolled.ok_or(Fault::Conflict)?;
    let (options, authentication) = relying_party(&rp)?
        .start_passkey_authentication(&[key.key])
        .map_err(|_| Fault::Unavailable)?;
    let token = state.passkeys.issue(
        device,
        rp,
        record.revision,
        Ceremony::Authenticate {
            purpose,
            state: authentication,
        },
    )?;
    Ok(respond(StatusCode::OK, &Prompt { token, options }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingress::IngressPolicy;
    use axum::http::{Method, Uri};
    use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};

    #[test]
    fn registration_cannot_use_an_arbitrary_host_or_nonsecure_lan_address() {
        let mut headers = HeaderMap::new();
        let client = IngressPolicy::default()
            .admit(
                [127, 0, 0, 1].into(),
                &Method::POST,
                &Uri::from_static("/api/vault/passkey"),
                &mut headers,
            )
            .expect("loopback request");
        headers.insert(header::HOST, "localhost:8080".parse().expect("host"));
        assert!(browser_origin(&headers, &client).is_none());
        headers.insert(
            header::ORIGIN,
            "http://localhost:8081".parse().expect("different port"),
        );
        assert!(browser_origin(&headers, &client).is_none());
        headers.insert(
            header::ORIGIN,
            "http://localhost:8080".parse().expect("own origin"),
        );
        assert_eq!(
            browser_origin(&headers, &client)
                .expect("trusted origin")
                .domain(),
            Some("localhost")
        );
        let lan = IngressPolicy::default()
            .admit(
                [192, 168, 1, 10].into(),
                &Method::POST,
                &Uri::from_static("/api/vault/passkey"),
                &mut headers,
            )
            .expect("local network");
        assert!(browser_origin(&headers, &lan).is_none());
        headers.append(
            header::ORIGIN,
            "http://localhost:8080".parse().expect("duplicate origin"),
        );
        assert!(browser_origin(&headers, &client).is_none());
        headers.insert(header::HOST, "croffle.example".parse().expect("host"));
        headers.insert(
            header::ORIGIN,
            "http://croffle.example".parse().expect("untrusted origin"),
        );
        assert!(browser_origin(&headers, &client).is_none());
    }

    #[test]
    fn signed_client_data_must_identify_one_credential_at_the_pinned_origin() {
        let rp = Url::parse("https://vault.example").expect("RP");
        let check =
            |id: &str, data: &str| check_client(&rp, "public-key", id, &[1], data.as_bytes());
        let own = r#"{"origin":"https://vault.example","crossOrigin":false}"#;
        assert!(check("AQ", own).is_ok());
        assert!(check("Ag", own).is_err());
        for data in [
            r#"{"origin":"https://vault.example","crossOrigin":true}"#,
            r#"{"origin":"https://vault.example","topOrigin":"https://other.example"}"#,
            r#"{"origin":"https://vault.example:8443"}"#,
            r#"{"origin":"https://sub.vault.example"}"#,
            r#"{"origin":"https://vault.example/path/.."}"#,
        ] {
            assert!(check("AQ", data).is_err());
        }
    }

    #[test]
    fn challenges_expire_and_cannot_move_between_devices_origins_or_enrollments() {
        let rp = Url::parse("https://vault.example").expect("RP");
        let other = Url::parse("https://vault.example:9443").expect("other origin");
        let challenges = Challenges::default();
        let issue = || {
            let user = Uuid::new_v4();
            let (_, state) = relying_party(&rp)
                .expect("RP")
                .start_passkey_registration(user, "a", "A", None)
                .expect("registration");
            challenges
                .issue(7, rp.clone(), 2, Ceremony::Register { user, state })
                .expect("issued")
        };
        let attempted = issue();
        assert!(challenges.take(attempted, 8, &rp, 2).is_err());
        assert!(challenges.take(attempted, 7, &rp, 2).is_err());
        assert!(challenges.take(issue(), 7, &other, 2).is_err());
        assert!(challenges.take(issue(), 7, &rp, 4).is_err());
        let expired = issue();
        challenges
            .0
            .lock()
            .expect("lock")
            .get_mut(&expired)
            .expect("pending")
            .issued -= LIFETIME;
        assert!(challenges.take(expired, 7, &rp, 2).is_err());
        let token = issue();
        assert!(challenges.take(token, 7, &rp, 2).is_ok());
        assert!(challenges.take(token, 7, &rp, 2).is_err());
    }

    #[test]
    fn only_a_verified_signature_for_the_requested_site_and_operation_approves() {
        // The test-only WebAuthn client creates a fresh signing key. Neither
        // the client nor its private key exists in the engine binary.
        let rp = Url::parse("https://vault.example").expect("RP");
        let webauthn = relying_party(&rp).expect("webauthn");
        let mut client = SoftPasskey::new(true);
        let user = Uuid::new_v4();
        let (options, state) = webauthn
            .start_passkey_registration(user, "a", "A", None)
            .expect("start registration");
        let registration = client
            .do_registration(rp.clone(), options)
            .expect("register");
        let key = register(&rp, Ceremony::Register { user, state }, &registration)
            .expect("verify registration");
        let stored = serde_json::to_vec(&key).expect("serialize public key");
        let mut key: Enrollment = serde_json::from_slice(&stored).expect("restore public key");
        let (options, state) = webauthn
            .start_passkey_authentication(std::slice::from_ref(&key.key))
            .expect("request assertion");
        let site = "https://accounts.example";
        let target = Purpose::Submit(digest(("request", site)).expect("request"));
        let challenge = || Ceremony::Authenticate {
            purpose: target,
            state: state.clone(),
        };

        // Even a valid signature with presence alone is not sufficient.
        let mut presence = options.clone();
        presence.public_key.user_verification =
            serde_json::from_str(r#""preferred""#).expect("UV policy");
        let unverified = client
            .do_authentication(rp.clone(), presence)
            .expect("presence only");
        assert!(key.authenticate(challenge(), target, &unverified).is_err());
        let signed = client.do_authentication(rp, options).expect("sign");
        for other in [
            Purpose::Remove,
            Purpose::Control(Action::Unlock),
            Purpose::Control(Action::RotateKey),
            Purpose::Grant(digest(("request", site)).expect("grant")),
            Purpose::Submit(digest(("other", site)).expect("other request")),
            Purpose::Submit(digest(("request", "https://elsewhere.example")).expect("other site")),
        ] {
            assert!(key.authenticate(challenge(), other, &signed).is_err());
        }
        let mut tampered = signed.clone();
        tampered.response.signature[0] ^= 1;
        assert!(key.authenticate(challenge(), target, &tampered).is_err());
        assert!(
            key.authenticate(challenge(), target, &signed)
                .expect("counter advanced")
        );

        let (_, fresh) = webauthn
            .start_passkey_authentication(std::slice::from_ref(&key.key))
            .expect("next challenge");
        let removal = Ceremony::Authenticate {
            purpose: Purpose::Remove,
            state: fresh,
        };
        assert!(key.authenticate(removal, Purpose::Remove, &signed).is_err());
    }
}
