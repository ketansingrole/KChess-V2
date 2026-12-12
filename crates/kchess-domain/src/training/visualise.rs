use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, Move, Piece, Position as _, Role, Square};

use crate::said::{self, Said};

pub const LEVEL_PLIES: [usize; 5] = [2, 3, 4, 6, 8];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    On(Square),
    Where(Piece),
    Attacks(Color, Square),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Piece(Option<Piece>),
    Square(Square),
    Yes(bool),
}

const ROLES: [Role; 6] = [
    Role::Pawn,
    Role::Knight,
    Role::Bishop,
    Role::Rook,
    Role::Queen,
    Role::King,
];

const PIECES: [[Said; 6]; 2] = [
    [
        said::PIECE_WHITE_PAWN,
        said::PIECE_WHITE_KNIGHT,
        said::PIECE_WHITE_BISHOP,
        said::PIECE_WHITE_ROOK,
        said::PIECE_WHITE_QUEEN,
        said::PIECE_WHITE_KING,
    ],
    [
        said::PIECE_BLACK_PAWN,
        said::PIECE_BLACK_KNIGHT,
        said::PIECE_BLACK_BISHOP,
        said::PIECE_BLACK_ROOK,
        said::PIECE_BLACK_QUEEN,
        said::PIECE_BLACK_KING,
    ],
];

const THE_PIECES: [[Said; 6]; 2] = [
    [
        said::THE_PIECE_WHITE_PAWN,
        said::THE_PIECE_WHITE_KNIGHT,
        said::THE_PIECE_WHITE_BISHOP,
        said::THE_PIECE_WHITE_ROOK,
        said::THE_PIECE_WHITE_QUEEN,
        said::THE_PIECE_WHITE_KING,
    ],
    [
        said::THE_PIECE_BLACK_PAWN,
        said::THE_PIECE_BLACK_KNIGHT,
        said::THE_PIECE_BLACK_BISHOP,
        said::THE_PIECE_BLACK_ROOK,
        said::THE_PIECE_BLACK_QUEEN,
        said::THE_PIECE_BLACK_KING,
    ],
];

fn named(names: &[[Said; 6]; 2], piece: Piece) -> Said {
    let side = usize::from(piece.color == Color::Black);
    names[side][usize::from(piece.role as u8) - 1].clone()
}

pub(crate) fn piece_name(piece: Option<Piece>) -> Said {
    match piece {
        None => said::EMPTY_SQUARE,
        Some(piece) => named(&PIECES, piece),
    }
}

impl Question {
    pub fn prompt(self) -> Said {
        match self {
            Question::On(square) => said::what_is_on(square.to_string()),
            Question::Where(piece) => said::where_is_piece(named(&THE_PIECES, piece)),
            Question::Attacks(color, square) => {
                said::does_side_attack(crate::color::name(color), square.to_string())
            }
        }
    }

    pub fn answer(self, position: &Chess) -> Answer {
        let board = position.board();
        match self {
            Question::On(square) => Answer::Piece(board.piece_at(square)),
            Question::Where(piece) => {
                Answer::Square(board.by_piece(piece).first().unwrap_or(Square::A1))
            }
            Question::Attacks(color, square) => {
                Answer::Yes(board.attacks_to(square, color, board.occupied()).any())
            }
        }
    }
}

