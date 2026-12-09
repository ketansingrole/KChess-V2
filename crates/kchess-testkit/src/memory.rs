pub fn kept_per_cycle(samples: &[isize], per_batch: usize) -> isize {
    let smallest = samples
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .min()
        .unwrap_or(0);
    smallest.max(0) / per_batch.max(1) as isize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_in_steps_is_capacity_and_growth_in_every_batch_is_kept() {
        let trail =
            |kib: &[f64]| -> Vec<isize> { kib.iter().map(|k| (k * 1024.) as isize).collect() };
        assert_eq!(
            kept_per_cycle(&trail(&[0.0, 0.0, 2.2, 2.2, 3.5, 5.6, 5.6]), 40),
            0
        );
        assert_eq!(
            kept_per_cycle(&trail(&[0.0, 2.1, 4.3, 4.3, 4.3, 6.2, 6.2]), 40),
            0
        );
        let leak: Vec<isize> = (0..7)
            .map(|batch| batch * 432 * 40 + batch % 2 * 300)
            .collect();
        assert!(kept_per_cycle(&leak, 40) >= 420);
    }
}
