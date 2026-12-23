//! The git credential protocol: `key=value` lines on stdin and stdout, ended by a blank line.
//! See `git help credential` and `git help gitcredentials`.

use std::io::{BufRead, Write};

use ov_core::{OvError, OvErrorCode};
use zeroize::Zeroizing;

use crate::creds::{Credential, Creds};
use crate::prompt::Prompt;
use crate::session::Session;

/// We send this along with a credential, and git sends it back when it reports how that went.
const FROM_VAULT: &str = "openvireo:from-vault";

/// What git tells us. It may send keys we don't know, and we ignore those.
#[derive(Default)]
pub struct Request {
    protocol: Option<String>,
    host: Option<String>,
    username: Option<String>,
    password: Option<Zeroizing<String>>,
    /// This git understands `state[]` (2.46 and later).
    can_keep_state: bool,
    /// The credential is one we gave git a moment ago.
    from_vault: bool,
}

impl Request {
    pub fn read(input: impl BufRead) -> Result<Request, OvError> {
        let mut request = Request::default();
        for line in input.lines() {
            let line = Zeroizing::new(line.map_err(|e| OvError::internal(format!("can't read from git: {e}")))?);
            if line.is_empty() {
                break;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            match key {
                "protocol" => request.protocol = Some(value.to_owned()),
                "host" => request.host = Some(value.to_owned()),
                "username" => request.username = Some(value.to_owned()),
                "password" => request.password = Some(Zeroizing::new(value.to_owned())),
                "capability[]" if value == "state" => request.can_keep_state = true,
                "state[]" if value == FROM_VAULT => request.from_vault = true,
                _ => {}
            }
        }
        Ok(request)
    }

    /// `https://github.com`. `None` without a host, as when git asks for a certificate's password.
    fn url(&self) -> Option<String> {
        let (protocol, host) = (self.protocol.as_deref()?, self.host.as_deref()?);
        (!host.is_empty()).then(|| format!("{protocol}://{host}"))
    }
}

/// Runs one operation: `get`, `store` or `erase`.
pub async fn run(
    operation: &str,
    vault: Option<&str>,
    input: impl BufRead,
    output: &mut impl Write,
    session: &Session,
    prompt: &dyn Prompt,
) -> Result<(), OvError> {
    let request = Request::read(input)?;
    let Some(url) = request.url() else { return Ok(()) };
    let username = request.username.as_deref();
    match operation {
        "get" => {
            let creds = Creds::open(&session.unlock(prompt).await?, "git", vault).await?;
            if let Some(credential) = creds.get(&url, username)? {
                answer(output, &credential, request.can_keep_state)?;
            }
        }
        // Git stores every credential that works, including the ones it got from us.
        "store" if request.from_vault => {}
        "store" => {
            let (Some(username), Some(password)) = (request.username, request.password) else { return Ok(()) };
            let creds = Creds::open(&session.unlock(prompt).await?, "git", vault).await?;
            creds.store(&Credential { url, username, password }).await?;
        }
        "erase" => {
            let creds = Creds::open(&session.unlock(prompt).await?, "git", vault).await?;
            creds.erase(&url, username, request.password.as_ref().map(|p| p.as_str())).await?;
        }
        _ => {} // git may add operations, and asks helpers to ignore the ones they don't know
    }
    Ok(())
}

fn answer(output: &mut impl Write, c: &Credential, can_keep_state: bool) -> Result<(), OvError> {
    // A line break in a value would let it add lines of its own, such as another host.
    if [c.username.as_str(), c.password.as_str()].iter().any(|v| v.contains(['\n', '\r', '\0'])) {
        let message = format!("the entry for {} has a line break in its username or password", c.url);
        return Err(OvError::new(OvErrorCode::InvalidRequest, message));
    }
    let mut reply = Zeroizing::new(String::new());
    if can_keep_state {
        reply.push_str(&format!("capability[]=state\nstate[]={FROM_VAULT}\n"));
    }
    for part in ["username=", &c.username, "\npassword=", &c.password, "\n\n"] {
        reply.push_str(part);
    }
    output
        .write_all(reply.as_bytes())
        .and_then(|()| output.flush())
        .map_err(|e| OvError::internal(format!("can't answer git: {e}")))
}
