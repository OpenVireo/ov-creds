//! The offline cache, in ordinary files. The core encrypts vaults before they get here, so this
//! needs no keychain. It can hold edits that haven't uploaded yet, so it belongs in the data
//! directory: the system may empty a cache directory whenever it likes.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use ov_core::host::{BlobCache, CachedVault};
use ov_core::OvError;
use serde::{Deserialize, Serialize};

/// One directory per user, one file per record.
pub struct FileCache {
    root: PathBuf,
}

/// A `CachedVault` on disk: base64 fields in one JSON file, so a vault is always written whole.
#[derive(Serialize, Deserialize)]
struct Record {
    state: String,
    base: Option<String>,
    pending: Option<String>,
    autofill: Option<String>,
}

fn failed(what: &str, path: &Path, e: impl std::fmt::Display) -> OvError {
    OvError::internal(format!("can't {what} {}: {e}", path.display()))
}

/// Turns "there is no such file" into `None`.
fn if_found<T>(r: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl FileCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        FileCache { root: root.into() }
    }

    /// `~/Library/Application Support/ov-creds` on macOS, `~/.local/share/ov-creds` on Linux.
    /// `OV_CREDS_DATA_DIR` overrides it.
    pub fn in_data_dir() -> Result<Self, OvError> {
        let root = match std::env::var_os("OV_CREDS_DATA_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => {
                dirs::data_local_dir().ok_or_else(|| OvError::internal("there is no data directory"))?.join("ov-creds")
            }
        };
        Ok(FileCache::new(root))
    }

    /// Names are hex, so an id or a URL is always a safe file name, on any file system. An empty
    /// user id marks records that belong to the device.
    fn path(&self, user_id: &str, name: &str, kind: &str) -> PathBuf {
        self.user_dir(user_id).join(format!("{}.{kind}", hex::encode(name)))
    }

    fn user_dir(&self, user_id: &str) -> PathBuf {
        self.root.join(if user_id.is_empty() { "device".into() } else { hex::encode(user_id) })
    }

    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, OvError> {
        if_found(fs::read(path)).map_err(|e| failed("read", path, e))
    }

    /// Writes a temporary file, then renames it over the old one. A crash leaves one or the other.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), OvError> {
        let dir = path.parent().unwrap_or(&self.root);
        let run = || -> std::io::Result<()> {
            fs::create_dir_all(dir)?;
            let mut tmp = new_file_in(dir)?;
            tmp.1.write_all(bytes)?;
            tmp.1.sync_all()?;
            fs::rename(&tmp.0, path)
        };
        run().map_err(|e| failed("write", path, e))
    }
}

/// A new file only this user can read, named after the process.
fn new_file_in(dir: &Path) -> std::io::Result<(PathBuf, fs::File)> {
    let path = dir.join(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(&path)?;
    Ok((path, file))
}

#[async_trait::async_trait]
impl BlobCache for FileCache {
    async fn load(&self, user_id: &str, vault_id: &str) -> Result<Option<CachedVault>, OvError> {
        let path = self.path(user_id, vault_id, "vault");
        let Some(bytes) = self.read(&path)? else { return Ok(None) };
        let r: Record = serde_json::from_slice(&bytes).map_err(|e| failed("read", &path, e))?;
        let decode = |s: String| B64.decode(s).map_err(|e| failed("read", &path, e));
        Ok(Some(CachedVault {
            state: decode(r.state)?,
            base: r.base.map(decode).transpose()?,
            pending: r.pending.map(decode).transpose()?,
            autofill: r.autofill.map(decode).transpose()?,
        }))
    }

    async fn save(&self, user_id: &str, vault_id: &str, v: &CachedVault) -> Result<(), OvError> {
        let path = self.path(user_id, vault_id, "vault");
        let encode = |b: &Option<Vec<u8>>| b.as_ref().map(|b| B64.encode(b));
        let record = Record {
            state: B64.encode(&v.state),
            base: encode(&v.base),
            pending: encode(&v.pending),
            autofill: encode(&v.autofill),
        };
        let bytes = serde_json::to_vec(&record).map_err(|e| failed("write", &path, e))?;
        self.write(&path, &bytes)
    }

    async fn remove(&self, user_id: &str, vault_id: &str) -> Result<(), OvError> {
        let path = self.path(user_id, vault_id, "vault");
        if_found(fs::remove_file(&path)).map(|_| ()).map_err(|e| failed("remove", &path, e))
    }

    async fn list(&self, user_id: &str) -> Result<Vec<String>, OvError> {
        let dir = self.user_dir(user_id);
        let Some(files) = if_found(fs::read_dir(&dir)).map_err(|e| failed("list", &dir, e))? else {
            return Ok(Vec::new());
        };
        let mut ids = Vec::new();
        for file in files {
            let name = file.map_err(|e| failed("list", &dir, e))?.file_name();
            let id = name.to_str().and_then(|n| n.strip_suffix(".vault")).and_then(|n| hex::decode(n).ok());
            ids.extend(id.and_then(|b| String::from_utf8(b).ok()));
        }
        Ok(ids)
    }

    async fn load_meta(&self, user_id: &str, name: &str) -> Result<Option<Vec<u8>>, OvError> {
        self.read(&self.path(user_id, name, "meta"))
    }

    async fn save_meta(&self, user_id: &str, name: &str, value: &[u8]) -> Result<(), OvError> {
        self.write(&self.path(user_id, name, "meta"), value)
    }

    async fn clear_user(&self, user_id: &str) -> Result<(), OvError> {
        let dir = self.user_dir(user_id);
        if_found(fs::remove_dir_all(&dir)).map(|_| ()).map_err(|e| failed("remove", &dir, e))
    }
}
