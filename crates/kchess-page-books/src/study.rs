//! The diagram set up on the board: read from its picture, played on from there, its side to
//! move switched, and stepped through to the book's next or previous diagram.

use gpui_kit::component::button::Button;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui_reader::book;
use kchess_ui_reader::picture::Recognised;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position as _, Square};

use crate::board::{Arrow, BoardState, Circle};
use crate::pages::Then;
use crate::{BooksPage, DIAGRAM_GAP, DIAGRAM_ROW};

/// The position set up from a diagram, and the moves played from it.
pub(crate) struct Study {
    /// The page and the diagram's place among the page's.
    pub(crate) page: usize,
    pub(crate) diagram: usize,
    pub(crate) start: VariantPosition,
    pub(crate) orientation: Color,
    /// Squares the picture was read with little certainty, ringed until a move is played.
    pub(crate) doubtful: Vec<Square>,
    /// Each move as UCI and SAN, and the position after it.
    pub(crate) moves: Vec<(String, String, VariantPosition)>,
}

impl Study {
    pub(crate) fn position(&self) -> &VariantPosition {
        self.moves
            .last()
            .map_or(&self.start, |(_, _, position)| position)
    }

    pub(crate) fn start_fen(&self) -> String {
        kchess_domain::rules::make_fen(&self.start)
    }
}

