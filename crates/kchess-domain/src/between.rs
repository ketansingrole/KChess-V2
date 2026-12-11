use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Move, Position, Role, Setup};

use crate::rules;

const BUDGET: usize = 400_000;

const MOST_LINES: usize = 16;

const MOST_SQUARES_ONE_MOVE_CHANGES: usize = 4;

pub fn line_between(from: &VariantPosition, to: &Setup, plies: u32) -> Option<Vec<String>> {
    let mut search = Search {
        to,
        moves_change_few_squares: !matches!(from, VariantPosition::Atomic(_)),
        path: Vec::new(),
        found: Vec::new(),
        left: BUDGET,
    };
    search.visit(from, plies)?;
    let found = search.found;
    let line = match found.as_slice() {
        [only] => &only.moves,
        _ => {
            if !half_move_clock_is_trusted(from) {
                return None;
            }
            let mut clocked = found.iter().filter(|line| line.clock_matches);
            match (clocked.next(), clocked.next()) {
                (Some(line), None) => &line.moves,
                _ => return None,
            }
        }
    };
    Some(line.iter().map(rules::make_uci).collect())
}

fn half_move_clock_is_trusted(pos: &VariantPosition) -> bool {
    !matches!(pos, VariantPosition::Crazyhouse(_))
}

struct Line {
    moves: Vec<Move>,
    clock_matches: bool,
}

struct Search<'a> {
    to: &'a Setup,
    moves_change_few_squares: bool,
    path: Vec<Move>,
    found: Vec<Line>,
    left: usize,
}

impl Search<'_> {
    fn visit(&mut self, pos: &VariantPosition, plies: u32) -> Option<()> {
        self.left = self.left.checked_sub(1)?;
        if plies == 0 {
            if self.reached(pos) {
                self.found.push(Line {
                    moves: self.path.clone(),
                    clock_matches: pos.halfmoves() == self.to.halfmoves,
                });
                if self.found.len() > MOST_LINES {
                    return None;
                }
            }
            return Some(());
        }
        let most_changed = MOST_SQUARES_ONE_MOVE_CHANGES * plies as usize;
        if self.moves_change_few_squares && changed(pos, &self.to.board).count() > most_changed {
            return Some(());
        }
        if ended(pos) {
            return Some(());
        }
        for m in pos.legal_moves() {
            let mut next = pos.clone();
            next.play_unchecked(m);
            self.path.push(m);
            let visited = self.visit(&next, plies - 1);
            self.path.pop();
            visited?;
        }
        Some(())
    }

    fn reached(&self, pos: &VariantPosition) -> bool {
        let to = self.to;
        pos.board() == &to.board
            && pos.turn() == to.turn
            && match (pos.pockets(), to.pockets.as_ref()) {
                (Some(ours), Some(theirs)) => ours == theirs,
                _ => true,
            }
            && match (pos.remaining_checks(), to.remaining_checks.as_ref()) {
                (Some(ours), Some(theirs)) => ours == theirs,
                _ => true,
            }
    }
}

fn changed(pos: &VariantPosition, board: &shakmaty::Board) -> Bitboard {
    let ours = pos.board();
    let mut changed = ours.white() ^ board.white();
    for role in Role::ALL {
        changed |= ours.by_role(role) ^ board.by_role(role);
    }
    changed
}

