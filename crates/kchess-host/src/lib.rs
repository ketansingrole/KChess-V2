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

use kchess_hack as _;

pub mod config;
pub mod disk;
pub mod env;
pub mod http;
mod redact;

pub use redact::redact;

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

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn app_store() -> bool {
    cfg!(target_os = "macos") && env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
}

pub const fn dev_overrides() -> bool {
    !cfg!(feature = "packaged")
}

pub fn dev_override(name: &str) -> Option<std::ffi::OsString> {
    if !dev_overrides() {
        return None;
    }
    env::var_os(name).filter(|value| !value.is_empty())
}

pub const NOT_A_WEB_PAGE: &str = "Only web addresses open in the browser.";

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

    #[test]
    fn now_is_milliseconds_since_the_epoch() {
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let now = u128::try_from(now_ms()).unwrap();
        assert!(now >= before && now < before + 60_000, "{now} vs {before}");
    }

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
