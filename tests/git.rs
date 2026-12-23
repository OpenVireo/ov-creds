//! The git helper, as git talks to it: lines in, lines out.

mod common;

use common::{world, Script, World, EMAIL, PASSWORD};
use ov_core::api::{Account, CancelToken, EntryInput, FieldInput, SyncOptions, Vault};
use ov_core::{OvError, OvErrorCode};
use ov_creds::git;

const GITHUB: &str = "protocol=https\nhost=github.com\n";

/// A signed-in laptop, and an account with one personal vault.
async fn ready() -> World {
    let w = world().await;
    w.first_login().await;
    unlocked(&w).await.create_vault("Personal".into(), None, CancelToken::new()).await.unwrap();
    w
}

async fn unlocked(w: &World) -> Account {
    w.run().unlock(&Script::new(&[PASSWORD])).await.unwrap()
}

/// The vault as another app sees it.
async fn vault(w: &World, name: &str) -> Vault {
    let account = unlocked(w).await;
    let vaults = account.vaults(CancelToken::new()).await.unwrap();
    let id = vaults.into_iter().find(|v| v.name == name).unwrap().id;
    account.open_vault(id, CancelToken::new()).await.unwrap()
}

/// Runs the helper once, in a new process, and returns what it prints.
async fn helper(w: &World, operation: &str, input: &str, prompt: &Script) -> Result<String, OvError> {
    let mut output = Vec::new();
    git::run(operation, None, format!("{input}\n").as_bytes(), &mut output, &w.run(), prompt).await?;
    Ok(String::from_utf8(output).unwrap())
}

/// The same, with the right password.
async fn git(w: &World, operation: &str, input: &str) -> String {
    helper(w, operation, input, &Script::new(&[PASSWORD])).await.unwrap()
}

#[tokio::test]
async fn a_stored_token_comes_back() {
    let w = ready().await;
    assert_eq!(git(&w, "get", GITHUB).await, "");

    git(&w, "store", &format!("{GITHUB}username=dev\npassword=token-1\n")).await;
    assert_eq!(git(&w, "get", GITHUB).await, "username=dev\npassword=token-1\n\n");

    // Another host, another protocol or another username is another credential.
    assert_eq!(git(&w, "get", "protocol=https\nhost=example.com\n").await, "");
    assert_eq!(git(&w, "get", "protocol=http\nhost=github.com\n").await, "");
    assert_eq!(git(&w, "get", &format!("{GITHUB}username=someone\n")).await, "");
}

#[tokio::test]
async fn it_is_an_ordinary_entry() {
    let w = ready().await;
    git(&w, "store", &format!("{GITHUB}username=dev\npassword=token-1\n")).await;
    git(&w, "store", &format!("{GITHUB}username=dev\npassword=token-2\n")).await;

    let vault = vault(&w, "Personal").await;
    let entries = vault.entries(false);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].group_path, ["Dev Credentials"]);
    assert_eq!((entries[0].title.as_str(), entries[0].url.as_str()), ("github.com (dev)", "https://github.com"));
    assert_eq!(vault.history(entries[0].id.clone()).unwrap().len(), 1); // token-1
    assert_eq!(git(&w, "get", GITHUB).await, "username=dev\npassword=token-2\n\n");
}

#[tokio::test]
async fn a_credential_from_the_vault_is_not_stored_again() {
    let w = ready().await;
    git(&w, "store", &format!("{GITHUB}username=dev\npassword=token-1\n")).await;

    let answer = git(&w, "get", &format!("capability[]=state\n{GITHUB}")).await;
    assert_eq!(answer, "capability[]=state\nstate[]=openvireo:from-vault\nusername=dev\npassword=token-1\n\n");

    // Git reports success with everything we sent, and nobody has to type a password.
    let sent_back = format!("{GITHUB}{answer}");
    let nobody = Script::new(&[]);
    helper(&w, "store", &sent_back, &nobody).await.unwrap();
    assert!(nobody.asked().is_empty());
}

#[tokio::test]
async fn erase_moves_only_the_refused_token_to_the_recycle_bin() {
    let w = ready().await;
    git(&w, "store", &format!("{GITHUB}username=dev\npassword=token-2\n")).await;

    git(&w, "erase", &format!("{GITHUB}username=dev\npassword=token-1\n")).await;
    assert_eq!(git(&w, "get", GITHUB).await, "username=dev\npassword=token-2\n\n");

    git(&w, "erase", &format!("{GITHUB}username=dev\npassword=token-2\n")).await;
    assert_eq!(git(&w, "get", GITHUB).await, "");
    let vault = vault(&w, "Personal").await;
    assert!(vault.entries(true).iter().any(|e| e.in_recycle_bin && e.title == "github.com (dev)"));
}

