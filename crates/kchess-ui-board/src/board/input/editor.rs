use super::*;

impl ChessBoard {
    pub(super) fn edit_press(
        &mut self,
        tool: EditTool,
        square: Square,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        match tool {
            EditTool::Place(piece) => {
                if self.pieces.piece_at(square) == Some(piece) {
                    self.pieces.discard_piece_at(square);
                } else {
                    self.pieces.set_piece_at(square, piece);
                }
                self.edited(cx);
            }
            EditTool::Trash => {
                if self.pieces.remove_piece_at(square).is_some() {
                    self.edited(cx);
                }
            }
            EditTool::Pointer => {
                if let Some(piece) = self.pieces.piece_at(square) {
                    self.drag = Some(Drag {
                        from: square,
                        piece,
                        position,
                        start: position,
                        moved: false,
                        again: false,
                        left: false,
                    });
                }
            }
        }
        cx.notify();
    }

    pub(in crate::board) fn drop_spare(
        &mut self,
        piece: Piece,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.state.edit.is_none() {
            return;
        }
        if let Some(square) = self.square_at(position) {
            self.pieces.set_piece_at(square, piece);
            self.edited(cx);
        }
    }

    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        cx.emit(BoardEvent::Edited(self.pieces.to_string()));
        cx.notify();
    }

    pub(super) fn edit_key(&mut self, tool: EditTool, square: Square, cx: &mut Context<Self>) {
        match tool {
            EditTool::Place(_) | EditTool::Trash => {
                self.edit_press(tool, square, point(px(0.), px(0.)), cx);
            }
            EditTool::Pointer => match self.selected.take() {
                Some(from) if from != square => {
                    if let Some(piece) = self.pieces.remove_piece_at(from) {
                        self.pieces.set_piece_at(square, piece);
                        self.edited(cx);
                    }
                }
                Some(_) => {}
                None => self.selected = self.pieces.piece_at(square).map(|_| square),
            },
        }
        cx.notify();
    }
}
