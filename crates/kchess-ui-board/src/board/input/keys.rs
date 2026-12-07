//! The board's keys and the cursor the keyboard moves.

use super::*;

impl ChessBoard {
    /// Whether the board itself has the keys (Tab gave them to it).
    pub(crate) fn has_keys(&self, window: &Window) -> bool {
        self.focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window))
    }

    /// The board's keys, made the first time they are asked for.
    pub(crate) fn focus_handle(&mut self, cx: &mut App) -> FocusHandle {
        self.focus
            // gpui-lints: allow(assign_in_render) made once, by the first draw that takes keys: a preview never makes one
            .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone()
    }

    /// The square the keyboard is on.
    pub(in crate::board) fn cursor(&self) -> Square {
        self.cursor
            .unwrap_or_else(|| keyboard::start(self.state.orientation, self.state.last_move))
    }

    /// Whether the player can do anything on the board now: move, premove, drop or edit.
    pub(in crate::board) fn interactive(&self) -> bool {
        !self.state.preview
            && (self.state.edit.is_some()
                || self.state.movable.is_some()
                || self.state.premove.is_some())
    }

    /// The arrows move the cursor, Enter or Space presses its square and Escape lets go; while
    /// the promotion picker is open, they choose its piece. Other keys, and these when the board
    /// has nothing to do with them, go on to the page.
    pub(in crate::board) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_keys(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        // Held for push to talk, Space is the voice's.
        if key == "space" && crate::space_talks(cx) {
            return;
        }
        if self.keyboard(key, cx) {
            cx.stop_propagation();
        }
    }

    /// A key on the board; whether it was taken.
    pub(super) fn keyboard(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if let Some((_, to)) = self.promotion {
            // Up and Down follow the column, which hangs from the bottom edge for the side at
            // the top.
            let white = to.rank() == Rank::Eighth;
            let from_top = (self.state.orientation == Color::White) == white;
            let key = match key {
                "up" if !from_top => "down",
                "down" if !from_top => "up",
                key => key,
            };
            match keyboard::promotion_key(self.promotion_choice, key) {
                Some(keyboard::PromotionKey::Highlight(choice)) => {
                    self.promotion_choice = choice;
                    cx.notify();
                }
                Some(keyboard::PromotionKey::Pick(role)) => self.promote(role, cx),
                Some(keyboard::PromotionKey::Cancel) => self.cancel_promotion(cx),
                None => return false,
            }
            return true;
        }
        if let Some(square) = keyboard::step(self.cursor(), self.state.orientation, key) {
            self.cursor = Some(square);
            cx.notify();
            return true;
        }
        match key {
            "enter" | "space" => self.activate(self.cursor(), cx),
            "escape" => self.let_go(cx),
            _ => false,
        }
    }

    /// Enter on a square: what a click there does, without a drag; a second press on the
    /// selected piece lets go of it. Whether the board took the key.
    pub(in crate::board) fn activate(&mut self, square: Square, cx: &mut Context<Self>) -> bool {
        if self.state.preview {
            return false;
        }
        if let Some(tool) = self.state.edit {
            self.edit_key(tool, square, cx);
            return true;
        }
        let busy =
            self.selected.is_some() || self.selected_drop.is_some() || !self.queued.is_empty();
        cx.emit(BoardEvent::Select(square));
        // The keyboard holds no Ctrl.
        self.ctrl = false;
        self.queue_mode = crate::settings::frontend(cx).premove_queue;
        let press = self.press_key(square);
        match press {
            Press::Drop(role) => self.drop_piece(role, square, cx),
            Press::Play(from) => {
                self.dragged = false;
                self.play_move(from, square, false, true, cx);
            }
            Press::Queued if !self.queued.is_empty() => self.ask_pre_promotion(cx),
            Press::Pick { .. } | Press::Queued | Press::Clear => {}
        }
        cx.notify();
        busy || press != Press::Clear || self.interactive()
    }

    /// What Enter on `square` does to the selection: as a click, but a second press on the
    /// selected piece lets go of it, as a click's release does.
    pub(in crate::board) fn press_key(&mut self, square: Square) -> Press {
        let press = self.decide(square);
        // A piece picked up ends a premove waiting, as a release does.
        if let Press::Pick { again, .. } = press {
            if !self.queue_mode {
                self.clear_queue();
            }
            if again {
                self.selected = None;
            }
        }
        press
    }

    /// Escape: the selection, a picked pocket piece and a queued premove go. Whether there was
    /// any.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.selected.take().is_some()
            | self.selected_drop.take().is_some()
            | self.clear_queue();
        if busy {
            cx.notify();
        }
        busy
    }
}
