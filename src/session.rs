//! Signing in, signing out, and finding the session again on the next run.

use ov_core::api::{Account, CancelToken, ClientConfig, DeviceInfo, LoginInput, LoginStep, OvClient, Platform};
use ov_core::host::Host;
use ov_core::{OvError, OvErrorCode};
use zeroize::Zeroize;

use crate::prompt::Prompt;

/// The hosted account server. `ov-creds login --issuer <url>` picks another one.
pub const DEFAULT_ISSUER: &str = "https://accounts.openvireo.com";

/// Where we note which server we signed in to. It isn't a secret, but it belongs with the session.
const ISSUER_KEY: &str = "ov-creds:issuer";

/// What `ov-creds status` prints.
#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    pub email: String,
    pub issuer: String,
    /// This device keeps the Secret Key, so signing in again takes only the password.
    pub trusted: bool,
    /// The server couldn't be reached, so nobody has checked that the session still stands.
    pub offline: bool,
}

/// Our handle on the core, for one account on this device.
pub struct Session {
    host: Host,
    client: OvClient,
}

impl Session {
    pub fn new(host: Host) -> Self {
        let config = ClientConfig {
            device: DeviceInfo { id: None, name: "ov-creds".into(), platform: Platform::Cli },
            offline: true, // keep the offline cache
            server: None,
        };
        Session { client: OvClient::new(config, host.clone()), host }
    }

    /// The account from an earlier run, still locked, or `None` when nobody is signed in.
    pub async fn account(&self) -> Result<Option<Account>, OvError> {
        let Some(issuer) = self.host.store.get(ISSUER_KEY).await? else { return Ok(None) };
        let issuer = String::from_utf8_lossy(&issuer).into_owned();
        let account = self.client.connect(issuer, CancelToken::new()).await?;
        Ok(account.is_signed_in().then_some(account))
    }

    pub async fn login(&self, issuer: &str, email: Option<String>, prompt: &dyn Prompt) -> Result<Account, OvError> {
        if let Some(account) = self.account().await? {
            // A session the server has ended clears itself here, and we carry on.
            let _ = account.verify_session(CancelToken::new()).await;
            if let Some(email) = account.email() {
                let message = format!("already signed in as {email}; run `ov-creds logout` first");
                return Err(OvError::new(OvErrorCode::Conflict, message));
            }
        }

        let account = self.client.connect(issuer.to_owned(), CancelToken::new()).await?;
        let email = match email {
            Some(email) => email,
            None => prompt.ask("Email")?,
        };
        let secret_key = match account.has_secret_key(email.clone()).await? {
            true => None, // this device is trusted: the core finds the key in the store
            false => Some(prompt.secret("Secret Key (K1-...)")?.trim().as_bytes().to_vec()),
        };
        let password = prompt.secret("Password")?.as_bytes().to_vec();

        let input = LoginInput { email, password, secret_key, totp: None, trust_device: true };
        let mut step = account.login(input, CancelToken::new()).await?;
        loop {
            match step {
                LoginStep::Unlocked(mut unlocked) => {
                    unlocked.auk.zeroize(); // for biometric unlock, which we don't offer
                    break;
                }
                LoginStep::NeedsTotp(challenge) => {
                    let code = prompt.ask("Two-step code")?;
                    step = match account.submit_totp(challenge.clone(), code, CancelToken::new()).await {
                        Err(e) if e.code == OvErrorCode::InvalidMfa => {
                            prompt.say("That code isn't right. Try again.");
                            LoginStep::NeedsTotp(challenge)
                        }
                        result => result?,
                    };
                }
            }
        }
        self.host.store.set(ISSUER_KEY, issuer.as_bytes()).await?;
        Ok(account)
    }

    /// The signed-in account with its keys in memory, so that its vaults can be opened.
    pub async fn unlock(&self, prompt: &dyn Prompt) -> Result<Account, OvError> {
        let Some(account) = self.account().await? else {
            return Err(OvError::new(OvErrorCode::SignedOut, "not signed in; run `ov-creds login` first"));
        };
        let question = format!("OpenVireo password for {}", account.email().unwrap_or_default());
        let mut tries = 3;
        loop {
            let password = prompt.secret(&question)?.as_bytes().to_vec();
            tries -= 1;
            match account.unlock(password, None, CancelToken::new()).await {
                Ok(mut unlocked) => {
                    unlocked.auk.zeroize();
                    return Ok(account);
                }
                Err(e) if e.code == OvErrorCode::Unauthorized && tries > 0 => {
                    prompt.say("That password isn't right. Try again.");
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Who is signed in, checked with the server when it can be reached.
    pub async fn status(&self) -> Result<Option<Status>, OvError> {
        let Some(account) = self.account().await? else { return Ok(None) };
        account.verify_session(CancelToken::new()).await.map_err(|e| match e.code {
            OvErrorCode::SignedOut => {
                OvError::new(e.code, "the server ended this session; run `ov-creds login` to sign in again")
            }
            _ => e,
        })?;
        let Some(session) = account.stored_session().await? else { return Ok(None) };
        Ok(Some(Status {
            trusted: account.has_secret_key(session.email.clone()).await?,
            offline: account.is_offline(),
            email: session.email,
            issuer: session.issuer,
        }))
    }

    /// Signs out and returns the email that was signed in. With `forget_device`, the next sign-in
    /// needs the Secret Key again.
    pub async fn logout(&self, forget_device: bool) -> Result<Option<String>, OvError> {
        let Some(account) = self.account().await? else { return Ok(None) };
        let email = account.email();
        account.sign_out(forget_device, CancelToken::new()).await?;
        self.host.store.delete(ISSUER_KEY).await?;
        Ok(email)
    }
}
