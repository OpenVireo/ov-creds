//! Sign-in, status and sign-out against the core's in-memory servers. No network, no keychain.

mod common;

use common::{world, Script, EMAIL, PASSWORD};
use ov_core::OvErrorCode;

#[tokio::test]
async fn the_session_survives_the_process() {
    let w = world().await;
    assert_eq!(w.run().status().await.unwrap(), None);

    w.first_login().await;

    let status = w.run().status().await.unwrap().unwrap();
    assert_eq!((status.email.as_str(), status.issuer), (EMAIL, w.servers.issuer()));
    assert!(status.trusted && !status.offline);

    // The next run is signed in but locked: the keys went with the process.
    let account = w.run().account().await.unwrap().unwrap();
    assert!(account.is_signed_in() && !account.is_unlocked());
}

#[tokio::test]
async fn a_trusted_device_asks_only_for_the_password() {
    let w = world().await;
    w.first_login().await;
    assert_eq!(w.run().logout(false).await.unwrap().as_deref(), Some(EMAIL));
    assert_eq!(w.run().status().await.unwrap(), None);

    let again = Script::new(&[PASSWORD]);
    w.login(&again).await.unwrap();
    assert_eq!(again.asked(), ["Password"]);

    w.run().logout(true).await.unwrap();
    let forgotten = Script::new(&[&w.secret_key, PASSWORD]);
    w.login(&forgotten).await.unwrap();
    assert_eq!(forgotten.asked(), ["Secret Key (K1-...)", "Password"]);
}

#[tokio::test]
async fn a_wrong_password_changes_nothing() {
    let w = world().await;
    let e = w.login(&Script::new(&[&w.secret_key, "nope"])).await.unwrap_err();
    assert_eq!(e.code, OvErrorCode::Unauthorized);
    assert_eq!(w.run().status().await.unwrap(), None);
}

#[tokio::test]
async fn two_step_codes_can_be_retried() {
    let w = world().await;
    assert!(w.servers.set_totp_code(EMAIL, Some("123456")));
    let prompt = Script::new(&[&w.secret_key, PASSWORD, "000000", "123456"]);
    w.login(&prompt).await.unwrap();
    assert_eq!(
        prompt.asked()[2..],
        ["Two-step code", "That code isn't right. Try again.", "Two-step code"].map(String::from)
    );
    assert!(w.run().status().await.unwrap().is_some());
}

#[tokio::test]
async fn a_second_login_is_refused_while_signed_in() {
    let w = world().await;
    w.first_login().await;
    let e = w.login(&Script::new(&[])).await.unwrap_err();
    assert_eq!(e.code, OvErrorCode::Conflict);
}

#[tokio::test]
async fn status_works_offline() {
    let w = world().await;
    w.first_login().await;
    w.servers.set_offline(true);
    let status = w.run().status().await.unwrap().unwrap();
    assert!(status.offline);
    assert_eq!(status.email, EMAIL);
}

#[tokio::test]
async fn signing_out_works_offline() {
    let w = world().await;
    w.first_login().await;
    w.servers.set_offline(true);
    assert_eq!(w.run().logout(false).await.unwrap().as_deref(), Some(EMAIL));
    assert_eq!(w.run().status().await.unwrap(), None);
}

#[tokio::test]
async fn a_session_revoked_elsewhere_ends_here() {
    let w = world().await;
    w.first_login().await;
    let principal = format!("user:{}", w.servers.user_id(EMAIL).unwrap());
    w.servers.revoke_sessions(&principal);

    let e = w.run().status().await.unwrap_err();
    assert_eq!(e.code, OvErrorCode::SignedOut);
    assert_eq!(w.run().status().await.unwrap(), None);
    w.login(&Script::new(&[PASSWORD])).await.unwrap(); // the device is still trusted
}
