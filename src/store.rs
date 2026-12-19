//! Secrets that outlive the process, kept in the OS keychain: the session's refresh token and this
//! device's copy of the Secret Key.

use keyring::{Entry, Error};
use ov_core::host::SecureStore;
use ov_core::OvError;
use zeroize::Zeroizing;

/// The service name every item is filed under. Look for it in Keychain Access or Seahorse.
const SERVICE: &str = "ov-creds";

/// The OS keychain: macOS Keychain, Windows Credential Manager or the Linux Secret Service.
pub struct Keychain;

/// Runs one keychain call on a thread that may block: the OS can stop to ask the user something.
async fn with_entry<T: Send + 'static>(
    key: &str,
    f: impl FnOnce(Entry) -> keyring::Result<T> + Send + 'static,
) -> Result<T, OvError> {
    let key = key.to_owned();
    tokio::task::spawn_blocking(move || f(Entry::new(SERVICE, &key)?))
        .await
        .map_err(|e| OvError::internal(format!("the keychain call failed: {e}")))?
        .map_err(|e| OvError::internal(format!("can't use the OS keychain: {e}")))
}

#[async_trait::async_trait]
impl SecureStore for Keychain {
    async fn get(&self, key: &str) -> Result<Option<Zeroizing<Vec<u8>>>, OvError> {
        with_entry(key, |entry| match entry.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(Error::NoEntry) => Ok(None), // "not there" is an answer; a locked keychain is an error
            Err(e) => Err(e),
        })
        .await
    }

    async fn set(&self, key: &str, value: &[u8]) -> Result<(), OvError> {
        let value = Zeroizing::new(value.to_vec());
        with_entry(key, move |entry| entry.set_secret(&value)).await
    }

    async fn delete(&self, key: &str) -> Result<(), OvError> {
        with_entry(key, |entry| match entry.delete_credential() {
            Err(Error::NoEntry) => Ok(()), // deleting a missing key is fine
            r => r,
        })
        .await
    }
}
