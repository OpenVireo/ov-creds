//! Sign-in, status and sign-out against the core's in-memory servers. No network, no keychain.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use ov_core::api::{CancelToken, ClientConfig, DeviceInfo, KdfOverrides, OvClient, Platform, RegisterInput};
use ov_core::host::Host;
use ov_core::{OvError, OvErrorCode};
use ov_creds::cache::FileCache;
use ov_creds::prompt::Prompt;
use ov_creds::session::Session;
use ov_testkit::servers::TestServers;
use ov_testkit::ManualClock;
use zeroize::Zeroizing;

const EMAIL: &str = "dev@example.com";
const PASSWORD: &str = "correct horse battery staple";

/// Answers the prompts in order and records the questions.
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<String>>,
}

impl Script {
    fn new(answers: &[&str]) -> Self {
        Script { answers: Mutex::new(answers.iter().map(|a| a.to_string()).collect()), ..Default::default() }
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Prompt for Script {
    fn ask(&self, question: &str) -> Result<String, OvError> {
        self.asked.lock().unwrap().push(question.to_owned());
        self.answers.lock().unwrap().pop_front().ok_or_else(|| OvError::new(OvErrorCode::Aborted, "no answer left"))
    }
    fn secret(&self, question: &str) -> Result<Zeroizing<String>, OvError> {
        self.ask(question).map(Zeroizing::new)
    }
    fn say(&self, line: &str) {
        self.asked.lock().unwrap().push(line.to_owned());
    }
}

struct World {
    servers: TestServers,
    secret_key: String,
    /// The laptop `ov-creds` runs on: one store and one cache, shared by every "run".
    laptop: Host,
    _dir: tempfile::TempDir,
}

/// Servers with one account, made on another device.
async fn world() -> World {
    let servers = TestServers::new(Arc::new(ManualClock::new(1_800_000_000_000)));
    let config = ClientConfig {
        device: DeviceInfo { id: None, name: "phone".into(), platform: Platform::Ios },
        offline: false,
        server: None,
    };
    let phone = OvClient::new(config, servers.host());
    let account = phone.connect(servers.issuer(), CancelToken::new()).await.unwrap();
    let new = account
        .register(
            RegisterInput {
                email: EMAIL.into(),
                password: PASSWORD.into(),
                kdf: Some(KdfOverrides { m: Some(19456), t: Some(2), p: Some(1) }), // the cheapest the core allows
                trust_device: true,
            },
            CancelToken::new(),
        )
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let laptop = Host { cache: Arc::new(FileCache::new(dir.path())), ..servers.host() };
    World { secret_key: String::from_utf8(new.secret_key).unwrap(), servers, laptop, _dir: dir }
}

impl World {
    /// A new `ov-creds` process on the same laptop.
    fn run(&self) -> Session {
        Session::new(self.laptop.clone())
    }
    async fn login(&self, prompt: &Script) -> Result<(), OvError> {
        self.run().login(&self.servers.issuer(), Some(EMAIL.into()), prompt).await.map(|_| ())
    }
    async fn first_login(&self) {
        self.login(&Script::new(&[&self.secret_key, PASSWORD])).await.unwrap();
    }
}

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
