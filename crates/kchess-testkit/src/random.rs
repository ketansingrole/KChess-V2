use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() % bound as u64) as usize
    }

    pub fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent as usize
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            return None;
        }
        items.get(self.below(items.len()))
    }
}

pub(crate) fn seeds(iterations: u64) -> Vec<u64> {
    seeds_from(
        kchess_host::env::var("SEED").as_deref(),
        kchess_host::env::var("ITERATIONS").as_deref(),
        iterations,
    )
}

fn seeds_from(seed: Option<&str>, iterations: Option<&str>, default: u64) -> Vec<u64> {
    if let Some(seed) = seed.and_then(|seed| seed.trim().parse().ok()) {
        return vec![seed];
    }
    let count = iterations
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(default);
    (0..count).collect()
}

pub fn check(iterations: u64, test: impl Fn(&mut Rng)) {
    for seed in seeds(iterations) {
        if let Err(cause) = catch_unwind(AssertUnwindSafe(|| test(&mut Rng::new(seed)))) {
            eprintln!("failed with SEED={seed}: replay it alone with `SEED={seed} cargo test …`");
            resume_unwind(cause);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

}
