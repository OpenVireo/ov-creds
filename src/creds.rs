//! Credentials as ordinary vault entries, so every OpenVireo app can show and edit them.

use ov_core::api::{Account, CancelToken, EntryInput, EntryRecord, FieldInput, SyncOptions, Vault, VaultRole};
use ov_core::{OvError, OvErrorCode};
use zeroize::Zeroizing;

/// The group new entries go in.
const GROUP: &str = "Dev Credentials";

/// The custom field that marks an entry as ours. An entry without it is never used, so a website
/// login that happens to be in the same vault can't be handed to git.
const KIND: &str = "ov-creds.kind";

pub struct Credential {
    /// `https://github.com`
    pub url: String,
    pub username: String,
    pub password: Zeroizing<String>,
}

/// The credentials of one kind (`git`, and later `docker`) in one vault.
pub struct Creds {
    vault: Vault,
    kind: &'static str,
}

impl Creds {
    /// Opens the personal vault called `name`, or the first personal vault.
    pub async fn open(account: &Account, kind: &'static str, name: Option<&str>) -> Result<Creds, OvError> {
        let vaults = account.vaults(CancelToken::new()).await?;
        let info = vaults
            .into_iter()
            .filter(|v| v.org_id.is_none() && v.role != VaultRole::Read)
            .find(|v| name.is_none_or(|name| v.name == name))
            .ok_or_else(|| {
                let which = name.map_or("no personal vault".into(), |n| format!("no personal vault called \"{n}\""));
                OvError::new(OvErrorCode::NotFound, format!("this account has {which}"))
            })?;
        let vault = account.open_vault(info.id, CancelToken::new()).await?;
        Ok(Creds { vault, kind })
    }

    /// The credential for `url`, for `username` if the caller asks for one.
    pub fn get(&self, url: &str, username: Option<&str>) -> Result<Option<Credential>, OvError> {
        Ok(self.find(url, username)?.map(|entry| Credential {
            url: url.to_owned(),
            username: text(&entry, "UserName").to_string(),
            password: text(&entry, "Password"),
        }))
    }

    /// Adds a credential, or updates the password of the one we have for this URL and username.
    pub async fn store(&self, c: &Credential) -> Result<(), OvError> {
        match self.find(&c.url, Some(&c.username))? {
            Some(entry) if text(&entry, "Password") == c.password => return Ok(()),
            Some(entry) => {
                let input = EntryInput { fields: vec![field("Password", &c.password)], ..Default::default() };
                self.vault.edit_entry(entry.id, input)?; // the old password goes to the entry's history
            }
            None => {
                let host = c.url.split_once("://").map_or(c.url.as_str(), |(_, host)| host);
                let fields = vec![
                    field("Title", &format!("{host} ({})", c.username)),
                    field("URL", &c.url),
                    field("UserName", &c.username),
                    field("Password", &c.password),
                    FieldInput { protected: Some(false), ..field(KIND, self.kind) },
                ];
                let group = self.vault.ensure_group(GROUP.into())?;
                self.vault.add_entry(group, EntryInput { fields, ..Default::default() })?;
            }
        }
        self.sync().await
    }

    /// Moves a credential to the Recycle Bin, unless its password isn't the one that was refused.
    pub async fn erase(&self, url: &str, username: Option<&str>, refused: Option<&str>) -> Result<(), OvError> {
        let Some(entry) = self.find(url, username)? else { return Ok(()) };
        if refused.is_some_and(|refused| *text(&entry, "Password") != refused) {
            return Ok(()); // somebody has already replaced it
        }
        self.vault.delete_entry(entry.id)?;
        self.sync().await
    }

    fn find(&self, url: &str, username: Option<&str>) -> Result<Option<EntryRecord>, OvError> {
        for summary in self.vault.entries(false) {
            let same_url = summary.url.trim_end_matches('/').eq_ignore_ascii_case(url);
            if same_url && username.is_none_or(|name| summary.username == name) {
                let entry = self.vault.entry(summary.id)?;
                if *text(&entry, KIND) == self.kind {
                    return Ok(Some(entry));
                }
            }
        }
        Ok(None)
    }

    async fn sync(&self) -> Result<(), OvError> {
        match self.vault.sync(SyncOptions::default(), CancelToken::new()).await {
            // The edit is kept on this device, encrypted, and goes up with the next sync.
            Err(e) if e.code == OvErrorCode::NetworkError => Ok(()),
            result => result.map(|_| ()),
        }
    }
}

fn field(name: &str, value: &str) -> FieldInput {
    FieldInput { name: name.into(), value: value.as_bytes().to_vec(), protected: None }
}

/// A field's value, or an empty string if the entry doesn't have it.
fn text(entry: &EntryRecord, name: &str) -> Zeroizing<String> {
    let value = entry.fields.iter().find(|f| f.name == name).map(|f| String::from_utf8_lossy(&f.value));
    Zeroizing::new(value.unwrap_or_default().into_owned())
}
