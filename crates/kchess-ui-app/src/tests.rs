//! What the crate's tests share: the log as a test reads it, and (`real-core`) a real core,
//! embedded, over a fresh profile. A page that needs no real core tests against a scripted one
//! (`crate::scripted`), which builds no core.

#[cfg(any(test, feature = "real-core"))]
use std::sync::Arc;

#[cfg(any(test, feature = "real-core"))]
use gpui_kit::{App, AppContext as _};
#[cfg(any(test, feature = "real-core"))]
use kchess_client::{CoreHandle, Hello, Mode, Options};

#[cfg(any(test, feature = "real-core"))]
use crate::core::{AppCore, CoreBridge, CoreEvents};

#[cfg(any(test, feature = "real-core"))]
/// The profile a test's core keeps, removed when the test ends.
pub struct TestCore {
    _profile: tempfile::TempDir,
}

#[cfg(any(test, feature = "real-core"))]
/// A core of the test's own, embedded over a fresh profile, as the app holds it
/// (`cx.global::<AppCore>()`).
pub fn start_core(cx: &mut App) -> TestCore {
    start_core_with_lichess(cx, None)
}

#[cfg(any(test, feature = "real-core"))]
/// `start_core`, with Lichess (its API and its puzzle database) at `origin`: a local stand-in.
pub(crate) fn start_core_with_lichess(cx: &mut App, origin: Option<String>) -> TestCore {
    open(cx, origin, false)
}

#[cfg(any(test, feature = "real-core"))]
/// `start_core_with_lichess`, whose events reach the app's views as in the app (`CoreEvents`),
/// such as the core's engine-help lock once its startup check ends. They arrive from the core's
/// threads, so only a test that waits in real time (`allow_parking`) takes them.
pub fn start_core_delivering(cx: &mut App, origin: Option<String>) -> TestCore {
    open(cx, origin, true)
}

#[cfg(any(test, feature = "real-core"))]
fn open(cx: &mut App, origin: Option<String>, deliver: bool) -> TestCore {
    if let Some(origin) = &origin {
        cx.set_global(crate::core::TestLichessOrigin(origin.clone()));
    }
    let (profile, bridge, events) = embedded(origin);
    let events = deliver.then(|| bridge.deliver(events));
    let core = AppCore {
        bridge: Arc::new(bridge),
        events: cx.new(|_| CoreEvents),
    };
    cx.set_global(core.clone());
    let Some(mut events) = events else {
        return TestCore { _profile: profile };
    };
    // The test core names no host capability, so it asks the host nothing to answer.
    cx.spawn(async move |cx| {
        while let Some(event) = events.recv().await {
            core.events.update(cx, |_, cx| cx.emit(event));
        }
    })
    .detach();
    TestCore { _profile: profile }
}

#[cfg(any(test, feature = "real-core"))]
/// A core embedded over a fresh profile, with Lichess at `origin`: the profile, the bridge the app
/// holds it by, and its events.
pub(crate) fn embedded(
    origin: Option<String>,
) -> (
    tempfile::TempDir,
    CoreBridge,
    tokio::sync::mpsc::UnboundedReceiver<crate::core::ClientEvent>,
) {
    let profile = tempfile::tempdir().expect("a profile");
    let runtime = kchess_client::core_runtime().expect("the core's runtime");
    let mut config = kchess_core::Config::new(profile.path().to_path_buf());
    config.test = origin.map(|origin| kchess_core::TestSwitches {
        lichess_origin: Some(origin),
        ..Default::default()
    });
    let options = Options {
        config,
        hello: Hello {
            kind: "test".into(),
            capabilities: Vec::new(),
        },
        mode: Mode::Embedded,
        embed: kchess_service::embed(),
        reconnect: false,
        log: Arc::new(|_, _, _| {}),
        answer: None,
    };
    let (handle, events) = runtime
        .block_on(CoreHandle::open(options))
        .expect("the core");
    (profile, CoreBridge::new(runtime, handle), events)
}

/// The process's log, started the first time in a folder of the tests' own: what has been
/// written to it so far. The log starts once a process, so a test counts the lines of its own
/// area that came after it began.
pub(crate) fn logged() -> String {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let dir = DIR.get_or_init(|| tempfile::tempdir().expect("a temporary folder"));
    crate::log::init(dir.path());
    crate::log::read().join("")
}

/// How many lines of the log are `area`'s (`[area] `).
pub fn logged_in(area: &str) -> usize {
    let marker = format!("[{area}] ");
    logged()
        .lines()
        .filter(|line| line.contains(&marker))
        .count()
}

/// How long `wait_in_real_time` waits before it fails the test: a ceiling for a condition that
/// never comes, not a pause.
const REAL_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Steps the app until `ready` holds, and says whether it did before `REAL_TIME_LIMIT`. A real
/// core answers on its own threads, so real time passes between looks (the test allows parking);
/// it returns at the first look `ready` holds.
pub fn stepped_until(
    cx: &mut gpui_kit::TestAppContext,
    mut ready: impl FnMut(&mut gpui_kit::TestAppContext) -> bool,
) -> bool {
    let started = std::time::Instant::now();
    loop {
        cx.run_until_parked();
        if ready(cx) {
            return true;
        }
        if started.elapsed() > REAL_TIME_LIMIT {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// `stepped_until`, failing the test, naming `what`, when `ready` never holds.
pub fn wait_in_real_time(
    cx: &mut gpui_kit::TestAppContext,
    what: &str,
    ready: impl FnMut(&mut gpui_kit::TestAppContext) -> bool,
) {
    assert!(
        stepped_until(cx, ready),
        "timed out after {REAL_TIME_LIMIT:?} waiting for {what}"
    );
}

/// Open a window holding the view `build` makes, as the app opens one, and return it once open:
/// GPUI opens windows on a later turn of the loop, which this runs.
pub fn open_window<V: gpui_kit::Render>(
    cx: &mut gpui_kit::TestAppContext,
    options: gpui_kit::WindowOptions,
    build: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::Entity<V> + 'static,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<V>) {
    let opening = cx.update(|cx| gpui_kit::open_window(options, cx, build));
    cx.run_until_parked();
    let mut opening = std::pin::pin!(opening);
    let polled = std::future::Future::poll(
        opening.as_mut(),
        &mut std::task::Context::from_waker(std::task::Waker::noop()),
    );
    match polled {
        std::task::Poll::Ready(opened) => opened.expect("a window"),
        std::task::Poll::Pending => panic!("the window did not open"),
    }
}
