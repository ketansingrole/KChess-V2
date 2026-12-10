//! A core over a scratch profile and a local Lichess, with `Alice` signed in: the host's secret
//! store opens her stored login as written (`secrets.decrypt`).

use kchess_contracts::{CoreEvent, HostAsk, HostReply, HostRequest};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use kchess_core::net::Transport;
use kchess_core::{Config, Core, Host, Level, TestSwitches};
use kchess_core_store::store::games;
use serde_json::{Value, json};

/// The login `Alice` has, as Lichess sees it in `Authorization`.
pub const ALICE_LOGIN: &str = "Bearer lip_alice";

#[derive(Default)]
pub struct SignedIn {
    core: OnceLock<Weak<Core>>,
    pub logs: Mutex<Vec<String>>,
    pub events: Mutex<Vec<(String, Value)>>,
    /// The network the core sends through: `None` for the real one.
    transport: Option<Arc<dyn Transport>>,
    /// Plays the browser for a page the core opens; without it the page cannot open.
    pub browser: Mutex<Option<Box<dyn Fn(String) + Send + Sync>>>,
}

impl Host for SignedIn {
    fn transport(&self) -> Option<Arc<dyn Transport>> {
        self.transport.clone()
    }

    fn log(&self, _: Level, scope: &str, message: &str) {
        self.logs
            .lock()
            .unwrap()
            .push(format!("[{scope}] {message}"));
    }

    fn emit(&self, event: CoreEvent) {
        let (event, payload) = (event.name(), event.into_payload().unwrap());
        if event != "host:request" {
            self.events
                .lock()
                .unwrap()
                .push((event.to_string(), payload));
            return;
        }
        let Some(core) = self.core.get().and_then(Weak::upgrade) else {
            return;
        };
        let Ok(ask) = serde_json::from_value::<HostAsk>(payload) else {
            return;
        };
        let answer = match ask.request {
            // Sealing is the identity here, both ways.
            HostRequest::SecretsDecrypt(sealed) => HostReply::Value(json!(sealed)),
            HostRequest::SecretsEncrypt(plain) => HostReply::Value(json!(plain)),
            HostRequest::SecretsAvailable => HostReply::Value(json!(true)),
            HostRequest::OpenExternal(url) => match self.browser.lock().unwrap().as_ref() {
                Some(browser) => {
                    browser(url);
                    HostReply::done()
                }
                None => HostReply::Error("Not in this test.".into()),
            },
            _ => HostReply::Error("Not in this test.".into()),
        };
        tokio::spawn(async move {
            core.host_reply(ask.id, answer).unwrap();
        });
    }
}

pub struct Profile {
    pub core: Arc<Core>,
    pub host: Arc<SignedIn>,
    _dir: tempfile::TempDir,
}

impl Profile {
    /// Every event so far but the host requests, with its payload, in order.
    pub fn events(&self) -> Vec<(String, Value)> {
        self.host.events.lock().unwrap().clone()
    }

    /// Connects `name` too, with `login` stored as its login, before the core first looks.
    pub fn connect(&self, name: &str, login: &str) {
        self.core
            .database_for_tests()
            .write(|c| {
                games::add_account(c.db, name, true)?;
                games::import_token_ciphertext(c.db, Some(name), login)
            })
            .unwrap();
    }
}

/// Opens the core against the Lichess at `base` with `Alice` connected.
pub async fn open(base: &str) -> Profile {
    open_switched(TestSwitches {
        lichess_origin: Some(base.to_string()),
        ..TestSwitches::default()
    })
}

/// `open`, with Chess.com at `base` too.
pub async fn open_with_chesscom(base: &str) -> Profile {
    open_switched(TestSwitches {
        lichess_origin: Some(base.to_string()),
        chesscom_origin: Some(base.to_string()),
        ..TestSwitches::default()
    })
}

/// Opens the core with `Alice` connected to the Lichess `transport` answers for, at `origin`.
pub fn open_simulated(origin: &str, transport: Arc<dyn Transport>) -> Profile {
    let switches = TestSwitches {
        lichess_origin: Some(origin.to_string()),
        ..TestSwitches::default()
    };
    open_on(switches, Some(transport))
}

fn open_switched(switches: TestSwitches) -> Profile {
    open_on(switches, None)
}

fn open_on(switches: TestSwitches, transport: Option<Arc<dyn Transport>>) -> Profile {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(SignedIn {
        transport,
        ..SignedIn::default()
    });
    let config = Config {
        test: Some(switches),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, Arc::clone(&host) as Arc<dyn Host>).unwrap());
    host.core.set(Arc::downgrade(&core)).unwrap();
    core.database_for_tests()
        .write(|c| {
            games::add_account(c.db, "Alice", true)?;
            games::import_token_ciphertext(c.db, Some("Alice"), "lip_alice")
        })
        .unwrap();
    Profile {
        core,
        host,
        _dir: dir,
    }
}
