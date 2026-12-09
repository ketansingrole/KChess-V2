//! The type scale: every size text is drawn at, by its role, so a page's hierarchy reads the same
//! as every other's (Apple's text styles, Material's type scale, Fluent's type ramp). Body is
//! macOS's 13 pt body text; each step above it is a clear jump, and nothing sits between two
//! steps. `cargo xtask lints` refuses a `text_size(px(…))` written anywhere else
//! (`literal_text_size`). Sizes that follow something drawn (a square, a badge, a board's
//! coordinates) are worked out from it, not taken from here.

use gpui_kit::{Pixels, px};

/// Counts on pieces in hand and other figures inside a badge that hugs a piece.
pub const MICRO: Pixels = px(10.);
/// Keys, badges, table headers, timestamps, small print.
pub const CAPTION: Pixels = px(11.);
/// Hints, captions, secondary lines, loading text.
pub const CALLOUT: Pixels = px(12.);
/// Body text: rows, moves, messages, controls.
pub const BODY: Pixels = px(13.);
/// A heading over a group: a card's or a section's title.
pub const HEADLINE: Pixels = px(14.);
/// A page's or a dialog's title; an empty state's title.
pub const TITLE3: Pixels = px(16.);
/// A figure that is the point of its tile; a title over a whole page.
pub const TITLE2: Pixels = px(20.);
/// The headline figure on a page: a run's score, a rating.
pub const TITLE1: Pixels = px(28.);
/// A drill's result, read from across the room.
pub const DISPLAY: Pixels = px(36.);
/// The one thing a drill asks about, alone on its page (a square's name).
pub const HERO: Pixels = px(72.);

/// Every step, smallest first.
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
