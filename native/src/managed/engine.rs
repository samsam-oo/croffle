//! The requests about the linked node, signed in as this device.
//!
//! Errors are the codes of [`super`]. They never carry an address, a key, or
//! what the engine wrote.

use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;
use zeroize::Zeroizing;

use super::{LIMITED, ORPHAN, Snapshot, UNPAIRED, UNSUPPORTED, present};
use crate::keystore::well_formed;
use crate::origin::EngineOrigin;
use crate::{FORBIDDEN, INVALID, UNAVAILABLE};

/// The scope for reading and changing files in the shared folder.
pub(super) const FILES: u32 = 2;
/// Every scope: commands (1), [`FILES`], screen (4), browser (8), and MCP
/// servers (16).
pub(super) const ALL: u32 = 31;

/// Tells the engine which scopes are understood. Without it the engine hides
/// some, and a new grant would keep them.
const SCOPES_HEADER: &str = "x-croffle-scopes";

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ANSWER_BYTES: usize = 1024 * 1024;

/// Which node belongs to this device.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) struct Link {
    pub device_id: i64,
    #[serde(deserialize_with = "present")]
    pub node_id: Option<i64>,
}

/// A bot that may be allowed to use the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Bot {
    pub id: i64,
    pub name: String,
}

/// What the engine lets the bots do with a node.
#[derive(Deserialize)]
pub(super) struct Grant {
    id: i64,
    pub scopes: u32,
    /// Those of `scopes` that the node offers now, 0 while it is offline.
    effective: u32,
    online: bool,
    /// `None` for every bot, including later ones.
    #[serde(deserialize_with = "present")]
    pub bot_ids: Option<Vec<i64>>,
}

impl Grant {
    /// The scopes that can be used now, `None` while the node is offline.
    pub fn effective(&self) -> Option<u32> {
        self.online.then_some(self.effective)
    }
}

/// One engine and this device's key there.
pub(super) struct Engine {
    client: Client,
    origin: Url,
    key: Zeroizing<String>,
}

impl Engine {
    pub fn new(origin: &EngineOrigin, key: Zeroizing<String>) -> Result<Self, &'static str> {
        // The key goes to this origin only: neither through a proxy nor
        // where a redirect leads.
        let client = Client::builder()
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(TIMEOUT)
            .build()
            .map_err(|_| UNAVAILABLE)?;
        Ok(Self {
            client,
            origin: origin.url().clone(),
            key,
        })
    }

    pub async fn link(&self) -> Result<Link, &'static str> {
        self.get("/api/nodes/linked").await
    }

    /// A pairing token for this device's node, good for one use. It replaces
    /// an earlier one that was not used. `orphan` when there is a node.
    pub async fn invite(&self) -> Result<Zeroizing<String>, &'static str> {
        #[derive(Deserialize)]
        struct Invite {
            token: String,
        }

        let Invite { token } = self.post("/api/nodes/linked", &json!({})).await?;
        let token = Zeroizing::new(token);
        if well_formed(&token) {
            Ok(token)
        } else {
            Err(UNAVAILABLE)
        }
    }

    pub async fn bots(&self) -> Result<Vec<Bot>, &'static str> {
        self.get("/api/bots").await
    }

    /// `None` when `node` is gone.
    pub async fn grant_of(&self, node: i64) -> Result<Option<Grant>, &'static str> {
        let nodes: Vec<Grant> = self.get("/api/nodes").await?;
        Ok(nodes.into_iter().find(|grant| grant.id == node))
    }

    /// Lets the listed bots, or every bot, use exactly `scopes` of `node`.
    /// An edit must still match the grant that was shown, atomically with
    /// the write. An older engine refuses `expected`; never retry without it.
    pub async fn grant(
        &self,
        node: i64,
        scopes: u32,
        bot_ids: Option<&[i64]>,
        expected: Option<&Snapshot>,
    ) -> Result<(), &'static str> {
        let mut body = json!({"scopes": scopes, "bot_ids": bot_ids});
        if let Some(shown) = expected {
            body["expected"] = json!({
                "scopes": shown.granted_scopes,
                "bot_ids": shown.bot_ids,
            });
        }
        let path = format!("/api/nodes/{node}/scopes");
        self.post::<serde::de::IgnoredAny>(&path, &body).await?;
        Ok(())
    }

    pub async fn revoke(&self, node: i64) -> Result<(), &'static str> {
        let path = format!("/api/devices/{node}/revoke");
        self.post::<serde::de::IgnoredAny>(&path, &json!({}))
            .await?;
        Ok(())
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, &'static str> {
        self.send(self.client.get(self.url(path))).await
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T, &'static str> {
        let request = self
            .client
            .post(self.url(path))
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string());
        self.send(request).await
    }

    async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, &'static str> {
        let response = request
            .bearer_auth(self.key.as_str())
            .header(SCOPES_HEADER, ALL)
            .send()
            .await
            .map_err(|_| UNAVAILABLE)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::BAD_REQUEST => return Err(INVALID),
            StatusCode::UNAUTHORIZED => return Err(UNPAIRED),
            StatusCode::FORBIDDEN => return Err(FORBIDDEN),
            StatusCode::CONFLICT => return Err(ORPHAN),
            StatusCode::TOO_MANY_REQUESTS => return Err(LIMITED),
            // An engine from before linked nodes.
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => return Err(UNSUPPORTED),
            _ => return Err(UNAVAILABLE),
        }
        let body = read(response).await.ok_or(UNAVAILABLE)?;
        serde_json::from_slice(&body).map_err(|_| UNAVAILABLE)
    }

    fn url(&self, path: &str) -> Url {
        let mut url = self.origin.clone();
        url.set_path(path);
        url
    }
}

/// The body, `None` when it breaks off or is too long.
async fn read(mut response: Response) -> Option<Zeroizing<Vec<u8>>> {
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}
