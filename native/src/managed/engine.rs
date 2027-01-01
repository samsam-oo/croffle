//! The requests about the linked node, signed in as this device.
//!
//! Errors are the codes of [`super`]. They never carry an address, a key, or
//! what the engine wrote.

use std::time::Duration;

use croffle_proto::v1::{RpcInvoke, RpcMethod};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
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
    client: crate::rpc::Client,
}

impl Engine {
    pub fn new(origin: &EngineOrigin, key: Zeroizing<String>) -> Self {
        Self {
            client: crate::rpc::Client::new(origin, key),
        }
    }

    pub async fn link(&self) -> Result<Link, &'static str> {
        self.call(RpcMethod::LinkedNodeGet, 0, None).await
    }

    /// A pairing token for this device's node, good for one use. It replaces
    /// an earlier one that was not used. `orphan` when there is a node.
    pub async fn invite(&self) -> Result<Zeroizing<String>, &'static str> {
        #[derive(Deserialize)]
        struct Invite {
            token: String,
        }

        let Invite { token } = self
            .call(RpcMethod::LinkedNodeInvite, 0, Some(&json!({})))
            .await?;
        let token = Zeroizing::new(token);
        if well_formed(&token) {
            Ok(token)
        } else {
            Err(UNAVAILABLE)
        }
    }

    pub async fn bots(&self) -> Result<Vec<Bot>, &'static str> {
        self.call(RpcMethod::BotsList, 0, None).await
    }

    /// `None` when `node` is gone.
    pub async fn grant_of(&self, node: i64) -> Result<Option<Grant>, &'static str> {
        let nodes: Vec<Grant> = self.call(RpcMethod::NodesList, 0, None).await?;
        Ok(nodes.into_iter().find(|grant| grant.id == node))
    }

    /// Lets the listed bots, or every bot, use exactly `scopes` of `node`.
    /// An edit must still match the grant that was shown, atomically with
    /// the write. Never retry a refused edit without `expected`.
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
        self.call::<serde::de::IgnoredAny>(RpcMethod::NodeSetScopes, node, Some(&body))
            .await?;
        Ok(())
    }

    pub async fn revoke(&self, node: i64) -> Result<(), &'static str> {
        self.call::<serde::de::IgnoredAny>(RpcMethod::DeviceRevoke, node, Some(&json!({})))
            .await?;
        Ok(())
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: RpcMethod,
        target: i64,
        body: Option<&serde_json::Value>,
    ) -> Result<T, &'static str> {
        let body = Zeroizing::new(body.map_or_else(Vec::new, |body| body.to_string().into_bytes()));
        // Which scopes this app knows. Engines refuse them with other methods.
        let scopes = match method {
            RpcMethod::NodesList | RpcMethod::NodeSetScopes => ALL,
            _ => 0,
        };
        let reply = self
            .client
            .invoke(
                RpcInvoke {
                    method: method as i32,
                    target,
                    scopes,
                    ..Default::default()
                },
                &body,
                MAX_ANSWER_BYTES,
                TIMEOUT,
            )
            .await
            .map_err(|code| match code {
                "unauthorized" => UNPAIRED,
                "conflict" => ORPHAN,
                "not_found" => UNSUPPORTED,
                code => code,
            })?;
        match reply.status {
            200 => {}
            400 => return Err(INVALID),
            401 => return Err(UNPAIRED),
            403 => return Err(FORBIDDEN),
            409 => return Err(ORPHAN),
            429 => return Err(LIMITED),
            404 | 405 => return Err(UNSUPPORTED),
            _ => return Err(UNAVAILABLE),
        }
        serde_json::from_slice(&reply.body).map_err(|_| UNAVAILABLE)
    }
}
