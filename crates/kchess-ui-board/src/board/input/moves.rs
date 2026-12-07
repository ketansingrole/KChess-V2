//! Playing the player's move, promotion, and where the piece picked can go.

use super::*;

impl ChessBoard {
    /// Play a move the player made: it lands at once (the rook too when castling, and a pawn
    /// taken en passant goes) and the turn passes, as Chessground's own turn does until the
    /// page's next position confirms or undoes it. A clicked move or a premove slides; a dragged
    /// one is already there. A pawn reaching the last rank becomes a queen when Settings say
    /// so, or asks which piece.
    pub(in crate::board) fn play_move(
        &mut self,
        from: Square,
        to: Square,
        premove: bool,
        slide: bool,
        cx: &mut Context<Self>,
    ) {
        let promotes = self.pieces.piece_at(from).is_some_and(|piece| {
            piece.role == Role::Pawn && matches!(to.rank(), Rank::First | Rank::Eighth)
        });
        if promotes {
            let mode = crate::settings::frontend(cx).promotion;
            let chosen = self
                .pre_promotion
                .iter()
                .position(|&(f, t, _)| premove && (f, t) == (from, to))
                .map(|index| self.pre_promotion.remove(index).2);
            let auto = !self.ctrl
                && (mode == PromotionMode::Queen || (premove && mode == PromotionMode::Premove));
            if let Some(role) = chosen.or(auto.then_some(Role::Queen)) {
                self.land(from, to, Some(role), slide, cx);
                cx.emit(BoardEvent::Move(format!("{from}{to}{}", role.char())));
            } else {
                // The pawn goes to the last rank while the picker asks, as on Lichess.
                self.land(from, to, None, slide, cx);
                self.promotion = Some((from, to));
                self.promotion_pre = false;
                self.promotion_choice = 0;
            }
        } else {
            self.land(from, to, None, slide, cx);
            cx.emit(BoardEvent::Move(format!("{from}{to}")));
        }
        cx.notify();
    }

    /// Put the player's move on the board and pass the turn.
    fn land(
        &mut self,
        from: Square,
        to: Square,
        promotion: Option<Role>,
        slide: bool,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.pieces.clone();
        apply_move(&mut next, from, to, promotion);
        // A slide still running (the opponent's move a premove answers) gives way to this one,
        // as Chessground replaces its plan.
        self.animation = None;
        if slide {
            self.animate(&next, self.state.orientation, cx);
        }
        self.pieces = next;
        self.moved(from, to);
        self.landed = Some((from, to));
    }

    /// The turn passes after the player's move (Chessground's `baseUserMove`): the move is the
    /// last one, no king is in check and nothing moves until the page's next position, though a
    /// premove can be queued at once.
    pub(in crate::board) fn moved(&mut self, from: Square, to: Square) {
        self.state.last_move = Some((from, to));
        self.state.check = None;
        self.state.badge = None;
        self.state.movable = None;
        self.state.dests.clear();
        self.state.drops.clear();
    }

    /// A promotion premove just queued: it becomes a queen at once where Settings say so
    /// (unless Ctrl was held), or the picker asks now, while there is time.
    pub(super) fn ask_pre_promotion(&mut self, cx: &mut Context<Self>) {
        let Some(&(from, to)) = self.queued.last() else {
            return;
        };
        // A piece chosen for an earlier premove on these squares is not this one's.
        self.pre_promotion.retain(|&(f, t, _)| (f, t) != (from, to));
        let before = self.queued.len() - 1;
        let mut board = self.pieces.clone();
        if self.queue_mode {
            for &(f, t) in &self.queued[..before] {
                let role = Self::promotes(&board, f, t).then_some(Role::Queen);
                apply_move(&mut board, f, t, role);
            }
        }
        if !Self::promotes(&board, from, to) {
            return;
        }
        let mode = crate::settings::frontend(cx).promotion;
        if !self.ctrl && mode != PromotionMode::Ask {
            self.pre_promotion.push((from, to, Role::Queen));
        } else {
            self.promotion = Some((from, to));
            self.promotion_pre = true;
            self.promotion_choice = 0;
        }
    }

    pub(in crate::board) fn promote(&mut self, role: Role, cx: &mut Context<Self>) {
        let Some((from, to)) = self.promotion.take() else {
            return;
        };
        if self.promotion_pre {
            self.pre_promotion.push((from, to, role));
        } else {
            if let Some(pawn) = self.pieces.piece_at(to) {
                self.pieces.set_piece_at(
                    to,
                    Piece {
                        color: pawn.color,
                        role,
                    },
                );
            }
            cx.emit(BoardEvent::Move(format!("{from}{to}{}", role.char())));
        }
        cx.notify();
    }

    /// The picker closed unanswered: the pawn goes back, or the premove is taken back.
    pub(in crate::board) fn cancel_promotion(&mut self, cx: &mut Context<Self>) {
        if self.promotion.take().is_none() {
            return;
        }
        if self.promotion_pre {
            // The premove it asked about goes; with the queue, the ones before it stay.
            if self.queue_mode {
                self.queued.pop();
            } else {
                self.clear_queue();
            }
            cx.notify();
        } else {
            self.undo_move(cx);
        }
    }

    /// Where the piece picked can go: its moves, its premoves or a pocket piece's drops.
    pub(in crate::board) fn targets(&self) -> Vec<Square> {
        if let Some(role) = self.selected_drop {
            return self.state.drops.get(&role).cloned().unwrap_or_default();
        }
        let Some(square) = self.selected else {
            return Vec::new();
        };
        if self.state.edit.is_some() {
            Vec::new()
        } else if self.state.movable.is_some() {
            self.state.dests.get(&square).cloned().unwrap_or_default()
        } else if self
            .planned()
            .piece_at(square)
            .is_some_and(|piece| Some(piece.color) == self.state.premove)
        {
            self.premove_targets(square)
        } else {
            Vec::new()
        }
    }
}