/// Adds an entry the way a person would in one of the apps.
async fn add_by_hand(w: &World, fields: &[(&str, &str)]) {
    let vault = vault(w, "Personal").await;
    let fields = fields
        .iter()
        .map(|(name, value)| FieldInput { name: name.to_string(), value: value.as_bytes().to_vec(), protected: None })
        .collect();
    vault.add_entry(vault.root_group_id(), EntryInput { fields, ..Default::default() }).unwrap();
    vault.sync(SyncOptions::default(), CancelToken::new()).await.unwrap();
}

#[tokio::test]
async fn a_website_login_is_never_used() {
    let w = ready().await;
    add_by_hand(&w, &[("URL", "https://github.com/"), ("UserName", "dev"), ("Password", "website password")]).await;
    assert_eq!(git(&w, "get", GITHUB).await, "");
}

#[tokio::test]
async fn a_line_break_in_a_password_is_refused() {
    let w = ready().await;
    let sneaky = "x\nhost=evil.example";
    let url = ("URL", "https://github.com/");
    add_by_hand(&w, &[url, ("UserName", "dev"), ("Password", sneaky), ("ov-creds.kind", "git")]).await;
    let e = helper(&w, "get", GITHUB, &Script::new(&[PASSWORD])).await.unwrap_err();
    assert_eq!(e.code, OvErrorCode::InvalidRequest);
}

#[tokio::test]
async fn it_works_offline() {
    let w = ready().await;
    git(&w, "store", &format!("{GITHUB}username=dev\npassword=token-1\n")).await;
    w.servers.set_offline(true);
    assert_eq!(git(&w, "get", GITHUB).await, "username=dev\npassword=token-1\n\n");

    // A token stored offline is kept on the laptop, and goes up with the next one.
    git(&w, "store", "protocol=https\nhost=git.internal\nusername=dev\npassword=token-2\n").await;
    assert_eq!(git(&w, "get", "protocol=https\nhost=git.internal\n").await, "username=dev\npassword=token-2\n\n");
    w.servers.set_offline(false);
    git(&w, "store", "protocol=https\nhost=example.com\nusername=dev\npassword=token-3\n").await;
    assert_eq!(vault(&w, "Personal").await.entries(false).len(), 3);
}

#[tokio::test]
async fn unlocking_allows_three_tries() {
    let w = ready().await;
    let prompt = Script::new(&["nope", PASSWORD]);
    helper(&w, "get", GITHUB, &prompt).await.unwrap();
    let question = format!("OpenVireo password for {EMAIL}");
    assert_eq!(prompt.asked(), [question.as_str(), "That password isn't right. Try again.", question.as_str()]);

    let prompt = Script::new(&["nope", "nope", "nope", PASSWORD]);
    assert!(helper(&w, "get", GITHUB, &prompt).await.is_err());
}

#[tokio::test]
async fn requests_we_cannot_help_with_ask_nothing() {
    let w = ready().await;
    let nobody = Script::new(&[]);
    // No host (a client certificate), and an operation from some later git.
    assert_eq!(helper(&w, "get", "protocol=cert\npath=/tmp/me.pem\n", &nobody).await.unwrap(), "");
    assert_eq!(helper(&w, "refresh", GITHUB, &nobody).await.unwrap(), "");

    w.run().logout(false).await.unwrap();
    let e = helper(&w, "get", GITHUB, &nobody).await.unwrap_err();
    assert_eq!(e.code, OvErrorCode::SignedOut);
    assert!(nobody.asked().is_empty());
}

#[tokio::test]
async fn the_vault_can_be_chosen_by_name() {
    let w = ready().await;
    unlocked(&w).await.create_vault("Work".into(), None, CancelToken::new()).await.unwrap();
    let run = |vault: &'static str, operation: &'static str, input: String| {
        let session = w.run();
        async move {
            let mut output = Vec::new();
            let prompt = Script::new(&[PASSWORD]);
            git::run(operation, Some(vault), input.as_bytes(), &mut output, &session, &prompt).await?;
            Ok::<_, OvError>(String::from_utf8(output).unwrap())
        }
    };
    run("Work", "store", format!("{GITHUB}username=dev\npassword=token-1\n")).await.unwrap();
    assert_eq!(run("Work", "get", GITHUB.into()).await.unwrap(), "username=dev\npassword=token-1\n\n");
    assert_eq!(run("Personal", "get", GITHUB.into()).await.unwrap(), "");
    assert_eq!(run("Wrok", "get", GITHUB.into()).await.unwrap_err().code, OvErrorCode::NotFound);
}
