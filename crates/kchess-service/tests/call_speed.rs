//! How long a cheap call takes on a core embedded in the frontend's process, made as a frontend
//! makes it (`CoreHandle::request`). Not part of `check`; it prints the figures:
//! `cargo test --release -p kchess-service --test call_speed -- --ignored --nocapture`

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use kchess_contracts::calls::{self, CoreCall};
use kchess_core::Config;
use kchess_service::{CoreHandle, Hello, Mode, Options};

const CALLS: u32 = 20_000;

async fn time<C: CoreCall + Clone + Send + 'static>(core: &CoreHandle, call: C) -> Duration
where
    C::Answer: Send,
{
    for _ in 0..CALLS / 10 {
        core.request(call.clone()).await.expect("warm-up call");
    }
    let started = Instant::now();
    for _ in 0..CALLS {
        core.request(call.clone()).await.expect("call");
    }
    started.elapsed() / CALLS
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "prints figures; run by hand"]
async fn a_cheap_embedded_call() {
    let profile = tempfile::tempdir().expect("profile");
    let (core, _events) = CoreHandle::open(Options {
        config: Config::new(profile.path().to_path_buf()),
        hello: Hello {
            kind: "cli".into(),
            capabilities: Vec::new(),
        },
        mode: Mode::Embedded,
        embed: kchess_service::embed(),
        reconnect: false,
        log: Arc::new(|_, _, _| {}),
        answer: None,
    })
    .await
    .expect("an embedded core");
    let assistance = time(&core, calls::AssistanceStatus {}).await;
    let settings = time(&core, calls::DesktopSettings {}).await;
    let preferences = time(&core, calls::ViewPreferences {}).await;
    println!("assistanceStatus: {assistance:?} per call");
    println!("desktopSettings:  {settings:?} per call");
    println!("viewPreferences:  {preferences:?} per call");
    core.close().await;
}
