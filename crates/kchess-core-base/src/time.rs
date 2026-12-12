pub use kchess_host::now_ms;

#[cfg(test)]
mod tests {
    #[test]
    fn the_core_measures_time_on_one_clock() {
        let found = crate::source_scan::lines_matching(&[], |line| {
            line.contains("std::time::Instant")
                || (line.starts_with("use std::time::{") && line.contains("Instant"))
        });
        assert!(found.is_empty(), "std's clock: {found:#?}");
    }
}
