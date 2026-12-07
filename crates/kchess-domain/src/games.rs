//! Game sessions: the computer game (and how it plays like people, `human`), the board game with
//! clocks, the board clock and the archive identity. Each is a typed state machine: the frontend
//! holds it, calls its methods with what it knows now (its clock, whether the engine may play), and
//! carries out the effects it returns, in order.

pub mod archive;
pub mod computer;
pub mod human;
pub mod local;
pub mod otb_clock;
pub mod practice;
pub mod session;

use serde::{Deserialize, Serialize};
use shakmaty::Color;
use shakmaty::variant::VariantPosition;

use crate::position::{self, Info};
use crate::records::games::{self as results, GameEnd};
use crate::replay;
use crate::rules;

pub use crate::records::games::Outcome;
pub use crate::variant::Setup;

pub const ILLEGAL_SETUP: &str = "the setup is not a legal position";

/// What the frontend knows when it calls a game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    /// Monotonic milliseconds.
    pub now: f64,
    /// Assistance is allowed: the engine may play.
    pub allowed: bool,
    /// The engine is ready.
    pub ready: bool,
}

/// A clock for one side: minutes and the increment in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Clock {
    pub minutes: f64,
    pub increment: f64,
}

impl Clock {
    /// Whether a saved session may keep it: 0 to 180 minutes and seconds.
    pub fn fits(self) -> bool {
        let fits = |value: f64| (0.0..=180.0).contains(&value);
        fits(self.minutes) && fits(self.increment)
    }

    /// A clock a game may start with: what a saved session keeps. `1e306` minutes made the times
    /// infinite, which are stored as `null` and failed every later move, so the game could only
    /// be reset.
    pub fn checked(self) -> Result<Clock, String> {
        if self.fits() {
            Ok(self)
        } else {
            Err("A clock is 0 to 180 minutes with an increment of 0 to 180 seconds.".into())
        }
    }
}

/// Each side's remaining time in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Times {
    pub white: f64,
    pub black: f64,
}

impl Times {
    pub(crate) fn get(&self, color: Color) -> f64 {
        match color {
            Color::White => self.white,
            Color::Black => self.black,
        }
    }

    pub(crate) fn set(&mut self, color: Color, value: f64) {
        match color {
            Color::White => self.white = value,
            Color::Black => self.black = value,
        }
    }
}

/// A setup, its moves and what they reach: the position, each move in SAN, how it ended, and any
/// draw by repetition or the fifty-move rule. Worked out once per change of the moves, so a page
/// drawing the game never replays it.
#[derive(Clone, Debug)]
pub struct Board {
    setup: Setup,
    moves: Vec<String>,
    sans: Vec<String>,
    position: VariantPosition,
    info: Info,
    draw: Option<String>,
    end: Option<GameEnd>,
}

impl Board {
    /// The board of a setup and its moves; moves past the first illegal one are kept but not
    /// played. An illegal setup is refused.
    pub fn new(setup: Setup, moves: Vec<String>) -> Result<Board, String> {
        let replayed =
            replay::replay_setup(setup.variant, &setup.fen, &moves).ok_or(ILLEGAL_SETUP)?;
        let position = rules::setup_start(setup.variant, &replayed.fen).ok_or(ILLEGAL_SETUP)?;
        let texts: Vec<&str> = moves.iter().map(String::as_str).collect();
        let draw =
            results::setup_draw_reason(setup.variant, &setup.fen, &texts).map(str::to_string);
        let end = results::board_result(&position, setup.variant, draw.as_deref());
        Ok(Board {
            info: position::info(&position),
            sans: replayed
                .played
                .into_iter()
                .map(|played| played.san)
                .collect(),
            setup,
            moves,
            position,
            draw,
            end,
        })
    }

