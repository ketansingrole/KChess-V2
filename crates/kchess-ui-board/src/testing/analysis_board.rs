//! A stand-in for the app's analysis board (`crate::analysis::AnalysisBoard`), for the tests of
//! the pages that send it games: it keeps what it was asked to open, in order, and answers what it
//! shows and whether it saves as the test sets.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::{App, Window};
use kchess_domain::links::GameLink;
use kchess_domain::variant::Setup;
use shakmaty::Color;

use crate::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};

/// What the board was asked to open: `Open` as a test compares it. A PGN keeps how it opens and
/// its Lichess id; a game played here, a puzzle and a game to practise keep what names them.
#[derive(Debug, PartialEq)]
pub enum Opened {
    Pgn {
        pgn: String,
        ply: usize,
        orientation: Option<Color>,
        review: bool,
        /// The Lichess game it came from, when it did.
        lichess_id: Option<String>,
        unreadable: bool,
    },
    Position(Option<String>),
    Import(String),
    Played {
        moves: Vec<String>,
        review: bool,
    },
    Setup {
        setup: Setup,
        orientation: Color,
    },
    Line(Vec<String>),
    Study(String),
    NewStudy(String),
    StudyLine {
        study: String,
        chapter: String,
        moves: Vec<String>,
    },
    StudyChanged(String),
    LichessChapter {
        study: String,
        chapter: String,
    },
    Linked(GameLink),
    Exported {
        id: String,
        white: String,
        black: String,
        orientation: Color,
    },
    /// A puzzle by its id, with how many wrong moves were tried.
    Puzzle {
        id: String,
        wrong_moves: usize,
    },
    /// A reviewed game by its key, with how many of its positions.
    Practise {
        game: String,
        items: usize,
    },
}

impl Opened {
    /// A readable PGN opened at its start, facing as the board did, not reviewed, from no
    /// Lichess game.
    pub fn pgn(pgn: impl Into<String>) -> Opened {
        Opened::Pgn {
            pgn: pgn.into(),
            ply: 0,
            orientation: None,
            review: false,
            lichess_id: None,
            unreadable: false,
        }
    }
}

impl From<Open> for Opened {
    fn from(open: Open) -> Opened {
        match open {
            Open::Pgn {
                pgn,
                opening,
                unreadable,
            } => Opened::Pgn {
                pgn,
                ply: opening.ply,
                orientation: opening.orientation,
                review: opening.review,
                lichess_id: opening.origin.and_then(|origin| origin.game_id),
                unreadable,
            },
            Open::Position(fen) => Opened::Position(fen),
            Open::Import(text) => Opened::Import(text),
            Open::Played { game, review } => Opened::Played {
                moves: game.moves,
                review,
            },
            Open::Setup { setup, orientation } => Opened::Setup { setup, orientation },
            Open::Line(moves) => Opened::Line(moves),
            Open::Study(id) => Opened::Study(id),
            Open::NewStudy(name) => Opened::NewStudy(name),
            Open::StudyLine {
                study,
                chapter,
                moves,
            } => Opened::StudyLine {
                study,
                chapter,
                moves,
            },
            Open::StudyChanged(id) => Opened::StudyChanged(id),
            Open::LichessChapter { study, chapter } => Opened::LichessChapter { study, chapter },
            Open::Linked(link) => Opened::Linked(link),
            Open::Exported {
                id,
                white,
                black,
                orientation,
            } => Opened::Exported {
                id,
                white,
                black,
                orientation,
            },
            Open::Puzzle {
                puzzle,
                wrong_moves,
            } => Opened::Puzzle {
                id: puzzle.id,
                wrong_moves: wrong_moves.len(),
            },
            Open::Practise { game, items } => Opened::Practise {
                game: game.key,
                items: items.len(),
            },
        }
    }
}

#[derive(Default)]
struct Kept {
    opened: RefCell<Vec<Opened>>,
    shown: RefCell<Option<Shown>>,
    saving: RefCell<Option<Result<(), kchess_contracts::said::Said>>>,
    saves: Cell<usize>,
}

/// The analysis board as a page's tests stand it in: it keeps what it was asked to open
/// (`opened`), shows what the test says (`show`, nothing at first) and, once it has something to
/// save (`save_with`), answers each save so and counts it (`saves`). Clones share it.
#[derive(Clone, Default)]
pub struct RecordingBoard(Rc<Kept>);

impl RecordingBoard {
    /// A new board, made the app's (`Analysis`).
    pub fn install(cx: &mut App) -> RecordingBoard {
        let board = RecordingBoard::default();
        cx.set_global(Analysis(Rc::new(board.clone())));
        board
    }

    /// What it was asked to open, in order.
    pub fn opened(&self) -> std::cell::Ref<'_, Vec<Opened>> {
        self.0.opened.borrow()
    }

    /// What it shows from now on; `None` for nothing.
    pub fn show(&self, shown: Option<Shown>) {
        *self.0.shown.borrow_mut() = shown;
    }

    /// Saving from now on answers `answer`; `None` when the board has not been made, so has
    /// nothing to save.
    pub fn save_with(&self, answer: Option<Result<(), kchess_contracts::said::Said>>) {
        *self.0.saving.borrow_mut() = answer;
    }

    /// How many saves it made.
    pub fn saves(&self) -> usize {
        self.0.saves.get()
    }
}

impl AnalysisBoard for RecordingBoard {
    fn open(&self, open: Open, _: &mut Window, _: &mut App) {
        self.0.opened.borrow_mut().push(open.into());
    }

    fn shown(&self, _: &mut Window, _: &mut App) -> Option<Shown> {
        self.0.shown.borrow().as_ref().map(|shown| Shown {
            study_id: shown.study_id.clone(),
            pgn: shown.pgn.clone(),
            event: shown.event.clone(),
        })
    }

    fn save_study(&self, _: &mut Window, _: &mut App) -> Option<Saving> {
        let answer = self.0.saving.borrow().clone()?;
        let kept = self.0.clone();
        Some(Box::pin(async move {
            kept.saves.set(kept.saves.get() + 1);
            answer
        }))
    }
}
