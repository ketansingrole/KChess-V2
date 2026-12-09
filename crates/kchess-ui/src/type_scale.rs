use gpui_kit::{Pixels, px};

pub const MICRO: Pixels = px(10.);
pub const CAPTION: Pixels = px(11.);
pub const CALLOUT: Pixels = px(12.);
pub const BODY: Pixels = px(13.);
pub const HEADLINE: Pixels = px(14.);
pub const TITLE3: Pixels = px(16.);
pub const TITLE2: Pixels = px(20.);
pub const TITLE1: Pixels = px(28.);
pub const DISPLAY: Pixels = px(36.);
pub const HERO: Pixels = px(72.);

pub const STEPS: [Pixels; 10] = [
    MICRO, CAPTION, CALLOUT, BODY, HEADLINE, TITLE3, TITLE2, TITLE1, DISPLAY, HERO,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_is_larger_than_the_one_before() {
        assert!(STEPS.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn every_step_is_a_whole_number_of_points() {
        assert!(STEPS.iter().all(|step| f32::from(*step).fract() == 0.));
    }
}
