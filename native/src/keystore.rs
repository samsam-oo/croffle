//! The device key in this platform's credential store.
//!
//! One entry per engine origin: Secret Service on Linux and the BSDs,
//! private files on macOS (see `files`), the data protection keychain on
//! iOS, Android Keystore via the private Kotlin plugin on Android, and the
//! Credential Manager (local persistence) on Windows. No fallback.

#[cfg(any(target_os = "macos", all(unix, test)))]
mod files;

#[cfg(any(not(target_os = "android"), test))]
use std::sync::Arc;
use std::sync::Mutex;

#[cfg(any(not(target_os = "android"), test))]
use keyring_core::{CredentialStore, Entry, Error};
use zeroize::Zeroize;

/// The service name of every croffle device key entry. The account is the
/// engine origin, so a key is bound to scheme, host, and port.
#[cfg(any(not(target_os = "android"), test))]
const SERVICE: &str = "croffle device key";

/// Why a key operation failed. Only [`KeyError::code`] crosses the IPC
/// boundary; no platform detail or key material does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// The key to save is not 64 lowercase hexadecimal characters.
    Invalid,
    /// The stored entry is not a well-formed key.
    Corrupt,
    /// The credential store is locked, absent, or failed.
    Unavailable,
    /// This platform has no supported credential store.
    Unsupported,
}

impl KeyError {
    /// A short, stable code for the web side.
    pub fn code(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Corrupt => "corrupt",
            Self::Unavailable => "unavailable",
            Self::Unsupported => "unsupported",
        }
    }
}

/// Whether `key` has the engine's device key format: 32 bytes as 64
/// lowercase hexadecimal characters.
pub fn well_formed(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The device key entry of one engine origin. Operations are serialized
/// because some stores do not order concurrent access to one entry.
pub struct KeyStore {
    account: String,
    lock: Mutex<()>,
    // The Android shell is fixed before Tauri initializes the plugin.
    #[cfg(all(target_os = "android", not(test)))]
    pub(crate) plugin: std::sync::OnceLock<crate::android::AndroidPlugin>,
}

impl KeyStore {
    /// The entry for the engine at `origin` (`scheme://host[:port]`).
    pub fn new(origin: &str) -> Self {
        Self {
            #[cfg(any(not(target_os = "android"), test))]
            account: origin.to_owned(),
            #[cfg(all(target_os = "android", not(test)))]
            account: format!("device:{origin}"),
            lock: Mutex::new(()),
            #[cfg(all(target_os = "android", not(test)))]
            plugin: std::sync::OnceLock::new(),
        }
    }

    /// The stored key, `None` when there is no entry. A malformed entry is
    /// an error, never silently ignored.
    pub fn load(&self) -> Result<Option<String>, KeyError> {
        let _serial = self.lock.lock().map_err(|_| KeyError::Unavailable)?;
        let Some(mut key) = self.read()? else {
            return Ok(None);
        };
        if !well_formed(&key) {
            key.zeroize();
            return Err(KeyError::Corrupt);
        }
        Ok(Some(key))
    }

    #[cfg(all(target_os = "android", not(test)))]
    fn read(&self) -> Result<Option<String>, KeyError> {
        self.plugin
            .get()
            .ok_or(KeyError::Unavailable)?
            .read_secret(&self.account)
    }

    #[cfg(any(not(target_os = "android"), test))]
    fn read(&self) -> Result<Option<String>, KeyError> {
        match self.entry()?.get_password() {
            Ok(stored) => Ok(Some(stored)),
            Err(Error::NoEntry) => Ok(None),
            Err(Error::BadEncoding(mut bytes)) => {
                bytes.fill(0);
                Err(KeyError::Corrupt)
            }
            Err(_) => Err(KeyError::Unavailable),
        }
    }

    /// Stores `key`, replacing any earlier key of this origin.
    pub fn save(&self, key: &str) -> Result<(), KeyError> {
        if !well_formed(key) {
            return Err(KeyError::Invalid);
        }
        let _serial = self.lock.lock().map_err(|_| KeyError::Unavailable)?;
        self.write(Some(key))
    }

    /// Removes the key of this origin; succeeds when there is none.
    pub fn clear(&self) -> Result<(), KeyError> {
        let _serial = self.lock.lock().map_err(|_| KeyError::Unavailable)?;
        self.write(None)
    }

    #[cfg(all(target_os = "android", not(test)))]
    fn write(&self, value: Option<&str>) -> Result<(), KeyError> {
        self.plugin
            .get()
            .ok_or(KeyError::Unavailable)?
            .write_secret(&self.account, value)
    }

    #[cfg(any(not(target_os = "android"), test))]
    fn write(&self, value: Option<&str>) -> Result<(), KeyError> {
        if let Some(key) = value {
            return self
                .entry()?
                .set_password(key)
                .map_err(|_| KeyError::Unavailable);
        }
        match self.entry()?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err(KeyError::Unavailable),
        }
    }

    #[cfg(any(not(target_os = "android"), test))]
    fn entry(&self) -> Result<Entry, KeyError> {
        entry(&store()?, SERVICE, &self.account).map_err(|_| KeyError::Unavailable)
    }
}

