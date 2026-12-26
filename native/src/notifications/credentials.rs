//! One registration per installation, in the same store as the device key. It
//! belongs to this device's APNs token, not to a webview or a user account
//! that could move to a different device.

use keyring_core::{Entry, Error};

use super::Failure;
use crate::keystore;

fn entry() -> Result<Entry, Failure> {
    let store = keystore::store().map_err(|_| Failure::Unavailable)?;
    let service = "croffle notifications";
    let account = "registration";
    #[cfg(target_os = "ios")]
    let entry = {
        use std::collections::HashMap;
        let policy = HashMap::from([("access-policy", "when-unlocked-this-device-only")]);
        Entry::new_in_store_with_modifiers(&store, service, account, &policy)
    };
    #[cfg(target_os = "macos")]
    let entry = keystore::entry(&store, service, account);
    entry.map_err(|_| Failure::Unavailable)
}

pub(crate) fn stored() -> Result<Option<String>, Failure> {
    match entry()?.get_password() {
        Ok(text) => Ok(Some(text)),
        Err(Error::NoEntry | Error::BadEncoding(_)) => Ok(None),
        Err(_) => Err(Failure::Unavailable),
    }
}

pub(crate) fn store(text: &str) -> Result<(), Failure> {
    entry()?
        .set_password(text)
        .map_err(|_| Failure::Unavailable)
}