fn ended(pos: &VariantPosition) -> bool {
    match pos {
        VariantPosition::Antichess(_) => pos.us().is_empty(),
        _ => pos.is_variant_end(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::variant::Variant;

    fn played(variant: Variant, fen: &str, uci: &[&str]) -> VariantPosition {
        let mut pos = rules::setup_start(variant, fen).unwrap();
        for text in uci {
            let m = rules::legal_move(&pos, rules::parse_uci(text).unwrap()).unwrap();
            pos.play_unchecked(m);
        }
        pos
    }

    fn setup_of(pos: &VariantPosition) -> Setup {
        rules::parse_fen(&rules::make_fen(pos)).unwrap()
    }

    fn between(from: &VariantPosition, to: &VariantPosition, plies: u32) -> Option<Vec<String>> {
        line_between(from, &setup_of(to), plies)
    }

    const START: &str = rules::INITIAL_FEN;

    #[test]
    fn the_one_line_between_two_positions_is_found() {
        let from = played(Variant::Standard, START, &["e2e4", "d7d5"]);
        let to = played(
            Variant::Standard,
            START,
            &["e2e4", "d7d5", "e4d5", "d8d5", "b1c3"],
        );
        assert_eq!(
            between(&from, &to, 3),
            Some(vec!["e4d5".into(), "d8d5".into(), "b1c3".into()])
        );
    }

    #[test]
    fn moves_that_could_come_in_either_order_give_no_line() {
        let from = played(Variant::Standard, START, &["e2e4", "e7e5"]);
        let to = played(
            Variant::Standard,
            START,
            &["e2e4", "e7e5", "g1f3", "b8c6", "b1c3"],
        );
        assert_eq!(between(&from, &to, 3), None);
    }

    #[test]
    fn the_clock_tells_which_order_the_moves_came_in() {
        let from = played(Variant::Standard, START, &["e2e4", "e7e5"]);
        let to = played(
            Variant::Standard,
            START,
            &["e2e4", "e7e5", "g1f3", "b8c6", "d2d4"],
        );
        assert_eq!(
            between(&from, &to, 3),
            Some(vec!["g1f3".into(), "b8c6".into(), "d2d4".into()])
        );
        let to = played(
            Variant::Standard,
            START,
            &["e2e4", "e7e5", "d2d4", "b8c6", "g1f3"],
        );
        assert_eq!(
            between(&from, &to, 3),
            Some(vec!["d2d4".into(), "b8c6".into(), "g1f3".into()])
        );
    }

    #[test]
    fn a_position_out_of_reach_gives_no_line() {
        let from = played(Variant::Standard, START, &[]);
        let to = played(Variant::Standard, START, &["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert_eq!(between(&from, &to, 3), None);
        assert_eq!(between(&from, &from, 0), Some(Vec::new()));
    }

    #[test]
    fn castling_captures_and_promotions_are_found() {
        let fen = "r3k2r/1P6/8/8/8/8/8/R3K2R w KQkq - 0 1";
        let from = played(Variant::Standard, fen, &[]);
        let to = played(Variant::Standard, fen, &["e1c1", "e8g8", "b7b8q"]);
        let line = between(&from, &to, 3).unwrap();
        assert_eq!(
            rules::make_fen(&played(
                Variant::Standard,
                fen,
                &line.iter().map(String::as_str).collect::<Vec<_>>()
            )),
            rules::make_fen(&to)
        );
    }

    #[test]
    fn variants_are_searched_by_their_own_rules() {
        let from = played(Variant::Atomic, START, &["e2e4"]);
        let to = played(Variant::Atomic, START, &["e2e4", "d7d5", "e4d5", "d8d5"]);
        assert_eq!(
            between(&from, &to, 3),
            Some(vec!["d7d5".into(), "e4d5".into(), "d8d5".into()])
        );
        let to = played(Variant::Atomic, START, &["e2e4", "d7d5", "e4d5"]);
        assert_eq!(
            between(&from, &to, 2),
            Some(vec!["d7d5".into(), "e4d5".into()])
        );
        let house = Variant::Crazyhouse.default_fen();
        let from = played(Variant::Crazyhouse, &house, &["e2e4", "d7d5"]);
        let to = played(
            Variant::Crazyhouse,
            &house,
            &["e2e4", "d7d5", "e4d5", "d8d5", "P@e4"],
        );
        assert_eq!(
            between(&from, &to, 3),
            Some(vec!["e4d5".into(), "d8d5".into(), "P@e4".into()])
        );
    }
}