/// Tests never touch the credentials of whoever runs them.
#[cfg(test)]
pub(crate) fn store() -> Result<Arc<CredentialStore>, KeyError> {
    static STORE: std::sync::LazyLock<Arc<keyring_core::mock::Store>> =
        std::sync::LazyLock::new(|| keyring_core::mock::Store::new().expect("mock store"));
    let store: Arc<CredentialStore> = STORE.clone();
    Ok(store)
}

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android", test))
))]
pub(crate) fn store() -> Result<Arc<CredentialStore>, KeyError> {
    use std::collections::HashMap;
    // Give up on a session bus that never answers instead of hanging.
    let config = HashMap::from([("connect-timeout", "5")]);
    let store: Arc<CredentialStore> =
        dbus_secret_service_keyring_store::Store::new_with_configuration(&config)
            .map_err(|_| KeyError::Unavailable)?;
    Ok(store)
}

#[cfg(all(target_os = "macos", not(test)))]
pub(crate) fn store() -> Result<Arc<CredentialStore>, KeyError> {
    let home = std::env::home_dir()
        .filter(|home| home.is_absolute())
        .ok_or(KeyError::Unavailable)?;
    Ok(Arc::new(files::Store::new(home)))
}

#[cfg(all(target_os = "ios", not(test)))]
pub(crate) fn store() -> Result<Arc<CredentialStore>, KeyError> {
    let store: Arc<CredentialStore> =
        apple_native_keyring_store::protected::Store::new().map_err(|_| KeyError::Unavailable)?;
    Ok(store)
}

#[cfg(all(windows, not(test)))]
pub(crate) fn store() -> Result<Arc<CredentialStore>, KeyError> {
    let store: Arc<CredentialStore> =
        windows_native_keyring_store::Store::new().map_err(|_| KeyError::Unavailable)?;
    Ok(store)
}

#[cfg(not(any(unix, windows, test)))]
pub(crate) fn store() -> Result<Arc<CredentialStore>, KeyError> {
    Err(KeyError::Unsupported)
}

/// The entry of `account` under the service name `service`.
#[cfg(all(windows, not(test)))]
pub(crate) fn entry(
    store: &Arc<CredentialStore>,
    service: &str,
    account: &str,
) -> keyring_core::Result<Entry> {
    use std::collections::HashMap;
    // Local persistence: kept on this computer, never roamed with a domain
    // profile.
    let modifiers = HashMap::from([("persistence", "local")]);
    Entry::new_in_store_with_modifiers(store, service, account, &modifiers)
}

/// The entry of `account` under the service name `service`.
#[cfg(any(not(any(windows, target_os = "android")), test))]
pub(crate) fn entry(
    store: &Arc<CredentialStore>,
    service: &str,
    account: &str,
) -> keyring_core::Result<Entry> {
    Entry::new_in_store(store, service, account)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_engine_device_keys() {
        assert!(well_formed(&"0123456789abcdef".repeat(4)));
        assert!(well_formed(&"f".repeat(64)));
        for key in [
            String::new(),
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(64),
            "g".repeat(64),
            format!("{} ", "a".repeat(63)),
            format!("{}\n", "a".repeat(64)),
            "é".repeat(32),
        ] {
            assert!(!well_formed(&key), "{key:?}");
        }
    }

    #[test]
    fn refuses_to_save_a_malformed_key_before_touching_the_store() {
        let store = KeyStore::new("http://127.0.0.1:8080");
        for key in ["", "not a key", &"A".repeat(64), &"a".repeat(128)] {
            assert_eq!(store.save(key), Err(KeyError::Invalid), "{key:?}");
        }
    }
}
