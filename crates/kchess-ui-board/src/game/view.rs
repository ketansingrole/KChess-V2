use kchess_domain::games::Board;
use kchess_domain::variant::Setup;
use shakmaty::variant::VariantPosition;
use shakmaty::{Chess, Color, Position as _, Square};

use crate::board::BoardState;

pub fn position_at(setup: &Setup, moves: &[String], ply: usize) -> Option<VariantPosition> {
    let replay = kchess_domain::replay::replay_setup(
        setup.variant,
        &setup.fen,
        &moves[..ply.min(moves.len())],
    )?;
    kchess_domain::rules::setup_start(setup.variant, &replay.fen)
}

pub fn board_position_at(board: &Board, ply: usize) -> Option<VariantPosition> {
    if ply >= board.moves().len() {
        Some(board.position().clone())
    } else {
        position_at(board.setup(), board.moves(), ply)
    }
}

pub fn sans(setup: &Setup, moves: &[String]) -> Vec<String> {
    kchess_domain::replay::replay_setup(setup.variant, &setup.fen, moves)
        .map(|replay| replay.played.into_iter().map(|played| played.san).collect())
        .unwrap_or_default()
}

pub(crate) fn last_move(moves: &[String], ply: usize) -> Option<(Square, Square)> {
    crate::board::last_squares(moves.get(ply.checked_sub(1)?)?)
}

pub fn first_move(setup: &Setup) -> crate::widgets::FirstMove {
    let fields: Vec<&str> = setup.fen.split(' ').collect();
    crate::widgets::FirstMove {
        number: fields
            .get(5)
            .and_then(|number| number.parse().ok())
            .filter(|number| *number > 0)
            .unwrap_or(1),
        black: fields.get(1) == Some(&"b"),
    }
}

pub fn board_state(
    setup: &Setup,
    moves: &[String],
    ply: usize,
    orientation: Color,
    movable: Option<Color>,
) -> BoardState {
    let position =
        position_at(setup, moves, ply).unwrap_or_else(|| VariantPosition::Chess(Chess::default()));
    BoardState::of(&position, orientation, movable, last_move(moves, ply))
}

pub fn turn(position: Option<&VariantPosition>) -> Color {
    position.map_or(Color::White, |position| position.turn())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Back,
    On,
}

impl Way {
    pub(crate) fn from(self, ply: usize, max: usize) -> usize {
        match self {
            Way::Back => ply.saturating_sub(1),
            Way::On => (ply + 1).min(max),
        }
    }
}

pub(crate) fn navigate(key: &str, ply: usize, max: usize) -> Option<usize> {
    match key {
        "left" => Some(Way::Back.from(ply, max)),
        "right" => Some(Way::On.from(ply, max)),
        "up" | "home" => Some(0),
        "down" | "end" => Some(max),
        _ => None,
    }
}

#[derive(Default)]
pub struct Wheel(f32);

impl Wheel {
    const PIXELS_PER_MOVE: f32 = 40.;

    pub(crate) fn turn(&mut self, delta: gpui_kit::Point<gpui_kit::Pixels>) -> Option<Way> {
        if delta.x.abs() > delta.y.abs() {
            return None;
        }
        self.0 -= delta.y.as_f32();
        if self.0.abs() < Self::PIXELS_PER_MOVE {
            return None;
        }
        let way = if self.0 > 0. { Way::On } else { Way::Back };
        self.0 = 0.;
        Some(way)
    }
}

#[cfg(test)]
mod tests {
    use super::{board_position_at, position_at, sans};

    use kchess_domain::games::Board;
    use kchess_domain::variant::{Setup, Variant};

    #[test]
    fn a_boards_moves_and_positions_are_its_replays() {
        let games = [
            (
                Setup::standard(),
                vec!["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"],
            ),
            (Setup::standard(), vec!["e2e4", "e7e5", "e1e3", "d7d5"]),
            (
                Setup {
                    variant: Variant::Crazyhouse,
                    fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1".into(),
                },
                vec!["e2e4", "d7d5", "e4d5", "d8d5", "P@e4"],
            ),
        ];
        for (setup, moves) in games {
            let moves: Vec<String> = moves.into_iter().map(String::from).collect();
            let board = Board::new(setup.clone(), moves.clone()).expect("a legal setup");
            assert_eq!(board.sans(), sans(&setup, &moves), "{moves:?}");
            for ply in 0..=moves.len() + 1 {
                assert_eq!(
                    board_position_at(&board, ply),
                    position_at(&setup, &moves, ply),
                    "{moves:?} at {ply}"
                );
            }
        }
    }
}
