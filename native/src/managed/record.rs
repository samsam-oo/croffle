//! The linked node's key, home folder, and scopes in the credential store of
//! [`keystore`]: one entry per engine origin, apart from the device key
//! and from any node set up with the CLI.
//!
//! An entry exists only for a setup that was completed.

use std::sync::{Mutex, PoisonError};

use keyring_core::Error;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize as _, Zeroizing};

use super::STORE;
use super::engine::FILES;
use crate::keystore::{self, well_formed};

/// The account is the engine origin, as for the device key.
const SERVICE: &str = "croffle node key";

/// Orders all access, see [`save`].
static LOCK: Mutex<()> = Mutex::new(());

/// A node that was set up on this computer.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    /// The device that the node is linked to. A record of another device,
    /// from an earlier pairing, is never used.
    pub device_id: i64,
    pub node_id: i64,
    pub key: String,
    /// The home folder that the user agreed to share, as an absolute path
    /// without links. Earlier versions could store another folder.
    pub root: String,
    /// Whether `root` was shared as the home folder. Without this, nothing is
    /// shared before the user agreed to share that one.
    #[serde(default)]
    pub home: bool,
    /// The scopes that the user allows here, whatever the engine grants.
    /// Records from before there was a choice are for files only.
    #[serde(default = "files_only")]
    pub scopes: u32,
    /// Whether the user had the node on last, so that it starts again with
    /// the app. Never so in records from before this was stored.
    #[serde(default)]
    pub resume: bool,
}

fn files_only() -> u32 {
    FILES
}

impl Drop for Record {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// The record for the engine at `origin`. One that cannot be read counts as
/// missing: its key is lost, and setting up again replaces the node.
pub(super) fn load(origin: &str) -> Result<Option<Record>, &'static str> {
    let _serial = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    read(origin)
}

fn read(origin: &str) -> Result<Option<Record>, &'static str> {
    match entry(origin)?.get_password() {
        Ok(text) => {
            let text = Zeroizing::new(text);
            let record = serde_json::from_str::<Record>(&text).ok();
            Ok(record.filter(|record| well_formed(&record.key)))
        }
        Err(Error::NoEntry) => Ok(None),
        Err(Error::BadEncoding(mut bytes)) => {
            bytes.zeroize();
            Ok(None)
        }
        Err(_) => Err(STORE),
    }
}

/// Stores `record` if `wanted` still says so once it is this call's turn;
/// returns whether it did. So a save that was overtaken by [`clear`] or
/// [`keep_off`] cannot undo it.
pub(super) fn save(
    origin: &str,
    record: &Record,
    wanted: impl FnOnce() -> bool,
) -> Result<bool, &'static str> {
    let _serial = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if !wanted() {
        return Ok(false);
    }
    write(origin, record)?;
    Ok(true)
}

fn write(origin: &str, record: &Record) -> Result<(), &'static str> {
    let text = Zeroizing::new(serde_json::to_string(record).map_err(|_| STORE)?);
    entry(origin)?.set_password(&text).map_err(|_| STORE)
}

/// Keeps the node of the record, if there is one, from starting with the app.
pub(super) fn keep_off(origin: &str) -> Result<(), &'static str> {
    let _serial = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    match read(origin)? {
        Some(mut record) if record.resume => {
            record.resume = false;
            write(origin, &record)
        }
        _ => Ok(()),
    }
}

/// Removes the record; succeeds when there is none.
pub(super) fn clear(origin: &str) -> Result<(), &'static str> {
    let _serial = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    match entry(origin)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(_) => Err(STORE),
    }
}

pub(super) fn entry(origin: &str) -> Result<keyring_core::Entry, &'static str> {
    let store = keystore::store().map_err(|_| STORE)?;
    keystore::entry(&store, SERVICE, origin).map_err(|_| STORE)
}
