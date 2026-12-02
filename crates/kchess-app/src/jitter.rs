//! For tests: the core's answers and events reach the app late by a seeded random delay.
//!
//! The core answers each call on its own threads, so on a loaded machine an answer can arrive
//! after a later call's, or after an event the core sent once it had answered. A fast machine
//! almost never shows that order, and CI's runners did: a sync's answer that came after a follow
//! dropped the followed player, a download's last progress event after its answer left it showing
//! as under way (#487). With `KCHESS_TEST_JITTER=<ms>` (`cargo xtask check-fast --slow` sets it)
//! each answer waits up to that long before the app sees it, and each event too, events keeping
//! their order. The delays come from `SEED` when it is set, else from a seed the test prints, so
//! `SEED=<n>` gives a failing test the same delays again (the machine's own timing still varies).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kchess_testkit::random::Rng;

pub struct Jitter {
    /// The longest delay, in milliseconds.
    max: usize,
    rng: Mutex<Rng>,
}

impl Jitter {
    /// The delays the switches ask for, or none.
    pub fn from_switches() -> Option<Arc<Jitter>> {
        let max = milliseconds(kchess_host::env::var("KCHESS_TEST_JITTER").as_deref())?;
        let seed = kchess_host::env::var("SEED")
            .and_then(|seed| seed.trim().parse().ok())
            .unwrap_or_else(fresh_seed);
        // Printed into the test's own output, shown when it fails.
        eprintln!("KCHESS_TEST_JITTER={max}: SEED={seed} gives these delays again.");
        Some(Arc::new(Jitter::new(max, seed)))
    }

    pub fn new(max: usize, seed: u64) -> Jitter {
        Jitter {
            max,
            rng: Mutex::new(Rng::new(seed)),
        }
    }

    /// The next delay, from none to `max` milliseconds.
    pub fn next(&self) -> Duration {
        let mut rng = self.rng.lock().unwrap_or_else(PoisonError::into_inner);
        Duration::from_millis(rng.below(self.max + 1) as u64)
    }
}

/// The switch's longest delay; none when unset, zero or not a number.
fn milliseconds(setting: Option<&str>) -> Option<usize> {
    setting?.trim().parse::<usize>().ok().filter(|&max| max > 0)
}

fn fresh_seed() -> u64 {
    let mut bytes = [0u8; 8];
    // A seed of 0 is as good as any when the system has none to give.
    getrandom::fill(&mut bytes).ok();
    u64::from_le_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_names_the_longest_delay() {
        for (setting, expected) in [
            (None, None),
            (Some("20"), Some(20)),
            (Some(" 5 "), Some(5)),
            (Some("0"), None),
            (Some("soon"), None),
        ] {
            assert_eq!(milliseconds(setting), expected, "{setting:?}");
        }
    }

    #[test]
    fn a_seed_gives_the_same_delays_within_the_longest() {
        let delays = |seed| {
            let jitter = Jitter::new(20, seed);
            (0..50).map(|_| jitter.next()).collect::<Vec<_>>()
        };
        assert_eq!(delays(7), delays(7));
        assert_ne!(delays(7), delays(8));
        assert!(
            delays(7)
                .iter()
                .all(|delay| *delay <= Duration::from_millis(20))
        );
    }
}