impl BooksPage {
    /// Set up diagram `index` of page `page` on the board, read off the main thread.
    pub(crate) fn choose(
        &mut self,
        page: usize,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, book)) = &self.book else {
            return;
        };
        let Some(drawn) = self.drawn.get(&page) else {
            return;
        };
        let Some(&area) = drawn.diagrams.get(index) else {
            return;
        };
        let (book, drawn) = (book.clone(), drawn.clone());
        self.restore = None;
        self.reading_diagram = Some((page, index));
        let read = cx.background_spawn(async move { book::read_diagram(&book, &drawn, area) });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                this.reading = None;
                this.reading_diagram = None;
                match read {
                    Ok(read) => this.set_up(page, index, &read, cx),
                    Err(refusal) => {
                        crate::log::write(
                            kchess_contracts::Level::Info,
                            "books",
                            &format!("a diagram was not read: {refusal}"),
                        );
                        this.problem = Some(text::books::THAT_DIAGRAM_COULD_NOT_BE_READ.into());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The board on a diagram's position as read.
    fn set_up(&mut self, page: usize, diagram: usize, read: &Recognised, cx: &mut Context<Self>) {
        let orientation = if read.white_at_bottom {
            Color::White
        } else {
            Color::Black
        };
        let Some(start) = kchess_domain::rules::setup_start(Variant::Standard, &read.fen) else {
            self.problem = Some(text::books::THAT_POSITION_IS_NOT_ONE_CHESS.into());
            self.study = None;
            let mut state = BoardState::shown(&read.fen, Variant::Standard, orientation, None);
            state.circles = read.doubtful.iter().map(|&at| Circle::yellow(at)).collect();
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
            self.unreadable_fen = Some((read.fen.clone(), orientation, read.doubtful.clone()));
            return;
        };
        self.problem = None;
        self.unreadable_fen = None;
        self.left_at(cx, |book| book.diagram = Some((page, diagram)));
        self.study = Some(Study {
            page,
            diagram,
            start,
            orientation,
            doubtful: read.doubtful.clone(),
            moves: Vec::new(),
        });
        self.changed(cx);
    }

    /// The diagram after or before the one on the board, on this page or the next or last: from
    /// the page read, or from the diagram on the board while its page is in view.
    fn step_diagram(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let viewport = self.list.viewport_bounds();
        let on_board = self
            .study
            .as_ref()
            .map(|study| (study.page, study.diagram))
            .filter(|&(page, _)| {
                self.list
                    .bounds_for_item(page)
                    .is_some_and(|item| item.intersects(&viewport))
            });
        let page = on_board.map_or(self.page, |(page, _)| page);
        let then = if forward { Then::First } else { Then::Last };
        let Some(drawn) = self.drawn.get(&page) else {
            // Not drawn yet: its first or last diagram once it is.
            self.then = Some((page, then));
            return self.read_on(page, window, cx);
        };
        let count = drawn.diagrams.len();
        let next = match (on_board.map(|(_, diagram)| diagram), forward) {
            (Some(at), true) if at + 1 < count => Some(at + 1),
            (Some(at), false) if at > 0 => Some(at - 1),
            (None, true) if count > 0 => Some(0),
            (None, false) if count > 0 => Some(count - 1),
            _ => None,
        };
        if let Some(next) = next {
            self.reveal(page, next);
            return self.choose(page, next, window, cx);
        }
        // On to the next page with diagrams' first, or the last page's last.
        let page = if forward {
            Some(page + 1).filter(|&page| page < self.page_count())
        } else {
            page.checked_sub(1)
        };
        if let Some(page) = page {
            self.then = Some((page, then));
            self.go_to(page, window, cx);
        }
    }

    /// Play `moves` (UCI) on the board's position, as far as they are legal.
    pub(crate) fn play(&mut self, moves: &[String], cx: &mut Context<Self>) {
        let Some(study) = &mut self.study else {
            // No diagram set up: the board played the move at once, and it goes back.
            self.board.update(cx, |board, cx| board.undo_move(cx));
            return;
        };
        for uci in moves {
            let position = study.position().clone();
            let Some(legal) = kchess_domain::rules::parse_uci(uci)
                .and_then(|uci| kchess_domain::rules::legal_move(&position, uci))
            else {
                break;
            };
            let mut after = position;
            let san = kchess_domain::rules::san_and_play(&mut after, legal);
            study.moves.push((uci.clone(), san, after));
        }
        self.changed(cx);
    }

    pub(crate) fn take_back(&mut self, cx: &mut Context<Self>) {
        if let Some(study) = &mut self.study {
            study.moves.pop();
        }
        self.changed(cx);
    }

    /// Back to the position after the `ply`th move from the diagram, the moves after it taken back.
    pub(crate) fn back_to(&mut self, ply: usize, cx: &mut Context<Self>) {
        let Some(study) = &mut self.study else {
            return;
        };
        if ply >= study.moves.len() {
            return;
        }
        study.moves.truncate(ply);
        self.changed(cx);
    }

    pub(crate) fn restart(&mut self, cx: &mut Context<Self>) {
        if let Some(study) = &mut self.study {
            study.moves.clear();
        }
        self.changed(cx);
    }

    /// The other side to move in the diagram: books say which in the text, which is not read.
    pub(crate) fn switch_side(&mut self, cx: &mut Context<Self>) {
        let Some(study) = &mut self.study else {
            return;
        };
        let fen: Vec<String> = kchess_domain::rules::make_fen(&study.start)
            .split_whitespace()
            .enumerate()
            .map(|(field, value)| match (field, value) {
                (1, "w") => "b".into(),
                (1, _) => "w".into(),
                // An en passant square belongs to the side that was to move.
                (3, _) => "-".into(),
                _ => value.into(),
            })
            .collect();
        let fen = fen.join(" ");
        match kchess_domain::rules::setup_start(Variant::Standard, &fen) {
            Some(start) => {
                study.start = start;
                study.moves.clear();
                self.problem = None;
            }
            None => {
                self.problem = Some(text::books::THE_SIDE_TO_MOVE_CANNOT_BE.into());
            }
        }
        self.changed(cx);
    }

    pub(crate) fn flip(&mut self, cx: &mut Context<Self>) {
        if let Some(study) = &mut self.study {
            study.orientation = !study.orientation;
        }
        self.changed(cx);
    }

    /// The position on the board, for the board editor: to set right what was misread.
    pub(crate) fn to_edit(&self) -> Option<(Setup, Color)> {
        let (fen, orientation) = match (&self.study, &self.unreadable_fen) {
            (Some(study), _) => (
                kchess_domain::rules::make_fen(study.position()),
                study.orientation,
            ),
            (None, Some((fen, orientation, _))) => (fen.clone(), *orientation),
            (None, None) => return None,
        };
        let setup = Setup {
            variant: Variant::Standard,
            fen,
        };
        Some((setup, orientation))
    }

    /// The position on the board, with the moves played, for the analysis board.
    pub(crate) fn to_analyse(&self) -> Option<(Setup, Color)> {
        let study = self.study.as_ref()?;
        let setup = Setup {
            variant: Variant::Standard,
            fen: kchess_domain::rules::make_fen(study.position()),
        };
        Some((setup, study.orientation))
    }

    /// The game on the board has ended, saying how.
    pub(crate) fn ended(&self) -> Option<&'static str> {
        let position = self.study.as_ref()?.position();
        if position.is_checkmate() {
            Some(text::books::CHECKMATE.as_str())
        } else if position.is_stalemate() {
            Some(text::books::STALEMATE.as_str())
        } else if position.is_insufficient_material() {
            Some(text::books::DRAW.as_str())
        } else {
            None
        }
    }

    /// The study changed: the board and the engine follow.
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.engine_changed(cx);
    }

    /// The board drawn from the study: its position, movable by the side to move, the last move,
    /// the doubtful squares ringed before a move is played, and the engine's arrows.
    pub(crate) fn redraw_board(&mut self, cx: &mut Context<Self>) {
        let Some(study) = &self.study else {
            return;
        };
        let position = study.position();
        let last = study
            .moves
            .last()
            .and_then(|(uci, _, _)| crate::board::last_squares(uci));
        let mut state = BoardState::of(position, study.orientation, Some(position.turn()), last);
        if study.moves.is_empty() {
            state.circles = study
                .doubtful
                .iter()
                .map(|&at| Circle::yellow(at))
                .collect();
        }
        if self.engine_active(cx) {
            state.arrows = self
                .engine
                .lines()
                .iter()
                .enumerate()
                .filter_map(|(rank, line)| {
                    let uci = line.pv.first()?;
                    let square =
                        |range: std::ops::Range<usize>| uci.get(range)?.parse::<Square>().ok();
                    Some(Arrow::engine(square(0..2)?, square(2..4)?, rank))
                })
                .collect();
        }
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
    }

    /// The board, and under it the way through the book's diagrams.
    pub(crate) fn render_board(
        &self,
        board_side: Pixels,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(DIAGRAM_GAP)
            .child(
                div()
                    .w(board_side)
                    .flex_none()
                    .child(crate::board::cached(&self.board)),
            )
            .child(
                h_flex()
                    .w(board_side)
                    .h(DIAGRAM_ROW - DIAGRAM_GAP)
                    .justify_center()
                    .gap(space::S)
                    // Held open without a book, so the board keeps its size.
                    .when(self.book.is_some(), |row| {
                        row.child(
                            Button::new("books-previous-diagram")
                                .outline()
                                .icon(icon("skip-back"))
                                .label(text::books::PREVIOUS)
                                .accessibility_label(text::books::PREVIOUS_DIAGRAM)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.step_diagram(false, window, cx)
                                })),
                        )
                        .child(
                            Button::new("books-next-diagram")
                                .outline()
                                .icon(icon("skip-forward"))
                                // gpui-lints: allow(icon_per_label) jumps to the next diagram, past pages
                                .label(text::books::NEXT)
                                .accessibility_label(text::books::NEXT_DIAGRAM)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.step_diagram(true, window, cx)
                                })),
                        )
                    }),
            )
    }
}