impl Answer {
    pub fn label(self) -> Said {
        match self {
            Answer::Piece(piece) => piece_name(piece),
            Answer::Square(square) => Said::data(square.to_string()),
            Answer::Yes(true) => said::YES,
            Answer::Yes(false) => said::NO,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Round {
    pub start: Chess,
    pub moves: Vec<Move>,
    pub sans: Vec<String>,
    pub question: Question,
    pub answer: Answer,
    pub choices: Vec<Answer>,
}

impl Round {
    pub fn position_after(&self, ply: usize) -> Chess {
        let mut position = self.start.clone();
        for m in self.moves.iter().take(ply) {
            position.play_unchecked(*m);
        }
        position
    }

    #[cfg(test)]
    pub(crate) fn end(&self) -> Chess {
        self.position_after(self.moves.len())
    }

    pub fn is_right(&self, answer: Answer) -> bool {
        answer == self.answer
    }

    pub fn numbered(&self) -> Vec<(Option<String>, &str)> {
        crate::tree::numbered(self.plies())
    }

    pub fn moves_text(&self) -> String {
        crate::tree::numbered_line(self.plies())
    }

    fn plies(&self) -> impl Iterator<Item = (u32, &str)> {
        let first = crate::rules::ply_of(&self.start);
        (first..).zip(self.sans.iter().map(String::as_str))
    }
}

fn pick(draw: &mut dyn FnMut() -> f64, len: usize) -> usize {
    ((draw() * len as f64).floor().max(0.) as usize).min(len.saturating_sub(1))
}

pub fn round(games: &[Vec<Move>], plies: usize, draw: &mut dyn FnMut() -> f64) -> Option<Round> {
    let starts: usize = games
        .iter()
        .map(|game| (game.len() + 1).saturating_sub(plies))
        .sum();
    if plies == 0 || starts == 0 {
        return None;
    }
    for _ in 0..16 {
        let mut index = pick(draw, starts);
        let Some((game, at)) = games.iter().find_map(|game| {
            let here = (game.len() + 1).saturating_sub(plies);
            if index < here {
                Some((game, index))
            } else {
                index -= here;
                None
            }
        }) else {
            continue;
        };
        let mut start = Chess::default();
        for m in &game[..at] {
            start.play_unchecked(*m);
        }
        let moves = game[at..at + plies].to_vec();
        if let Some(round) = ask(start, moves, draw) {
            return Some(round);
        }
    }
    None
}

fn touched(moves: &[Move], start: &Chess) -> Vec<Square> {
    let mut squares = Vec::new();
    let mut position = start.clone();
    for m in moves {
        let turn = position.turn();
        let mut add = |square: Square| {
            if !squares.contains(&square) {
                squares.push(square);
            }
        };
        match *m {
            Move::Castle { king, rook } => {
                let side = shakmaty::CastlingSide::from_queen_side(rook < king);
                add(king);
                add(rook);
                add(side.king_to(turn));
                add(side.rook_to(turn));
            }
            Move::EnPassant { from, to } => {
                add(from);
                add(to);
                add(Square::from_coords(to.file(), from.rank()));
            }
            _ => {
                if let Some(from) = m.from() {
                    add(from);
                }
                add(m.to());
            }
        }
        position.play_unchecked(*m);
    }
    squares
}

fn moved(moves: &[Move], start: &Chess) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut position = start.clone();
    for m in moves {
        let color = position.turn();
        let mut add = |role: Role| {
            let piece = Piece { color, role };
            if !pieces.contains(&piece) {
                pieces.push(piece);
            }
        };
        match *m {
            Move::Castle { .. } => {
                add(Role::King);
                add(Role::Rook);
            }
            _ => add(m.promotion().unwrap_or(m.role())),
        }
        position.play_unchecked(*m);
    }
    pieces
}

pub(crate) fn ask(start: Chess, moves: Vec<Move>, draw: &mut dyn FnMut() -> f64) -> Option<Round> {
    let mut position = start.clone();
    let mut sans = Vec::with_capacity(moves.len());
    for m in &moves {
        if !position.is_legal(*m) {
            return None;
        }
        sans.push(SanPlus::from_move_and_play_unchecked(&mut position, *m).to_string());
    }
    let end = position;
    let board = end.board();
    let squares = touched(&moves, &start);
    let unique: Vec<Piece> = moved(&moves, &start)
        .into_iter()
        .filter(|piece| board.by_piece(*piece).count() == 1)
        .collect();
    let attacker = if pick(draw, 2) == 0 {
        Color::White
    } else {
        Color::Black
    };
    let open = |color: Color| -> Vec<Square> {
        squares
            .iter()
            .copied()
            .filter(|square| {
                board
                    .piece_at(*square)
                    .is_none_or(|piece| piece.color != color)
            })
            .collect()
    };
    let (attacker, targets) = match open(attacker) {
        targets if !targets.is_empty() => (attacker, targets),
        _ => (!attacker, open(!attacker)),
    };
    let mut kinds: Vec<u8> = Vec::new();
    if !squares.is_empty() {
        kinds.push(0);
    }
    if !unique.is_empty() {
        kinds.push(1);
    }
    if !targets.is_empty() {
        kinds.push(2);
    }
    if kinds.is_empty() {
        return None;
    }
    let question = match kinds[pick(draw, kinds.len())] {
        0 => Question::On(squares[pick(draw, squares.len())]),
        1 => Question::Where(unique[pick(draw, unique.len())]),
        _ => Question::Attacks(attacker, targets[pick(draw, targets.len())]),
    };
    let answer = question.answer(&end);
    let choices = match question {
        Question::On(square) => piece_choices(&start, &moves, square, answer, draw),
        Question::Where(_) => Vec::new(),
        Question::Attacks(..) => vec![Answer::Yes(true), Answer::Yes(false)],
    };
    Some(Round {
        start,
        moves,
        sans,
        question,
        answer,
        choices,
    })
}

fn piece_choices(
    start: &Chess,
    moves: &[Move],
    square: Square,
    answer: Answer,
    draw: &mut dyn FnMut() -> f64,
) -> Vec<Answer> {
    let mut near = vec![Answer::Piece(start.board().piece_at(square))];
    let mut position = start.clone();
    for m in moves {
        let color = position.turn();
        if m.from() == Some(square) || m.to() == square {
            near.push(Answer::Piece(Some(Piece {
                color,
                role: m.role(),
            })));
        }
        position.play_unchecked(*m);
    }
    near.push(Answer::Piece(None));
    let mut others: Vec<Answer> = [Color::White, Color::Black]
        .into_iter()
        .flat_map(|color| {
            ROLES
                .into_iter()
                .map(move |role| Answer::Piece(Some(Piece { color, role })))
        })
        .collect();
    let mut wrong: Vec<Answer> = Vec::new();
    for choice in near {
        if choice != answer && !wrong.contains(&choice) && wrong.len() < 3 {
            wrong.push(choice);
        }
    }
    while wrong.len() < 3 && !others.is_empty() {
        let choice = others.remove(pick(draw, others.len()));
        if choice != answer && !wrong.contains(&choice) {
            wrong.push(choice);
        }
    }
    let at = pick(draw, wrong.len() + 1);
    wrong.insert(at, answer);
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_testkit::random::{self, Rng};

    #[test]
    fn random_rounds_replay_legally_and_answer_by_the_rules() {
        random::check(64, |rng| {
            let mut position = Chess::default();
            let mut game = Vec::new();
            for _ in 0..(20 + rng.below(60)) {
                let legal = position.legal_moves();
                let Some(m) = rng.pick(&legal).copied() else {
                    break;
                };
                position.play_unchecked(m);
                game.push(m);
            }
            let mut draws = Rng::new(rng.next_u64());
            let mut draw = move || draws.below(1_000_000) as f64 / 1_000_000.;
            for plies in LEVEL_PLIES {
                let Some(round) = round(std::slice::from_ref(&game), plies, &mut draw) else {
                    assert!(game.len() < plies, "a round of {plies} from {}", game.len());
                    continue;
                };
                let mut replay = round.start.clone();
                for (m, san) in round.moves.iter().zip(&round.sans) {
                    assert!(replay.is_legal(*m), "{m:?} at {:?}", replay.board());
                    assert_eq!(&SanPlus::from_move(replay.clone(), *m).to_string(), san);
                    replay.play_unchecked(*m);
                }
                let end = round.end();
                assert_eq!(replay.board(), end.board());
                assert_eq!(round.answer, round.question.answer(&end));
                match round.question {
                    Question::Where(piece) => {
                        assert_eq!(end.board().by_piece(piece).count(), 1);
                        assert!(round.choices.is_empty());
                    }
                    Question::Attacks(color, square) => {
                        assert!(
                            end.board()
                                .piece_at(square)
                                .is_none_or(|p| p.color != color)
                        );
                        assert_eq!(round.choices.len(), 2);
                    }
                    Question::On(_) => assert_eq!(round.choices.len(), 4),
                }
                if !round.choices.is_empty() {
                    assert_eq!(
                        round.choices.iter().filter(|c| **c == round.answer).count(),
                        1,
                        "{:?}",
                        round.choices
                    );
                    for (index, choice) in round.choices.iter().enumerate() {
                        assert!(
                            !round.choices[..index].contains(choice),
                            "{:?}",
                            round.choices
                        );
                    }
                }
            }
        });
    }
}
