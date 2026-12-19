//! The file cache and the keychain, on this machine.

use ov_core::host::{BlobCache, CachedVault, SecureStore};
use ov_creds::cache::FileCache;
use ov_creds::store::Keychain;

#[tokio::test]
async fn the_file_cache_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let cache = FileCache::new(dir.path());
    let vault = CachedVault { state: b"s".to_vec(), base: Some(vec![0, 255]), pending: None, autofill: None };

    assert_eq!(cache.load("u/1", "v:1").await.unwrap(), None);
    assert!(cache.list("u/1").await.unwrap().is_empty());
    cache.save("u/1", "v:1", &vault).await.unwrap();
    cache.save_meta("u/1", "profile", b"p").await.unwrap();
    cache.save_meta("", "config:https://accounts.example/", b"{}").await.unwrap();

    let reopened = FileCache::new(dir.path());
    assert_eq!(reopened.load("u/1", "v:1").await.unwrap(), Some(vault));
    assert_eq!(reopened.list("u/1").await.unwrap(), ["v:1"]);
    assert_eq!(reopened.load("u/2", "v:1").await.unwrap(), None); // one user never sees another's

    reopened.remove("u/1", "v:1").await.unwrap();
    reopened.remove("u/1", "v:1").await.unwrap(); // removing twice is fine
    reopened.clear_user("u/1").await.unwrap();
    assert_eq!(reopened.load_meta("u/1", "profile").await.unwrap(), None);
    assert!(reopened.load_meta("", "config:https://accounts.example/").await.unwrap().is_some());
}

#[cfg(unix)]
#[tokio::test]
async fn cache_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    FileCache::new(dir.path()).save_meta("", "x", b"y").await.unwrap();
    let file = std::fs::read_dir(dir.path().join("device")).unwrap().next().unwrap().unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}

/// Uses the real keychain, so it only runs when asked: `cargo test -- --ignored`.
#[tokio::test]
#[ignore = "writes to the OS keychain"]
async fn the_keychain_round_trips() {
    let key = format!("test:{}", std::process::id());
    assert_eq!(Keychain.get(&key).await.unwrap(), None);
    Keychain.set(&key, b"\x00secret\xff").await.unwrap();
    assert_eq!(Keychain.get(&key).await.unwrap().unwrap().as_slice(), b"\x00secret\xff");
    Keychain.delete(&key).await.unwrap();
    Keychain.delete(&key).await.unwrap();
    assert_eq!(Keychain.get(&key).await.unwrap(), None);
}
