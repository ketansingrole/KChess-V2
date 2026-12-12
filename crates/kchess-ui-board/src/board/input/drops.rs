use super::*;

impl ChessBoard {
    pub(crate) fn select_drop(&mut self, role: Role, cx: &mut Context<Self>) {
        if !self.state.drops.contains_key(&role) || self.promotion.is_some() {
            return;
        }
        self.selected_drop = (self.selected_drop != Some(role)).then_some(role);
        self.selected = None;
        cx.notify();
    }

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
