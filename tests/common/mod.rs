//! What the tests share: the core's in-memory servers, a laptop, and somebody to answer the prompts.

#![allow(dead_code)] // each test file uses its own part of this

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

pub const EMAIL: &str = "dev@example.com";
pub const PASSWORD: &str = "correct horse battery staple";

/// Answers the prompts in order and records the questions.
#[derive(Default)]
pub struct Script {
    answers: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<String>>,
}

impl Script {
    pub fn new(answers: &[&str]) -> Self {
        Script { answers: Mutex::new(answers.iter().map(|a| a.to_string()).collect()), ..Default::default() }
    }
    pub fn asked(&self) -> Vec<String> {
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

pub struct World {
    pub servers: TestServers,
    pub secret_key: String,
    /// The laptop `ov-creds` runs on: one store and one cache, shared by every "run".
    pub laptop: Host,
    _dir: tempfile::TempDir,
}

/// Servers with one account, made on another device.
pub async fn world() -> World {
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
    pub fn run(&self) -> Session {
        Session::new(self.laptop.clone())
    }
    pub async fn login(&self, prompt: &Script) -> Result<(), OvError> {
        self.run().login(&self.servers.issuer(), Some(EMAIL.into()), prompt).await.map(|_| ())
    }
    pub async fn first_login(&self) {
        self.login(&Script::new(&[&self.secret_key, PASSWORD])).await.unwrap();
    }
}
