use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, TestAppContext, Window, div,
};

use crate::theme::{Palette, colors};

/// A move list in a window whose page holds the keys, as a game page's does.
struct Page {
    focus: FocusHandle,
    chosen: Rc<Cell<Option<usize>>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::of(&colors("kchess", &[], false), false);
        let chosen = self.chosen.clone();
        div()
            .size_full()
            .track_focus(&self.focus)
            .child(super::moves_list(
                "moves",
                super::MoveSheet {
                    sans: &["e4".into(), "e5".into()],
                    shown: 2,
                    first: super::FirstMove::default(),
                },
                "No moves".into(),
                move |ply, _, _| chosen.set(Some(ply)),
                None,
                &palette,
            ))
    }
}

/// A long game's list in a panel too short for it, on the ply `shown` says.
struct LongGame {
    shown: Rc<Cell<usize>>,
}

/// The moves of a game of 120 plies, the knights going out and back.
fn long_game() -> Vec<String> {
    ["Nf3", "Nf6", "Ng1", "Ng8"]
        .iter()
        .cycle()
        .take(120)
        .map(|san| san.to_string())
        .collect()
}

impl Render for LongGame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::of(&colors("kchess", &[], false), false);
        let sans = long_game();
        div()
            .size_full()
            .child(div().h(gpui_kit::px(160.)).child(super::moves_list(
                "moves",
                super::MoveSheet {
                    sans: &sans,
                    shown: self.shown.get(),
                    first: super::FirstMove::default(),
                },
                "No moves".into(),
                |_, _, _| {},
                None,
                &palette,
            )))
    }
}

