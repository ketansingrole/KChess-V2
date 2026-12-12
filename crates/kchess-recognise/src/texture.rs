use crate::picture::Picture;

const LEAST_LINE_DEPTH: f32 = 32.;
const LONGEST_PERIOD: usize = 32;

pub(crate) fn period(luma: &[f32], width: usize, height: usize) -> Option<f32> {
    let mut spacings = [0usize; LONGEST_PERIOD + 1];
    let mut count = |line: &mut dyn Iterator<Item = f32>| {
        let values: Vec<f32> = line.collect();
        let mut last: Option<usize> = None;
        for at in dips(&values) {
            if let Some(last) = last
                && at - last <= LONGEST_PERIOD
            {
                spacings[at - last] += 1;
            }
            last = Some(at);
        }
    };
    for y in 0..height {
        count(&mut luma[y * width..(y + 1) * width].iter().copied());
    }
    for x in 0..width {
        count(&mut (0..height).map(|y| luma[y * width + x]));
    }
    let (best, covered) = (2..LONGEST_PERIOD)
        .map(|at| {
            let near = spacings[at - 1] + spacings[at] + spacings[at + 1];
            (at, near)
        })
        .max_by_key(|&(_, near)| near)?;
    let near = spacings[best - 1..=best + 1].iter().sum::<usize>() as f32;
    let mean = (best - 1..=best + 1)
        .map(|at| at as f32 * spacings[at] as f32)
        .sum::<f32>()
        / near.max(1.);
    let share_covered = covered as f32 * mean / (2 * width * height) as f32;
    (share_covered >= 0.15).then_some(mean)
}

fn dips(values: &[f32]) -> Vec<usize> {
    let mut found = Vec::new();
    let n = values.len();
    let mut at = 1;
    while at + 1 < n {
        let v = values[at];
        let first_of_bottom = v < values[at - 1] && v <= values[at + 1];
        if !first_of_bottom {
            at += 1;
            continue;
        }
        let mut left = at;
        while left > 0 && values[left - 1] >= values[left] {
            left -= 1;
        }
        let mut right = at;
        while right + 1 < n && values[right + 1] >= values[right] {
            right += 1;
        }
        if values[left].min(values[right]) - v >= LEAST_LINE_DEPTH {
            found.push(at);
        }
        at += 1;
    }
    found
}

pub(crate) fn smooth(picture: &Picture, window: f32) -> Picture {
    let (width, height) = (picture.width, picture.height);
    let mut rows = vec![[0f32; 3]; width * height];
    for y in 0..height {
        let row = &picture.rgb[y * width..(y + 1) * width];
        box_line(row, &mut rows[y * width..(y + 1) * width], window);
    }
    let mut out = vec![[0f32; 3]; width * height];
    let mut column = vec![[0f32; 3]; height];
    let mut smoothed = vec![[0f32; 3]; height];
    for x in 0..width {
        for y in 0..height {
            column[y] = rows[y * width + x];
        }
        box_line(&column, &mut smoothed, window);
        for y in 0..height {
            out[y * width + x] = smoothed[y];
        }
    }
    Picture {
        width,
        height,
        rgb: out,
    }
}

fn box_line(line: &[[f32; 3]], out: &mut [[f32; 3]], window: f32) {
    let n = line.len();
    let mut prefix = vec![[0f32; 3]; n + 1];
    for (at, colour) in line.iter().enumerate() {
        for c in 0..3 {
            prefix[at + 1][c] = prefix[at][c] + colour[c];
        }
    }
    let sum_to = |t: f32, c: usize| {
        let whole = (t.floor() as usize).min(n);
        let part = if whole < n {
            (t - whole as f32) * line[whole][c]
        } else {
            0.
        };
        prefix[whole][c] + part
    };
    for (at, slot) in out.iter_mut().enumerate() {
        let middle = at as f32 + 0.5;
        let low = (middle - window / 2.).max(0.);
        let high = (middle + window / 2.).min(n as f32);
        for (c, value) in slot.iter_mut().enumerate() {
            *value = (sum_to(high, c) - sum_to(low, c)) / (high - low);
        }
    }
}
