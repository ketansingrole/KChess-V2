use std::time::Duration;

pub const UNTIL_LIMIT: Duration = Duration::from_secs(30);

pub async fn until(what: &str, mut check: impl FnMut() -> bool) {
    wait_until(UNTIL_LIMIT, what, || check().then_some(())).await;
}

pub async fn wait_until<T>(
    timeout: Duration,
    what: &str,
    mut check: impl FnMut() -> Option<T>,
) -> T {
    let started = std::time::Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(started.elapsed() < timeout, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
