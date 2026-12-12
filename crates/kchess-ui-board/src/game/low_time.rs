use shakmaty::Color;

#[derive(Default)]
pub struct LowTime {
    warned: [bool; 2],
}

impl LowTime {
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
