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

pub(crate) struct Jitter {
    /// The longest delay, in milliseconds.
    max: usize,
    /// The answers' delays, drawn in the order the calls are sent.
    answers: Mutex<Rng>,
    /// The events' delays, drawn in the order the events come: apart from the answers', whose
    /// calls are sent from other threads, so a seed gives each the same sequence again.
    events: Mutex<Rng>,
}

impl Jitter {
    /// The delays the switches ask for, or none.
    pub(crate) fn from_switches() -> Option<Arc<Jitter>> {
        let max = milliseconds(kchess_host::env::var("KCHESS_TEST_JITTER").as_deref())?;
        let seed = kchess_host::env::var("SEED")
            .and_then(|seed| seed.trim().parse().ok())
            .unwrap_or_else(fresh_seed);
        // Printed into the test's own output, shown when it fails.
        eprintln!("KCHESS_TEST_JITTER={max}: SEED={seed} gives these delays again.");
        Some(Arc::new(Jitter::new(max, seed)))
    }

    pub(crate) fn new(max: usize, seed: u64) -> Jitter {
        Jitter {
            max,
            answers: Mutex::new(Rng::new(seed)),
            events: Mutex::new(Rng::new(seed ^ 0x5EED_E7E7_5EED_E7E7)),
        }
    }

    /// The next answer's delay, from none to `max` milliseconds.
    pub(crate) fn answer(&self) -> Duration {
        self.draw(&self.answers)
    }

    /// The next event's delay, from none to `max` milliseconds.
    pub(crate) fn event(&self) -> Duration {
        self.draw(&self.events)
    }

    fn draw(&self, rng: &Mutex<Rng>) -> Duration {
        let mut rng = rng.lock().unwrap_or_else(PoisonError::into_inner);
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

    /// A seed gives the answers the same delays however events came between them: drawn from one
    /// generator, how a test's answers and events interleaved changed the delays, and a seed did
    /// not give them again.
    #[test]
    fn a_seed_gives_the_same_delays_within_the_longest() {
        let answers = |seed, events_between: usize| {
            let jitter = Jitter::new(20, seed);
            (0..50)
                .map(|index| {
                    if index % 3 == 0 {
                        for _ in 0..events_between {
                            jitter.event();
                        }
                    }
                    jitter.answer()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(answers(7, 0), answers(7, 2));
        assert_ne!(answers(7, 0), answers(8, 0));
        assert!(
            answers(7, 1)
                .iter()
                .all(|delay| *delay <= Duration::from_millis(20))
        );
    }
}
