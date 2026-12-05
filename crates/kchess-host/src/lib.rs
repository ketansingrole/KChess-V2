//! What the core and its frontends read alike of the process they run in. Frontends name this
//! crate rather than `kchess-core` for it (tooling/xtask/src/boundaries.rs).

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod config;
pub mod disk;
pub mod env;
pub mod http;
mod redact;

pub use redact::redact;

/// `thread 'name' panicked at file:line: message`, as Rust's default hook words a panic.
pub fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("Box<dyn Any>");
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("<unnamed>");
    match info.location() {
        Some(at) => format!(
            "thread '{name}' panicked at {}:{}: {message}",
            at.file(),
            at.line()
        ),
        None => format!("thread '{name}' panicked: {message}"),
    }
}

/// The wall clock: milliseconds since the Unix epoch; 0 for a clock set before it. What the core
/// saves and what a frontend shows as "how long ago" read it here. Deadlines and elapsed times
/// are measured on a monotonic clock instead (`kchess_core_base::time`).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The value behind `mutex`, even when a holder panicked. Google's Rust style guide says never to
/// reach inside a poisoned mutex; KChess does on purpose. A panic in spawned work is logged and
/// reported as a failure and the process keeps serving, so a lock that every later request shares
/// (the Lichess counters, an engine's pipes, the online state, a frontend's connection) must not
/// fail them all. Every holder leaves its data whole between statements, so what a panic leaves is
/// usable.
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether this is the Mac App Store's KChess. Only that build runs in the App Sandbox, which
/// sets `APP_SANDBOX_CONTAINER_ID` for the app and every program it starts. The App Store updates
/// it and forbids downloading programs, so its updater and the Stockfish download stay off.
pub fn app_store() -> bool {
    cfg!(target_os = "macos") && env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
}

/// Whether this build honours the development overrides: the test switches (`Config::test`), and
/// the frontends' `KCHESS_ENGINE_PATH`, `KCHESS_VARIANT_ENGINE_PATH`, `KCHESS_VOICE_HELPER`,
/// `KCHESS_SERVICE_BINARY`, `KCHESS_CORE_MODE`, `KCHESS_RUNTIME_DIR` and `KCHESS_UPDATE_FEED`,
/// and the programs `cargo xtask` built in this repository's `target` folder. A packaged build
/// (`cargo xtask package` builds with the `packaged` feature) never does, so software that can
/// set the user's environment cannot make a signed KChess start its programs or send its logins
/// elsewhere.
pub const fn dev_overrides() -> bool {
    !cfg!(feature = "packaged")
}

/// The development override `name` (see `dev_overrides`), when this build honours it and it is
/// set to something.
pub fn dev_override(name: &str) -> Option<std::ffi::OsString> {
    if !dev_overrides() {
        return None;
    }
    env::var_os(name).filter(|value| !value.is_empty())
}

/// Why a frontend refused to open a link (`opens_in_browser`).
pub const NOT_A_WEB_PAGE: &str = "Only web addresses open in the browser.";

/// Whether a frontend may open `url` for `openExternal`: any `https://` page, or a plain-http
/// page on this machine's loopback address (`127.0.0.1`, as the test servers listen). The URL is
/// parsed, so `http://127.0.0.1.example.com/` or `http://127.0.0.1@example.com/` is not local,
/// and nothing with a login in it opens.
pub fn opens_in_browser(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    match parsed.scheme() {
        "https" => parsed.host_str().is_some(),
        "http" => parsed.host_str() == Some("127.0.0.1"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock reads milliseconds since the epoch, as the system clock does.
    #[test]
    fn now_is_milliseconds_since_the_epoch() {
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let now = u128::try_from(now_ms()).unwrap();
        assert!(now >= before && now < before + 60_000, "{now} vs {before}");
    }

    /// Only a Mac build in the App Sandbox, which names its container, is the App Store's.
    #[test]
    fn only_a_sandboxed_mac_build_is_the_app_stores() {
        env::set("APP_SANDBOX_CONTAINER_ID", "com.kchess.app");
        let sandboxed = app_store();
        env::unset("APP_SANDBOX_CONTAINER_ID");
        let plain = app_store();
        env::reset("APP_SANDBOX_CONTAINER_ID");
        assert_eq!(sandboxed, cfg!(target_os = "macos"));
        assert!(!plain);
    }

    #[test]
    fn only_web_pages_and_this_machine_open() {
        assert!(opens_in_browser("https://lichess.org/oauth?state=x"));
        assert!(opens_in_browser("http://127.0.0.1:8123/callback"));
        for refused in [
            "http://127.0.0.1.evil.example/",
            "http://127.0.0.1@evil.example/",
            "https://user:pass@lichess.org/",
            "http://lichess.org/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "-https://lichess.org",
            "",
        ] {
            assert!(!opens_in_browser(refused), "{refused}");
        }
    }

    #[test]
    fn an_empty_override_is_none() {
        let name = "KCHESS_HOST_UNIT_TEST";
        env::set(name, "");
        assert_eq!(dev_override(name), None);
        env::set(name, "x");
        assert_eq!(
            dev_override(name).as_deref(),
            dev_overrides().then_some(std::ffi::OsStr::new("x"))
        );
        env::reset(name);
    }
}
