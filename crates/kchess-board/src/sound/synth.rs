//! The game sounds KChess makes itself: a game won, lost or drawn, a berserk and an Atomic
//! explosion. Each is drawn from a few tones (or noise) in code, so no recording ships for them.

use std::f32::consts::TAU;

/// The rate every made clip is drawn at.
pub(super) const RATE: u32 = 44_100;

/// The loudest sample of a made clip, about as loud as the move clips.
const PEAK: f32 = 0.6;

/// A bell-like note: `freq` Hz from `start` seconds, fading over `length` seconds.
struct Note {
    freq: f32,
    start: f32,
    length: f32,
}

const fn note(freq: f32, start: f32, length: f32) -> Note {
    Note {
        freq,
        start,
        length,
    }
}

/// Notes summed into one clip, each with a short attack and an exponential fade.
fn notes(notes: &[Note]) -> Vec<f32> {
    let end = notes
        .iter()
        .map(|note| note.start + note.length)
        .fold(0., f32::max);
    let mut samples = vec![0.; seconds(end)];
    for note in notes {
        let first = seconds(note.start);
        for (i, sample) in samples[first..first + seconds(note.length)]
            .iter_mut()
            .enumerate()
        {
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.005).min(1.);
            let fade = (-t * 5. / note.length).exp();
            let phase = TAU * note.freq * t;
            // A quieter octave above gives the tone a bell's brightness.
            *sample += attack * fade * (phase.sin() + 0.3 * (2. * phase).sin());
        }
    }
    samples
}

fn seconds(seconds: f32) -> usize {
    (seconds * RATE as f32).round() as usize
}

/// Scaled so its loudest sample is [`PEAK`].
fn normalized(mut samples: Vec<f32>) -> Vec<f32> {
    let loudest = samples.iter().map(|s| s.abs()).fold(0., f32::max);
    if loudest > 0. {
        for sample in &mut samples {
            *sample *= PEAK / loudest;
        }
    }
    samples
}

/// A game won: a major chord rising to its octave.
pub(super) fn victory() -> Vec<f32> {
    normalized(notes(&[
        note(523.25, 0., 0.3),
        note(659.25, 0.09, 0.3),
        note(783.99, 0.18, 0.3),
        note(1046.5, 0.27, 0.6),
    ]))
}

/// A game lost: a minor chord falling, slower and lower.
pub(super) fn defeat() -> Vec<f32> {
    normalized(notes(&[
        note(392.0, 0., 0.35),
        note(311.13, 0.14, 0.35),
        note(261.63, 0.28, 0.7),
    ]))
}

/// A game drawn: two notes a fourth apart, neither rising far nor falling.
pub(super) fn draw() -> Vec<f32> {
    normalized(notes(&[note(587.33, 0., 0.35), note(783.99, 0.16, 0.55)]))
}

/// A berserk: a quick rising sweep with a hard edge.
pub(super) fn berserk() -> Vec<f32> {
    let length = 0.22;
    let mut phase = 0f32;
    let samples = (0..seconds(length))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let progress = t / length;
            phase += TAU * (220. + 880. * progress * progress) / RATE as f32;
            // Odd harmonics make it buzz, as a square wave does.
            let tone = phase.sin() + (3. * phase).sin() / 3. + (5. * phase).sin() / 5.;
            let envelope = (t / 0.01).min(1.) * (1. - progress).powf(0.6);
            tone * envelope
        })
        .collect();
    normalized(samples)
}

/// An Atomic explosion: a burst of noise that darkens as it fades, over a low thump.
pub(super) fn explosion() -> Vec<f32> {
    let length = 0.6;
    // A fixed xorshift, so the clip is the same at every start.
    let mut state = 0x9E37_79B9u32;
    let mut low = 0f32;
    let samples = (0..seconds(length))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let noise = state as f32 / u32::MAX as f32 * 2. - 1.;
            // A one-pole low-pass whose cutoff falls from bright to dull.
            let cutoff = 0.5 * (-t * 6.).exp() + 0.02;
            low += cutoff * (noise - low);
            let thump = (TAU * 55. * t).sin() * (-t * 9.).exp();
            let envelope = (t / 0.003).min(1.) * (-t * 7.).exp();
            envelope * (low * 2.5) + thump
        })
        .collect();
    normalized(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each made clip is heard (not silent), stays within the move clips' loudness, and is short
    /// enough not to talk over the next move.
    #[test]
    fn every_made_clip_is_short_and_bounded() {
        for (name, clip) in [
            ("victory", victory()),
            ("defeat", defeat()),
            ("draw", draw()),
            ("berserk", berserk()),
            ("explosion", explosion()),
        ] {
            let loudest = clip.iter().map(|s| s.abs()).fold(0., f32::max);
            assert!((loudest - PEAK).abs() < 1e-4, "{name} peaks at {loudest}");
            let length = clip.len() as f32 / RATE as f32;
            assert!((0.1..=1.).contains(&length), "{name} lasts {length} s");
        }
    }

    /// The same clip at every start: the explosion's noise comes from a fixed seed.
    #[test]
    fn the_explosion_is_the_same_every_time() {
        assert_eq!(explosion(), explosion());
    }
}
