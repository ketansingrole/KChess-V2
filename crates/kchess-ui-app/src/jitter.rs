use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_testkit::random::Rng;

pub(crate) struct Jitter {
    longest_milliseconds: usize,
    answers: Mutex<Rng>,
    events: Mutex<Rng>,
}

impl Jitter {
    pub(crate) fn from_switches() -> Option<Arc<Jitter>> {
        let max = longest_delay(kchess_host::env::var("KCHESS_TEST_JITTER").as_deref())?;
        let seed = kchess_host::env::var("SEED")
            .and_then(|seed| seed.trim().parse().ok())
            .unwrap_or_else(fresh_seed);
        eprintln!("KCHESS_TEST_JITTER={max}: SEED={seed} gives these delays again.");
        Some(Arc::new(Jitter::new(max, seed)))
    }

    pub(crate) fn new(max: usize, seed: u64) -> Jitter {
        Jitter {
            longest_milliseconds: max,
            answers: Mutex::new(Rng::new(seed)),
            events: Mutex::new(Rng::new(seed ^ 0x5EED_E7E7_5EED_E7E7)),
        }
    }

    pub(crate) fn answer(&self) -> Duration {
        self.draw(&self.answers)
    }

    pub(crate) fn event(&self) -> Duration {
        self.draw(&self.events)
    }

    fn draw(&self, rng: &Mutex<Rng>) -> Duration {
        let mut rng = kchess_host::lock(rng);
        Duration::from_millis(rng.below(self.longest_milliseconds + 1) as u64)
    }
}

fn longest_delay(setting: Option<&str>) -> Option<usize> {
    setting?.trim().parse::<usize>().ok().filter(|&max| max > 0)
}

fn fresh_seed() -> u64 {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).ok();
    u64::from_le_bytes(bytes)
}
