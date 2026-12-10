use gpui_kit::{Pixels, px};

pub const HAIRLINE: Pixels = px(1.);
pub const XXS: Pixels = px(2.);
pub const XS: Pixels = px(4.);
pub const S_NUDGE: Pixels = px(6.);
pub const S: Pixels = px(8.);
pub const M_NUDGE: Pixels = px(10.);
pub const M: Pixels = px(12.);
pub const L: Pixels = px(16.);
pub const XL: Pixels = px(20.);
pub const XXL: Pixels = px(24.);
pub const XXXL: Pixels = px(32.);
pub const XXXXL: Pixels = px(40.);

pub const CARD_GAP: Pixels = M;

pub const STEPS: [Pixels; 12] = [
    HAIRLINE, XXS, XS, S_NUDGE, S, M_NUDGE, M, L, XL, XXL, XXXL, XXXXL,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_is_larger_than_the_one_before() {
        assert!(STEPS.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn from_four_points_up_every_step_but_the_nudges_is_on_the_four_point_grid() {
        assert!(
            STEPS
                .iter()
                .filter(|step| **step >= XS && ![S_NUDGE, M_NUDGE].contains(step))
                .all(|step| f32::from(*step) % 4. == 0.)
        );
    }
}
