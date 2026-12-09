//! The spacing scale: every padding, margin and gap, on Fluent's spacing ramp (whose names these
//! are) and Material's 4 px grid, with its two nudges (6 and 10) for controls whose text would
//! otherwise sit off centre. `cargo xtask lints` refuses a `.p(px(…))`, `.gap(px(…))` or
//! `.m(px(…))` written anywhere else (`literal_spacing`); a gap that lines one thing up with
//! another drawn at its own size is worked out from that size.

use gpui_kit::{Pixels, px};

/// A hairline: the gap between a move's figurine and its square, a tree's guide.
pub const HAIRLINE: Pixels = px(1.);
/// Between parts of one thing: a badge's padding, a figure and its unit.
pub const XXS: Pixels = px(2.);
/// Between an icon and its text; a compact row's padding.
pub const XS: Pixels = px(4.);
/// A control's text nudged to its centre.
pub const S_NUDGE: Pixels = px(6.);
/// Between the items of a row or a list: the gap most things take.
pub const S: Pixels = px(8.);
/// A small control's side padding.
pub const M_NUDGE: Pixels = px(10.);
/// Between groups inside a card; a row's side padding.
pub const M: Pixels = px(12.);
/// A card's and a panel's padding; between cards.
pub const L: Pixels = px(16.);
/// Around a dialog's content.
pub const XL: Pixels = px(20.);
/// Between a page's sections.
pub const XXL: Pixels = px(24.);
/// Around an empty or loading page's message.
pub const XXXL: Pixels = px(32.);
/// Between columns of figures that must read as separate tables.
pub const XXXXL: Pixels = px(40.);

/// Every step, smallest first.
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
