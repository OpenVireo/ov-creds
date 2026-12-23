//! `ov-creds setup git`: tells git to use our helper.

use std::process::Command;

use ov_core::{OvError, OvErrorCode};

/// Adds our helper to the user's git configuration. Returns `false` if it was already there.
pub fn git(vault: Option<&str>) -> Result<bool, OvError> {
    // The `!` makes git run the rest with a shell, followed by the operation. So quote the name.
    let helper = match vault {
        None => "!ov-creds git-credential".to_owned(),
        Some(name) => format!("!ov-creds git-credential --vault '{}'", name.replace('\'', r"'\''")),
    };
    let helpers = git_config(&["--get-all", "credential.helper"])?;
    if helpers.lines().collect::<Vec<_>>().ends_with(&["", &helper]) {
        return Ok(false);
    }
    // Git asks every helper it has. An empty one clears the list, so that it asks only ours.
    git_config(&["--add", "credential.helper", ""])?;
    git_config(&["--add", "credential.helper", &helper])?;
    Ok(true)
}

/// Helpers set for one site, such as `credential.https://github.com.helper`. Git may ask these too.
pub fn site_helpers() -> Result<Vec<String>, OvError> {
    let keys = git_config(&["--name-only", "--get-regexp", r"^credential\..+\.helper$"])?;
    let mut keys: Vec<String> = keys.lines().map(str::to_owned).collect();
    keys.dedup();
    Ok(keys)
}

fn git_config(args: &[&str]) -> Result<String, OvError> {
    let failed = |why: String| OvError::new(OvErrorCode::Internal, format!("can't run git config: {why}"));
    let out =
        Command::new("git").args(["config", "--global"]).args(args).output().map_err(|e| failed(e.to_string()))?;
    match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Some(1) => Ok(String::new()), // nothing is set
        _ => Err(failed(String::from_utf8_lossy(&out.stderr).trim().to_owned())),
    }
}
