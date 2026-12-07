//! Pocket pieces picked and dropped on the board.

use super::*;

impl ChessBoard {
    /// Pick a pocket piece to drop (or let go of it, picked again); a board piece's selection
    /// goes.
    pub(crate) fn select_drop(&mut self, role: Role, cx: &mut Context<Self>) {
        if !self.state.drops.contains_key(&role) || self.promotion.is_some() {
            return;
        }
        self.selected_drop = (self.selected_drop != Some(role)).then_some(role);
        self.selected = None;
        cx.notify();
    }

    /// Drop a pocket piece: it lands at once and the turn passes, and the page's next position
    /// confirms or undoes it.
    pub(super) fn drop_piece(&mut self, role: Role, to: Square, cx: &mut Context<Self>) {
        if let Some(color) = self.state.movable {
            self.pieces.set_piece_at(to, Piece { color, role });
        }
        self.selected_drop = None;
        self.moved(to, to);
        cx.emit(BoardEvent::Move(format!(
            "{}@{to}",
            role.char().to_ascii_uppercase()
        )));
        cx.notify();
    }

    /// A pocket piece dragged onto the board.
    pub(in crate::board) fn drop_pocket(
        &mut self,
        role: Role,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        match self.square_at(position) {
            Some(square) if self.drops_to(role, square) => self.drop_piece(role, square, cx),
            _ => {
                self.selected_drop = None;
                cx.notify();
            }
        }
    }
}
