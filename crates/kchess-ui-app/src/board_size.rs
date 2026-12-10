//! The board's size the player chose: dragged from the handle in the board's bottom-right corner
//! on the board pages (`kchess_ui_board::board::size`), kept as a view preference
//! (`kchess:board-size`) so every board page and every KChess app on the profile draws the board
//! at that size. Nothing chosen, or the largest that fits, is the board as large as the page
//! allows; a smaller window still makes it smaller.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::{App, Context, Global, Pixels, Point, Window, WindowId, px};

use crate::prefs::ViewPreference;

pub const MIN: Pixels = px(200.);

#[derive(Default)]
struct Windows(RefCell<HashMap<WindowId, Sizing>>);

impl Global for Windows {}

#[derive(Default, Clone, Copy)]
struct Sizing {
    from: Option<(Point<Pixels>, Pixels)>,
    dragged: Option<Pixels>,
    fit: Option<Pixels>,
}

fn sizing(window: &Window, cx: &App) -> Sizing {
    let id = window.window_handle().window_id();
    cx.try_global::<Windows>()
        .and_then(|windows| windows.0.borrow().get(&id).copied())
        .unwrap_or_default()
}

fn change(window: &Window, cx: &mut App, change: impl FnOnce(&mut Sizing)) {
    if !cx.has_global::<Windows>() {
        cx.set_global(Windows::default());
        cx.on_window_closed(|cx, id| {
            if let Some(windows) = cx.try_global::<Windows>() {
                windows.0.borrow_mut().remove(&id);
            }
        })
        .detach();
    }
    let id = window.window_handle().window_id();
    let windows = cx.global::<Windows>();
    change(windows.0.borrow_mut().entry(id).or_default());
}

pub fn observe<V: 'static>(cx: &mut Context<V>) {
    crate::prefs::observe(cx, |prefs| prefs.board_size);
}

pub fn chosen(window: &Window, cx: &App) -> Option<Pixels> {
    sizing(window, cx)
        .dragged
        .or(crate::prefs::get(cx).board_size.map(px))
}

/// The board on a page whose layout had room for a board `fit` wide: the chosen side, at most
/// `fit`, or `fit` when nothing is chosen.
pub fn fitted(fit: Pixels, window: &Window, cx: &App) -> Pixels {
    let id = window.window_handle().window_id();
    if let Some(windows) = cx.try_global::<Windows>()
        && let Some(sizing) = windows.0.borrow_mut().get_mut(&id)
    {
        sizing.fit = Some(fit);
    }
    chosen(window, cx).map_or(fit, |side| side.max(MIN).min(fit))
}

pub fn start_drag(at: Point<Pixels>, side: Pixels, window: &Window, cx: &mut App) {
    change(window, cx, |sizing| {
        *sizing = Sizing {
            from: Some((at, side)),
            ..Sizing::default()
        }
    });
}

/// The handle dragged to `to`: the board follows it along the diagonal, as the corner moves.
/// Whether a drag is under way, so the window draws the new size.
pub fn drag_to(to: Point<Pixels>, window: &Window, cx: &mut App) -> bool {
    let Some((start, side)) = sizing(window, cx).from else {
        return false;
    };
    let moved = to - start;
    let wanted = (side + (moved.x + moved.y) / 2.).max(MIN);
    change(window, cx, |sizing| {
        sizing.dragged = Some(sizing.fit.map_or(wanted, |fit| wanted.min(fit.max(MIN))));
    });
    true
}

/// End a drag: keep the size, or nothing when it is as large as fits.
pub fn finish(window: &Window, cx: &mut App) {
    let Sizing { dragged, fit, .. } = sizing(window, cx);
    let Some(side) = dragged else {
        return;
    };
    change(window, cx, |sizing| {
        sizing.from = None;
        sizing.dragged = None;
    });
    let kept = match fit {
        Some(fit) if side >= fit - px(1.) => None,
        _ => Some(side),
    };
    crate::prefs::set(cx, ViewPreference::BoardSize(kept.map(f32::from)));
}

/// The board as large as fits again (the handle double-clicked).
pub fn fit_again(window: &Window, cx: &mut App) {
    change(window, cx, |sizing| sizing.dragged = None);
    crate::prefs::set(cx, ViewPreference::BoardSize(None));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext, point};

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    fn in_window<R>(
        cx: &mut TestAppContext,
        window: AnyWindowHandle,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.update_window(window, |_, window, cx| f(window, cx))
            .expect("the window")
    }

    #[gpui_kit::test]
    fn each_window_clamps_a_drag_to_its_own_fit(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(crate::prefs::Preferences::default()));
        let wide: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        let narrow: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        in_window(cx, wide, |window, cx| {
            start_drag(point(px(0.), px(0.)), px(400.), window, cx);
        });
        in_window(cx, wide, |window, cx| fitted(px(800.), window, cx));
        in_window(cx, narrow, |window, cx| fitted(px(300.), window, cx));
        in_window(cx, wide, |window, cx| {
            assert!(drag_to(point(px(200.), px(200.)), window, cx));
            assert_eq!(chosen(window, cx), Some(px(600.)));
        });
        assert_eq!(
            in_window(cx, narrow, |window, cx| chosen(window, cx)),
            None,
            "a drag in one window leaves the other's board"
        );
        in_window(cx, wide, |window, cx| finish(window, cx));
        cx.read(|cx| assert_eq!(crate::prefs::get(cx).board_size, Some(600.)));
        assert_eq!(
            in_window(cx, narrow, |window, cx| fitted(px(300.), window, cx)),
            px(300.)
        );
    }

    #[gpui_kit::test]
    fn a_drag_past_the_fit_keeps_the_board_as_large_as_fits(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(crate::prefs::Preferences::default()));
        let window: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        in_window(cx, window, |window, cx| {
            crate::prefs::set(cx, ViewPreference::BoardSize(Some(300.)));
            start_drag(point(px(0.), px(0.)), px(300.), window, cx);
            assert_eq!(fitted(px(500.), window, cx), px(300.));
            drag_to(point(px(900.), px(900.)), window, cx);
            assert_eq!(chosen(window, cx), Some(px(500.)));
            finish(window, cx);
            assert_eq!(crate::prefs::get(cx).board_size, None);
            assert_eq!(fitted(px(500.), window, cx), px(500.));
        });
    }
}
