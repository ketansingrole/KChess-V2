//! The pointer on the board: pressing, dragging and letting go, and the square it hovers.

use super::*;

/// Whether the pointer went far enough from where it was pressed to be a drag.
fn far(start: Point<Pixels>, now: Point<Pixels>) -> bool {
    let (dx, dy) = ((now.x - start.x).as_f32(), (now.y - start.y).as_f32());
    dx * dx + dy * dy >= DRAG_THRESHOLD.as_f32().powi(2)
}

impl ChessBoard {
    /// A left press (Chessground's `startDragOrDraw`): it ends a drag or a drawing under way,
    /// Shift starts a drawing, and otherwise it plays, premoves or picks up.
    pub(in crate::board) fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.promotion.is_some() || self.state.preview {
            return;
        }
        if self.cancel_gesture(cx) {
            return;
        }
        self.ctrl = event.modifiers.control;
        self.queue_mode = crate::settings::frontend(cx).premove_queue;
        if event.modifiers.shift && self.state.edit.is_none() {
            return self.start_drawing(event, false, cx);
        }
        let Some(square) = self.square_at(event.position) else {
            return;
        };
        if let Some(tool) = self.state.edit {
            return self.edit_press(tool, square, event.position, cx);
        }
        // A press with nothing selected clears the drawings (`eraseOnMovablePieceClick`).
        if self.selected.is_none() && !self.drawn.is_empty() {
            self.drawn.clear();
            self.drew(cx);
        }
        cx.emit(BoardEvent::Select(square));
        match self.decide(square) {
            Press::Drop(role) => return self.drop_piece(role, square, cx),
            Press::Play(from) => {
                // A click-to-move slides its piece, and the next piece pressed waits for a drag.
                self.dragged = false;
                return self.play_move(from, square, false, true, cx);
            }
            Press::Pick { piece, again } => {
                // The piece lifts as it is pressed, unless the last move was clicked; a second
                // press on the selected piece lets go of it on release, unless it is dragged.
                self.drag = Some(Drag {
                    from: square,
                    piece,
                    position: event.position,
                    start: event.position,
                    moved: self.dragged,
                    again,
                    left: false,
                });
            }
            // A premove clicked in counts as a click-to-move.
            Press::Queued if !self.queued.is_empty() => {
                self.dragged = false;
                self.ask_pre_promotion(cx);
            }
            Press::Queued | Press::Clear => {}
        }
        cx.notify();
    }

    /// A press while a drag or a drawing is under way ends it, and does nothing else. Whether
    /// there was one.
    pub(super) fn cancel_gesture(&mut self, cx: &mut Context<Self>) -> bool {
        if self.drag.take().is_some() {
            self.selected = None;
        } else if self.drawing.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// What pressing `square` does to the selection, a picked pocket piece and a queued premove,
    /// and what is left to play (Chessground's `selectSquare` and the press around it): the
    /// selected piece moves or premoves there, or the press picks up a piece of the side to move
    /// or to premove, even one with nowhere to go. A premove waiting stays while a piece is
    /// picked up, which a release ends, and goes on any other press.
    pub(super) fn decide(&mut self, square: Square) -> Press {
        if let Some(role) = self.selected_drop.take()
            && self.drops_to(role, square)
        {
            self.selected = None;
            return Press::Drop(role);
        }
        let before = self.selected;
        if let Some(from) = before
            && from != square
        {
            if self.reaches(from, square) {
                self.selected = None;
                return Press::Play(from);
            }
            self.selected = None;
            if self.premoves_to(from, square) {
                self.queue(from, square);
                return Press::Queued;
            }
        }
        // While premoving with the queue, pieces are picked where the premoves left them.
        let board = if self.state.movable.is_none() {
            self.planned()
        } else {
            self.pieces.clone()
        };
        match board.piece_at(square) {
            Some(piece)
                if Some(piece.color) == self.state.movable
                    || (Some(piece.color) == self.state.premove
                        && self.state.movable.is_none()) =>
            {
                self.selected = Some(square);
                Press::Pick {
                    piece,
                    again: before == Some(square),
                }
            }
            _ => {
                self.selected = None;
                if self.clear_queue() {
                    Press::Queued
                } else {
                    Press::Clear
                }
            }
        }
    }

    pub(in crate::board) fn pointer_moved(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let square = self.square_at(position);
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.position = position;
        if far(drag.start, position) {
            drag.moved = true;
        }
        if drag.moved && square != Some(drag.from) {
            drag.left = true;
        }
        cx.notify();
    }

    /// The pointer over the board: a square a selected piece could go to fills under it.
    pub(in crate::board) fn hover_at(
        &mut self,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let square = position.and_then(|position| self.square_at(position));
        if square != self.hover {
            self.hover = square;
            if self.selected.is_some() || self.selected_drop.is_some() {
                cx.notify();
            }
        }
    }

    pub(in crate::board) fn release(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        // A Shift-drag of the left button draws.
        if self.drawing.is_some() {
            return self.finish_drawing(position, cx);
        }
        let Some(drag) = self.drag.take() else {
            return;
        };
        let target = self.square_at(position);
        if self.state.edit.is_some() {
            // Dragged anywhere on the board, the piece moves there; dragged off it, it is gone.
            if drag.moved || far(drag.start, position) {
                match target {
                    Some(to) if to == drag.from => {}
                    Some(to) => {
                        self.pieces.discard_piece_at(drag.from);
                        self.pieces.set_piece_at(to, drag.piece);
                        self.edited(cx);
                    }
                    None => {
                        self.pieces.discard_piece_at(drag.from);
                        self.edited(cx);
                    }
                }
            }
            cx.notify();
            return;
        }
        // As Chessground's `end`: a premove waiting goes, and a drag that left its square moves
        // there, premoves there or lets go. The moves of a quick drag may all have come before
        // the board was listening.
        // The premove queue keeps its line while a piece is picked up to add to it.
        if !self.queue_mode {
            self.clear_queue();
        }
        let started = drag.moved || far(drag.start, position);
        if let Some(to) = target
            && started
            && to != drag.from
        {
            self.selected = None;
            if self.reaches(drag.from, to) {
                self.dragged = true;
                self.play_move(drag.from, to, false, false, cx);
            } else if self.premoves_to(drag.from, to) {
                self.dragged = true;
                self.queue(drag.from, to);
                self.ask_pre_promotion(cx);
            }
        }
        // Let go of a piece pressed again, or dragged away and back or off the board.
        if (drag.again || drag.left) && (target == Some(drag.from) || target.is_none()) {
            self.selected = None;
        }
        cx.notify();
    }
}

