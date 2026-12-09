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

}
