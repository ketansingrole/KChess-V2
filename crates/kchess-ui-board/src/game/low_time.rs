//! The low-time warning of a game played here (Play with computer, Over the board), as Lichess
//! sounds it in an online game: once as a player's clock drops under lila's threshold
//! (`low_time_threshold`), again only after an increment took it back above.

use shakmaty::Color;

/// Whether each side (White, Black) has been warned since its clock last stood above the threshold.
#[derive(Default)]
pub struct LowTime {
    warned: [bool; 2],
}

impl LowTime {
    /// `color`'s clock shows `remaining` milliseconds of `initial_seconds`: true when the warning
    /// sounds now.
    pub(crate) fn crossed(&mut self, color: Color, remaining: f64, initial_seconds: f64) -> bool {
        let side = usize::from(color == Color::Black);
        if initial_seconds <= 0. || remaining <= 0. {
            return false;
        }
        let low = remaining <= kchess_domain::training::low_time_threshold(initial_seconds);
        let sound = low && !self.warned[side];
        self.warned[side] = low;
        sound
    }

    /// Sound the warning as `color`'s clock crosses the threshold.
    pub fn warn(
        &mut self,
        color: Color,
        remaining: f64,
        initial_seconds: f64,
        cx: &mut gpui_kit::App,
    ) {
        if self.crossed(color, remaining, initial_seconds) {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LowTime;
    use shakmaty::Color::{Black, White};

}