/// The pointer on the board, as Chessground's `drag.ts` and `board.ts` answer it.
#[cfg(test)]
mod pointer_tests {
    use super::super::{BoardEvent, BoardState, ChessBoard, apply_move, board_of};
    use gpui_kit::{
        AppContext as _, Bounds, Entity, MouseDownEvent, Point, TestAppContext, point, px, size,
    };
    use shakmaty::{Color, Square};
    use std::cell::RefCell;
    use std::rc::Rc;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    /// A board 800 px across, White to move and to premove, and the moves it sends.
    fn board(cx: &mut TestAppContext, fen: &str) -> (Entity<ChessBoard>, Rc<RefCell<Vec<String>>>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::settings::init_for_tests(cx);
        });
        let board = cx.new(|_| {
            let position =
                kchess_domain::rules::setup_start(kchess_domain::variant::Variant::Standard, fen)
                    .expect("a position");
            let mut state = BoardState::of(&position, Color::White, Some(Color::White), None);
            state.premove = Some(Color::White);
            let board = ChessBoard::new(state);
            board
                .bounds
                .set(Bounds::new(Point::default(), size(px(800.), px(800.))));
            board
        });
        let moves = Rc::new(RefCell::new(Vec::new()));
        let sent = moves.clone();
        cx.update(|cx| {
            cx.subscribe(&board, move |_, event, _| {
                if let BoardEvent::Move(uci) = event {
                    sent.borrow_mut().push(uci.clone());
                }
            })
            .detach();
        });
        (board, moves)
    }

    fn at(square: Square) -> Point<gpui_kit::Pixels> {
        let (file, rank) = (u32::from(square.file()), u32::from(square.rank()));
        point(
            px(file as f32 * 100. + 50.),
            px((7 - rank) as f32 * 100. + 50.),
        )
    }

    fn press(board: &Entity<ChessBoard>, square: Square, cx: &mut TestAppContext) {
        board.update(cx, |board, cx| {
            let event = MouseDownEvent {
                position: at(square),
                click_count: 1,
                ..MouseDownEvent::default()
            };
            board.press(&event, cx);
        });
    }

    fn drag_to(board: &Entity<ChessBoard>, squares: &[Square], cx: &mut TestAppContext) {
        board.update(cx, |board, cx| {
            for square in squares {
                board.pointer_moved(at(*square), cx);
            }
        });
    }

    fn release(board: &Entity<ChessBoard>, square: Square, cx: &mut TestAppContext) {
        board.update(cx, |board, cx| board.release(at(square), cx));
    }

    fn click(board: &Entity<ChessBoard>, square: Square, cx: &mut TestAppContext) {
        press(board, square, cx);
        release(board, square, cx);
    }

    /// A clicked move slid in from its square and a dragged one landed where it was let go
    /// (`anim` wraps only `selectSquare`); the piece pressed next lifts at once only after a
    /// drag (`autoDistance && stats.dragged`).
    #[gpui_kit::test]
    fn a_clicked_move_slides_and_a_dragged_one_lands(cx: &mut TestAppContext) {
        let (clicked, moves) = board(cx, START);
        click(&clicked, Square::E2, cx);
        click(&clicked, Square::E4, cx);
        assert_eq!(*moves.borrow(), ["e2e4"]);
        clicked.update(cx, |board, _| {
            assert!(board.animation.is_some(), "a clicked move slides");
            assert!(!board.dragged);
        });
        let (dragged, moves) = board(cx, START);
        press(&dragged, Square::E2, cx);
        drag_to(&dragged, &[Square::E3, Square::E4], cx);
        release(&dragged, Square::E4, cx);
        assert_eq!(*moves.borrow(), ["e2e4"]);
        dragged.update(cx, |board, _| {
            assert!(board.animation.is_none(), "a dragged move is already there");
            assert!(board.dragged);
        });
        press(&dragged, Square::G1, cx);
        dragged.update(cx, |board, _| {
            assert!(
                board.drag.as_ref().is_some_and(|drag| drag.moved),
                "lifted at once"
            );
        });
    }

    /// The move played, the turn passed at once (`baseUserMove`): nothing more moves, and a
    /// premove can be queued before the page has answered.
    #[gpui_kit::test]
    fn the_turn_passes_with_the_move_so_a_premove_can_follow(cx: &mut TestAppContext) {
        let (board, moves) = board(cx, START);
        click(&board, Square::E2, cx);
        click(&board, Square::E4, cx);
        click(&board, Square::G1, cx);
        click(&board, Square::F3, cx);
        assert_eq!(
            *moves.borrow(),
            ["e2e4"],
            "the knight's move waits for its turn"
        );
        board.update(cx, |board, _| {
            assert_eq!(board.state.movable, None);
            assert_eq!(board.queued, [(Square::G1, Square::F3)]);
        });
    }

    /// A premove waiting went once another piece was picked up and let go (`drag.end`
    /// `unsetPremove`), and the piece stayed selected.
    #[gpui_kit::test]
    fn picking_up_another_piece_takes_back_the_premove(cx: &mut TestAppContext) {
        let (board, _) = board(cx, START);
        click(&board, Square::E2, cx);
        click(&board, Square::E4, cx);
        click(&board, Square::G1, cx);
        click(&board, Square::F3, cx);
        click(&board, Square::B1, cx);
        board.update(cx, |board, _| {
            assert_eq!(board.queued, []);
            assert_eq!(board.selected, Some(Square::B1));
        });
    }

    /// A piece dragged off its square and back is let go of (`keyHasChanged`); one only
    /// pressed stays selected, and pressed again lets go.
    #[gpui_kit::test]
    fn a_piece_dragged_away_and_back_is_let_go(cx: &mut TestAppContext) {
        let (board, moves) = board(cx, START);
        press(&board, Square::E2, cx);
        drag_to(&board, &[Square::E3, Square::E2], cx);
        release(&board, Square::E2, cx);
        board.update(cx, |board, _| assert_eq!(board.selected, None));
        click(&board, Square::E2, cx);
        board.update(cx, |board, _| assert_eq!(board.selected, Some(Square::E2)));
        click(&board, Square::E2, cx);
        board.update(cx, |board, _| assert_eq!(board.selected, None));
        assert!(moves.borrow().is_empty());
    }

    /// An arrow drawn toward a square off every line from its start ends on the nearest square
    /// that is on one (`getSnappedKeyAtDomPos`); once the pointer has left the board it ends
    /// where it is let go. Ctrl keeps a queued premove while drawing.
    #[gpui_kit::test]
    fn an_arrow_snaps_to_a_line_from_its_square(cx: &mut TestAppContext) {
        let (board, _) = board(cx, START);
        let right = |square: Square, control: bool| MouseDownEvent {
            button: gpui_kit::MouseButton::Right,
            position: at(square),
            modifiers: gpui_kit::Modifiers {
                control,
                ..Default::default()
            },
            click_count: 1,
            ..MouseDownEvent::default()
        };
        // g5, nudged toward h5: no line from e2 reaches g5, and h5 is the nearest that does.
        let near_g5 = at(Square::G5) + point(px(20.), px(-20.));
        board.update(cx, |board, cx| {
            board.right_press(&right(Square::E2, false), cx);
            board.draw_to(near_g5, cx);
            board.finish_drawing(near_g5, cx);
            assert_eq!(
                board.drawn.last().map(|d| (d.from, d.to)),
                Some((Square::E2, Square::H5))
            );
            board.right_press(&right(Square::E2, false), cx);
            board.draw_to(point(px(900.), px(900.)), cx);
            board.finish_drawing(near_g5, cx);
            assert_eq!(
                board.drawn.last().map(|d| (d.from, d.to)),
                Some((Square::E2, Square::G5))
            );
        });
        click(&board, Square::E2, cx);
        click(&board, Square::E4, cx);
        click(&board, Square::G1, cx);
        click(&board, Square::F3, cx);
        board.update(cx, |board, cx| {
            board.right_press(&right(Square::A7, true), cx);
            board.finish_drawing(at(Square::A7), cx);
            assert_eq!(
                board.queued,
                [(Square::G1, Square::F3)],
                "Ctrl keeps the premove"
            );
            board.right_press(&right(Square::A7, false), cx);
            board.finish_drawing(at(Square::A7), cx);
            assert_eq!(board.queued, []);
        });
    }

    /// The pawn stood on the last rank, its turn over, while the picker asked; the piece picked
    /// took its place, and closing the picker put the pawn back.
    #[gpui_kit::test]
    fn the_pawn_waits_on_the_last_rank_while_the_picker_asks(cx: &mut TestAppContext) {
        use shakmaty::{Piece, Role};
        let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
        let pawn = Piece {
            color: Color::White,
            role: Role::Pawn,
        };
        let (board, moves) = board(cx, fen);
        click(&board, Square::A7, cx);
        click(&board, Square::A8, cx);
        board.update(cx, |board, cx| {
            assert_eq!(board.promotion, Some((Square::A7, Square::A8)));
            assert_eq!(board.pieces.piece_at(Square::A8), Some(pawn));
            assert_eq!(board.state.movable, None);
            board.promote(Role::Knight, cx);
            assert_eq!(
                board.pieces.piece_at(Square::A8).map(|p| p.role),
                Some(Role::Knight)
            );
        });
        assert_eq!(*moves.borrow(), ["a7a8n"]);
        let (board, moves) = board_and_cancel(cx, fen);
        board.update(cx, |board, _| {
            assert_eq!(board.pieces.piece_at(Square::A7), Some(pawn));
            assert_eq!(board.pieces.piece_at(Square::A8), None);
            assert_eq!(board.state.movable, Some(Color::White));
        });
        assert!(moves.borrow().is_empty());
    }

    fn board_and_cancel(
        cx: &mut TestAppContext,
        fen: &str,
    ) -> (Entity<ChessBoard>, Rc<RefCell<Vec<String>>>) {
        let (board, moves) = board(cx, fen);
        click(&board, Square::A7, cx);
        click(&board, Square::A8, cx);
        board.update(cx, |board, cx| board.cancel_promotion(cx));
        (board, moves)
    }

    /// A promotion premove asked which piece as it was queued when Ctrl was held (lila's
    /// `ctrlKey`), showed the piece waiting, and became it once the turn came; without Ctrl it
    /// is a queen at once, as Settings have it.
    #[gpui_kit::test]
    fn a_promotion_premove_asks_when_it_is_queued(cx: &mut TestAppContext) {
        use shakmaty::Role;
        let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
        let (board, moves) = board(cx, fen);
        click(&board, Square::E1, cx);
        click(&board, Square::E2, cx);
        click(&board, Square::A7, cx);
        board.update(cx, |board, cx| {
            let event = MouseDownEvent {
                position: at(Square::A8),
                modifiers: gpui_kit::Modifiers {
                    control: true,
                    ..Default::default()
                },
                click_count: 1,
                ..MouseDownEvent::default()
            };
            board.press(&event, cx);
            board.release(at(Square::A8), cx);
            assert_eq!(board.queued, [(Square::A7, Square::A8)]);
            assert!(board.promotion_pre, "the picker asks for the premove");
            board.promote(Role::Knight, cx);
            assert_eq!(
                board.queued,
                [(Square::A7, Square::A8)],
                "the premove stays"
            );
            // Black answers, and the premove plays as the knight chosen.
            let position = kchess_domain::rules::setup_start(
                kchess_domain::variant::Variant::Standard,
                "3k4/P7/8/8/8/8/4K3/8 w - - 0 2",
            )
            .expect("a position");
            board.set_state(
                BoardState::of(&position, Color::White, Some(Color::White), None),
                cx,
            );
        });
        assert_eq!(*moves.borrow(), ["e1e2", "a7a8n"]);
        let (board, moves) = self::board(cx, fen);
        for square in [Square::E1, Square::E2, Square::A7, Square::A8] {
            click(&board, square, cx);
        }
        board.update(cx, |board, _| {
            assert_eq!(board.promotion, None, "no picker without Ctrl");
            assert_eq!(board.pre_promotion, [(Square::A7, Square::A8, Role::Queen)]);
        });
        assert_eq!(*moves.borrow(), ["e1e2"]);
    }

    /// Blindfold play hid the piece being dragged and its ghost too, which showed where every
    /// other piece was hidden; with Highlight off the ghost goes and the piece stays, as
    /// Lichess's `showGhost` follows that setting.
    #[gpui_kit::test]
    fn blindfold_and_highlight_hide_what_lichess_hides(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let settings = cx.update(|cx| {
            gpui_kit::init(cx);
            let settings = kchess_ui_app::settings::init_for_tests(cx);
            let colors = kchess_ui::theme::colors("kchess", &[], false);
            cx.set_global(kchess_ui::theme::Palette::of(&colors, false));
            settings
        });
        for (blindfold, highlight, held, ghost) in [
            (false, true, true, true),
            (true, true, false, false),
            (false, false, true, false),
        ] {
            settings.update(cx, |settings, cx| {
                settings.update(|s| s.frontend.highlight_moves = highlight, cx)
            });
            let window = cx.add_window(|_, _| {
                let position = kchess_domain::rules::setup_start(
                    kchess_domain::variant::Variant::Standard,
                    START,
                )
                .expect("a position");
                let mut state = BoardState::of(&position, Color::White, Some(Color::White), None);
                state.blindfold = blindfold;
                ChessBoard::new(state)
            });
            cx.run_until_parked();
            let shown = window
                .update(cx, |board, window, cx| {
                    board
                        .bounds
                        .set(Bounds::new(Point::default(), size(px(800.), px(800.))));
                    let e2 = at(Square::E2);
                    let side = px(100.);
                    let event = MouseDownEvent {
                        position: e2,
                        click_count: 1,
                        ..MouseDownEvent::default()
                    };
                    board.press(&event, cx);
                    board.pointer_moved(e2 + point(side, -side), cx);
                    window.refresh();
                })
                .and_then(|_| {
                    cx.run_until_parked();
                    window.update(cx, |_, window, _| {
                        (
                            window.try_find("board-held").is_some(),
                            window.try_find("board-ghost").is_some(),
                        )
                    })
                })
                .expect("the window");
            assert_eq!(
                shown,
                (held, ghost),
                "blindfold {blindfold}, highlight {highlight}"
            );
        }
    }

    /// The page drew the position again with new marks (the Analysis board does on every engine
    /// update) before answering the move: the move stayed, and the picker with it. The same
    /// position with the turn changed is a refusal, and the move went back without sliding on.
    #[gpui_kit::test]
    fn a_redraw_keeps_the_move_and_a_refusal_takes_it_back(cx: &mut TestAppContext) {
        use shakmaty::Role;
        let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
        let (board, _) = board(cx, fen);
        click(&board, Square::A7, cx);
        click(&board, Square::A8, cx);
        board.update(cx, |board, cx| {
            let mut marked = board.given.clone();
            marked
                .arrows
                .push(crate::board::Arrow::hint(Square::E1, Square::E2));
            board.set_state(marked, cx);
            assert_eq!(
                board.promotion,
                Some((Square::A7, Square::A8)),
                "the picker stays"
            );
            assert_eq!(
                board.pieces.piece_at(Square::A8).map(|p| p.role),
                Some(Role::Pawn)
            );
            assert_eq!(board.state.movable, None);
            assert_eq!(board.state.arrows.len(), 1, "the new marks show");
            let mut refused = board.given.clone();
            refused.movable = None;
            refused.dests.clear();
            board.set_state(refused, cx);
            assert_eq!(board.pieces.piece_at(Square::A8), None);
            assert_eq!(
                board.pieces.piece_at(Square::A7).map(|p| p.role),
                Some(Role::Pawn)
            );
        });
        let (board, _) = self::board(cx, START);
        click(&board, Square::E2, cx);
        click(&board, Square::E4, cx);
        board.update(cx, |board, cx| {
            assert!(board.animation.is_some());
            board.undo_move(cx);
            assert!(
                board.animation.is_none(),
                "no slide over the piece put back"
            );
        });
    }

    /// A premove played as the opponent's move slid in, and slid itself (Chessground's plan is
    /// replaced), where the running slide used to stop both.
    #[gpui_kit::test]
    fn a_premove_slides_when_it_plays(cx: &mut TestAppContext) {
        let (board, moves) = board(cx, START);
        for square in [Square::E2, Square::E4, Square::G1, Square::F3] {
            click(&board, square, cx);
        }
        // The player's own slide is over before the opponent answers.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        board.update(cx, |board, cx| {
            let position = kchess_domain::rules::setup_start(
                kchess_domain::variant::Variant::Standard,
                "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            )
            .expect("a position");
            board.set_state(
                BoardState::of(&position, Color::White, Some(Color::White), None),
                cx,
            );
            let sliding = board
                .animation
                .as_ref()
                .map(|a| a.moves.iter().map(|m| (m.1, m.2)).collect::<Vec<_>>());
            assert_eq!(sliding, Some(vec![(Square::G1, Square::F3)]));
        });
        assert_eq!(*moves.borrow(), ["e2e4", "g1f3"]);
    }

    /// The piece chosen for a promotion premove went with it: taken back and queued again, the
    /// picker asks afresh, with no knight left waiting from before.
    #[gpui_kit::test]
    fn a_premove_taken_back_forgets_its_piece(cx: &mut TestAppContext) {
        use shakmaty::Role;
        let fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1";
        let (board, _) = board(cx, fen);
        click(&board, Square::E1, cx);
        click(&board, Square::E2, cx);
        click(&board, Square::A7, cx);
        board.update(cx, |board, cx| {
            let event = MouseDownEvent {
                position: at(Square::A8),
                modifiers: gpui_kit::Modifiers {
                    control: true,
                    ..Default::default()
                },
                click_count: 1,
                ..MouseDownEvent::default()
            };
            board.press(&event, cx);
            board.release(at(Square::A8), cx);
            board.promote(Role::Knight, cx);
            assert!(board.let_go(cx), "Escape takes the premove back");
        });
        click(&board, Square::A7, cx);
        board.update(cx, |board, cx| {
            let event = MouseDownEvent {
                position: at(Square::A8),
                modifiers: gpui_kit::Modifiers {
                    control: true,
                    ..Default::default()
                },
                click_count: 1,
                ..MouseDownEvent::default()
            };
            board.press(&event, cx);
            board.release(at(Square::A8), cx);
            assert!(board.promotion_pre, "the picker asks again");
            assert_eq!(board.pre_promotion, []);
        });
    }

    /// With Black at the bottom, White's picker hangs from the bottom edge, queen lowest: Up
    /// goes to the knight above it.
    #[gpui_kit::test]
    fn the_pickers_arrows_follow_its_column(cx: &mut TestAppContext) {
        let (board, _) = board(cx, "4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
        board.update(cx, |board, cx| {
            board.promotion = Some((Square::A7, Square::A8));
            board.state.orientation = Color::Black;
            assert!(board.keyboard("up", cx));
            assert_eq!(board.promotion_choice, 1, "the knight");
            board.state.orientation = Color::White;
            board.promotion_choice = 0;
            assert!(board.keyboard("down", cx));
            assert_eq!(board.promotion_choice, 1, "the knight, under the queen");
        });
    }

    /// The page's position after `fen`, White playing and premoving.
    fn answer(board: &Entity<ChessBoard>, fen: &str, cx: &mut TestAppContext) {
        board.update(cx, |board, cx| {
            let position =
                kchess_domain::rules::setup_start(kchess_domain::variant::Variant::Standard, fen)
                    .expect("a position");
            let mut state = BoardState::of(&position, Color::White, Some(Color::White), None);
            state.premove = Some(Color::White);
            board.set_state(state, cx);
        });
    }

    fn queue_on(cx: &mut TestAppContext) {
        cx.update(|cx| kchess_ui_app::settings::change(cx, |s| s.frontend.premove_queue = true));
    }

    /// With Settings' premove queue, premoves line up, each planned where the one before
    /// leaves the pieces (the knight premoved to f3 goes on from there), and each plays as its
    /// turn comes.
    #[gpui_kit::test]
    fn queued_premoves_play_one_a_turn(cx: &mut TestAppContext) {
        let (board, moves) = board(cx, START);
        queue_on(cx);
        for square in [
            Square::E2,
            Square::E4,
            Square::G1,
            Square::F3,
            Square::F3,
            Square::G5,
        ] {
            click(&board, square, cx);
        }
        board.update(cx, |board, _| {
            assert_eq!(
                board.queued,
                [(Square::G1, Square::F3), (Square::F3, Square::G5)]
            );
            assert!(
                board.planned().piece_at(Square::G5).is_some(),
                "the knight as planned"
            );
        });
        answer(
            &board,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            cx,
        );
        board.update(cx, |board, _| {
            assert_eq!(board.queued, [(Square::F3, Square::G5)])
        });
        answer(
            &board,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
            cx,
        );
        assert_eq!(
            *moves.borrow(),
            ["e2e4", "g1f3"],
            "the next waits for its turn"
        );
        answer(
            &board,
            "rnbqkbnr/ppp2ppp/3p4/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3",
            cx,
        );
        assert_eq!(*moves.borrow(), ["e2e4", "g1f3", "f3g5"]);
        board.update(cx, |board, _| assert!(board.queued.is_empty()));
    }

    /// A queued premove the opponent's move made impossible goes, and every one after it, as
    /// the line no longer stands.
    #[gpui_kit::test]
    fn a_premove_made_impossible_drops_the_rest(cx: &mut TestAppContext) {
        let (board, moves) = board(cx, START);
        queue_on(cx);
        for square in [
            Square::E2,
            Square::E4,
            Square::E4,
            Square::E5,
            Square::E5,
            Square::E6,
        ] {
            click(&board, square, cx);
        }
        board.update(cx, |board, _| assert_eq!(board.queued.len(), 2));
        // Black blocks the pawn.
        answer(
            &board,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            cx,
        );
        assert_eq!(*moves.borrow(), ["e2e4"]);
        board.update(cx, |board, _| assert!(board.queued.is_empty()));
    }

    /// Without the queue, as on Lichess, a new premove replaces the one waiting.
    #[gpui_kit::test]
    fn without_the_queue_a_premove_replaces_the_last(cx: &mut TestAppContext) {
        let (board, _) = board(cx, START);
        for square in [
            Square::E2,
            Square::E4,
            Square::G1,
            Square::F3,
            Square::B1,
            Square::C3,
        ] {
            click(&board, square, cx);
        }
        board.update(cx, |board, _| {
            assert_eq!(board.queued, [(Square::B1, Square::C3)])
        });
    }

    /// Castling put the rook beside the king, the king dragged onto its rook castled too, and a
    /// pawn taken en passant left the board, all before the page's next position.
    #[test]
    fn castling_and_en_passant_move_both_pieces_at_once() {
        let castles = "4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1";
        for (to, king, rook, empty) in [
            (Square::G1, Square::G1, Square::F1, Square::H1),
            (Square::H1, Square::G1, Square::F1, Square::H1),
            (Square::C1, Square::C1, Square::D1, Square::A1),
            (Square::A1, Square::C1, Square::D1, Square::A1),
        ] {
            let mut pieces = board_of(castles);
            apply_move(&mut pieces, Square::E1, to, None);
            assert_eq!(
                pieces.piece_at(king).map(|p| p.role),
                Some(shakmaty::Role::King),
                "{to}"
            );
            assert_eq!(
                pieces.piece_at(rook).map(|p| p.role),
                Some(shakmaty::Role::Rook),
                "{to}"
            );
            assert_eq!(pieces.piece_at(empty), None, "{to}");
            assert_eq!(pieces.piece_at(Square::E1), None, "{to}");
        }
        let mut pieces = board_of("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1");
        apply_move(&mut pieces, Square::E5, Square::D6, None);
        assert_eq!(pieces.piece_at(Square::D5), None);
        assert!(pieces.piece_at(Square::D6).is_some());
    }
}