    /// The board of a setup and the moves it can play: the first illegal move and every one
    /// after it are dropped, so a game read back from a save goes on from its last legal move.
    /// `new` keeps them, and a game holding them refused every later move. An illegal setup is
    /// refused.
    pub fn playable(setup: Setup, moves: Vec<String>) -> Result<Board, String> {
        let board = Board::new(setup, moves)?;
        let played = board.sans.len();
        if played == board.moves.len() {
            return Ok(board);
        }
        let Board {
            setup, mut moves, ..
        } = board;
        moves.truncate(played);
        Board::new(setup, moves)
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    pub fn moves(&self) -> &[String] {
        &self.moves
    }

    pub fn position(&self) -> &VariantPosition {
        &self.position
    }

    /// Each move played, in SAN: up to the first illegal one.
    pub fn sans(&self) -> &[String] {
        &self.sans
    }

    pub(crate) fn info(&self) -> &Info {
        &self.info
    }

    /// The side to move.
    pub fn turn(&self) -> Color {
        shakmaty::Position::turn(&self.position)
    }

    /// The repetition or fifty-move draw reached, if any.
    pub(crate) fn draw(&self) -> Option<&str> {
        self.draw.as_deref()
    }

    /// How the position ended the game (or the draw reached); none while it goes on.
    pub(crate) fn end(&self) -> Option<&GameEnd> {
        self.end.as_ref()
    }

    /// The winner the position itself names, if any.
    pub(crate) fn outcome_winner(&self) -> Option<Color> {
        self.end.as_ref().and_then(|end| end.winner)
    }

    /// Who wins when `flagged` runs out of time here: the other side, unless it cannot mate.
    pub(crate) fn timeout_winner(&self, flagged: Color) -> Option<Color> {
        results::timeout_winner(&self.position, flagged)
    }

    /// The board once `uci` is played, with its SAN; none when it is not legal here.
    pub(crate) fn with_move(&self, uci: &str) -> Option<(Board, String)> {
        let mut next = self.moves.clone();
        next.push(uci.to_string());
        let replayed = replay::replay_setup(self.setup.variant, &self.setup.fen, &next)?;
        if replayed.played.len() != next.len() {
            return None;
        }
        let san = replayed.played.last()?.san.clone();
        Some((Board::new(self.setup.clone(), next).ok()?, san))
    }

    /// The side to move after the first `count` moves.
    pub(crate) fn turn_after(&self, count: usize) -> Color {
        let moves = &self.moves[..count.min(self.moves.len())];
        replay::replay_setup_turn(self.setup.variant, &self.setup.fen, moves)
            .map_or(Color::White, |(_, turn)| turn)
    }
}

/// The clock both board games share: each side's time, charged to the side to move while the
/// game says its clock runs, from `turn_started` on the host's clock.
pub(crate) struct Clocking {
    pub times: Option<Times>,
    pub turn_started: f64,
    pub running: bool,
    pub turn: Color,
}

impl Clocking {
    pub(crate) fn remaining(&self, color: Color, at: f64) -> f64 {
        let left = self.times.map_or(0.0, |times| times.get(color));
        if self.running && self.turn == color {
            (left - (at - self.turn_started)).max(0.0)
        } else {
            left
        }
    }

    /// Both sides' time at `at`: what a clock keeps when it stops.
    pub(crate) fn times_at(&self, at: f64) -> Times {
        Times {
            white: self.remaining(Color::White, at),
            black: self.remaining(Color::Black, at),
        }
    }

    /// The side to move, when its time has run out at `at` on a running clock.
    pub(crate) fn out_of_time(&self, at: f64) -> Option<Color> {
        (self.running && self.remaining(self.turn, at) <= 0.0).then_some(self.turn)
    }

    /// The clock once `mover` moves at `at` and gains `increment` milliseconds; none without one.
    pub(crate) fn charged(&self, mover: Color, at: f64, increment: f64) -> Option<Times> {
        let mut times = self.times?;
        let spent = if self.running {
            at - self.turn_started
        } else {
            0.0
        };
        let left = (times.get(mover) - spent).max(0.0);
        times.set(mover, left + increment);
        Some(times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::GameResult;

    /// The board says where its moves lead: the position, a mate's winner and a repetition.
    #[test]
    fn a_board_reads_its_position_winner_and_draw() {
        let moves = |list: &[&str]| list.iter().map(|m| m.to_string()).collect();
        let mate = Board::new(Setup::standard(), moves(&["f2f3", "e7e5", "g2g4", "d8h4"])).unwrap();
        assert_eq!(mate.outcome_winner(), Some(Color::Black));
        assert_eq!(mate.draw(), None);
        assert_eq!(
            shakmaty::Position::board(mate.position()).to_string(),
            "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR"
        );
        let knights = ["g1f3", "g8f6", "f3g1", "f6g8"];
        let repeated: Vec<&str> = knights.iter().chain(&knights).copied().collect();
        let draw = Board::new(Setup::standard(), moves(&repeated)).unwrap();
        assert!(draw.draw().is_some());
        assert_eq!(draw.outcome_winner(), None);
    }

    #[test]
    fn outcomes_read_and_write_as_pgn_tags() {
        for outcome in [
            None,
            Some(Outcome::Wins(Color::White)),
            Some(Outcome::Wins(Color::Black)),
            Some(Outcome::Draw),
        ] {
            assert_eq!(GameResult::from(outcome).outcome(), outcome);
        }
        assert_eq!(
            GameResult::from(Outcome::of(true, None)).as_str(),
            "1/2-1/2"
        );
        assert_eq!(
            GameResult::from(Outcome::of(false, Some(Color::White))).as_str(),
            "*"
        );
    }
}
