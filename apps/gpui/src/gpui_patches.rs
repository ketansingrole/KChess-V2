//! Regressions for the KChess patches to GPUI (`vendor/gpui-pre/KCHESS-PATCH.md`) that the
//! vendored crate's own tests cannot check: they do not build without its example assets.

use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, IntoElement, Render, TestAppContext, TextRun, Window, div, font, px,
};

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

