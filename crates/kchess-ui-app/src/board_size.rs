//! The board's size the player chose: dragged from the handle in the board's bottom-right corner
//! on the board pages (`kchess_ui_board::board::size`), kept as a view preference
//! (`kchess:board-size`) so every board page and every KChess app on the profile draws the board
//! at that size. Nothing chosen, or the largest that fits, is the board as large as the page
//! allows; a smaller window still makes it smaller.
//!
//! The layout sizes boards from the window alone (`kchess_ui_nav::play_layout`), so the choice is
//! kept here, below the board and the layout, for both to read: the preference as the shell last
//! read it, and the size being dragged until the drag ends.

use std::cell::Cell;

use gpui_kit::{App, Pixels, Point, px};

use crate::prefs::ViewPreference;

/// The smallest board the handle makes.
pub const MIN: Pixels = px(200.);

thread_local! {
    /// The preference as the shell last read it.
    static CHOSEN: Cell<Option<Pixels>> = const { Cell::new(None) };
    /// The size being dragged, until the drag ends.
    static DRAGGED: Cell<Option<Pixels>> = const { Cell::new(None) };
    /// Where the drag started and the board's side then.
    static FROM: Cell<Option<(Point<Pixels>, Pixels)>> = const { Cell::new(None) };
    /// The largest board the page had room for at its last layout.
    static FIT: Cell<Pixels> = const { Cell::new(px(0.)) };
}

/// The side the player chose, being dragged or kept; `None` for as large as fits.
pub fn chosen() -> Option<Pixels> {
    DRAGGED.get().or(CHOSEN.get())
}

/// Read the preference again, as the shell does each frame: another app on the profile may have
/// changed it.
pub fn read(cx: &App) {
    CHOSEN.set(crate::prefs::get(cx).board_size.map(px));
}

/// The board on a page whose layout had room for a board `fit` wide: the chosen side, at most
/// `fit`, or `fit` when nothing is chosen.
pub fn fitted(fit: Pixels) -> Pixels {
    FIT.set(fit);
    chosen().map_or(fit, |side| side.max(MIN).min(fit))
}

/// The handle went down at `at` on a board `side` wide.
pub fn start_drag(at: Point<Pixels>, side: Pixels) {
    FROM.set(Some((at, side)));
}

/// The handle dragged to `to`: the board follows it along the diagonal, as the corner moves.
/// Whether a drag is under way, so the window draws the new size.
pub fn drag_to(to: Point<Pixels>) -> bool {
    let Some((start, side)) = FROM.get() else {
        return false;
    };
    let moved = to - start;
    let wanted = side + (moved.x + moved.y) / 2.;
    DRAGGED.set(Some(wanted.max(MIN).min(FIT.get().max(MIN))));
    true
}

/// End a drag: keep the size, or nothing when it is as large as fits.
pub fn finish(cx: &mut App) {
    let Some(side) = DRAGGED.take() else {
        return;
    };
    FROM.set(None);
    let kept = (side < FIT.get() - px(1.)).then_some(side);
    CHOSEN.set(kept);
    crate::prefs::set(cx, ViewPreference::BoardSize(kept.map(f32::from)));
}

/// The board as large as fits again (the handle double-clicked).
pub fn fit_again(cx: &mut App) {
    DRAGGED.set(None);
    CHOSEN.set(None);
    crate::prefs::set(cx, ViewPreference::BoardSize(None));
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{CHOSEN, DRAGGED, MIN, fitted};

    /// The chosen size bounds the board and never grows it past what fits; nothing chosen is as
    /// large as fits; a size being dragged counts over the one kept; and a handle dragged below
    /// the smallest board stops there.
    #[test]
    fn the_board_is_the_chosen_size_within_what_fits() {
        CHOSEN.set(None);
        DRAGGED.set(None);
        assert_eq!(fitted(px(640.)), px(640.), "nothing chosen");
        CHOSEN.set(Some(px(480.)));
        assert_eq!(fitted(px(640.)), px(480.), "smaller than fits");
        assert_eq!(
            fitted(px(400.)),
            px(400.),
            "a smaller window still shrinks it"
        );
        DRAGGED.set(Some(px(520.)));
        assert_eq!(fitted(px(640.)), px(520.), "the drag counts");
        DRAGGED.set(Some(px(40.)));
        assert_eq!(fitted(px(640.)), MIN, "no smaller than the smallest");
        DRAGGED.set(None);
        CHOSEN.set(None);
    }
}
