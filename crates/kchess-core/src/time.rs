//! The core's clocks. The wall clock stamps what it saves (`now_ms`). Every deadline, timeout
//! and elapsed time is measured on Tokio's clock (`tokio::time::Instant`, `sleep`, `timeout`),
//! never `std::time::Instant`: a test can stop that clock and move it on
//! (`#[tokio::test(start_paused = true)]`), so a retry, backoff or deadline runs at once and
//! the same way every run.

/// Milliseconds since the Unix epoch; 0 for a clock set before it.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    /// No source of the core measures time on `std::time::Instant`, which a paused test clock
    /// does not move: a deadline on it would pass in real time while the rest of the test stood
    /// still. Use `tokio::time::Instant`.
    #[test]
    fn the_core_measures_time_on_one_clock() {
        let found = crate::source_scan::lines_matching(&[], |line| {
            line.contains("std::time::Instant")
                || (line.starts_with("use std::time::{") && line.contains("Instant"))
        });
        assert!(found.is_empty(), "std's clock: {found:#?}");
    }

    /// The paused clock moves a core deadline on at once: an hour's wait ends without waiting.
    #[tokio::test(start_paused = true)]
    async fn a_paused_clock_runs_a_deadline_at_once() {
        let started = std::time::Instant::now();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3600);
        tokio::time::sleep_until(deadline).await;
        assert!(tokio::time::Instant::now() >= deadline);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
