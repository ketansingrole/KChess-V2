//! What a move did, in facts a person can check: the material an engine line wins and the tactics
//! that win it. The line is the proof and this only names it, so a pattern is reported only when
//! the line goes on to collect from it. A pin the line ignores is not a fact.
//!
//! Standard chess only: the facts feed explanations of reviewed games and puzzles, and the
//! kinds of tactic (`MissedTactic`) behind a player's mistakes that Insights counts and Practice
//! drills.

use serde::Serialize;
use shakmaty::attacks;
use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Color, Move, Position, Role, Square};

use crate::material::{self, name as role_name, value};
use crate::records::review::{Judgment, ReviewEval, ReviewSource, StoredReview};
use crate::review::MoveVerdict;
use crate::rules;

/// The plies of a line read: long enough for a combination, short of the engine's far horizon,
/// where its moves stop being what the position is about.
const LINE_PLIES: usize = 10;

/// The tactics a line can be credited with.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Tactic {
    /// `square`'s piece was taken for nothing.
    #[serde(rename_all = "camelCase")]
    Hanging {
        role: &'static str,
        square: String,
        san: String,
    },
    /// `san` attacked `targets` at once, and the line took `won`.
    #[serde(rename_all = "camelCase")]
    Fork {
        role: &'static str,
        square: String,
        san: String,
        targets: Vec<String>,
        won: String,
    },
    /// The piece on `pinned` could not leave the line to `behind`, and was taken.
    #[serde(rename_all = "camelCase")]
    Pin {
        role: &'static str,
        square: String,
        pinned: String,
        behind: String,
    },
}

/// What a line achieves for the side it favours.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LineFacts {
    /// The line in SAN, from its first move.
    pub san: Vec<String>,
    /// Material won, in pawns, by the line's end (never counted mid-exchange).
    pub material: i32,
    pub tactics: Vec<Tactic>,
}

impl LineFacts {
    pub(crate) fn ends_in_mate(&self) -> bool {
        self.san.last().is_some_and(|san| san.ends_with('#'))
    }
}

/// What a played move did, and what the best move would have done.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MoveFacts {
    pub san: String,
    /// The opponent's punishment of the played move.
    pub refutation: Option<LineFacts>,
    /// The best move's line, unless the best move was the one played.
    pub better: Option<LineFacts>,
    /// Forced mate for the opponent after the move, in moves.
    pub mated_in: Option<u32>,
    /// The forced mate the mover had before it, in moves, when the move lost it.
    pub missed_mate: Option<u32>,
}

/// The scores a move is judged on, from White's side, as a review stores them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Mates {
    pub before: Option<i32>,
    pub after: Option<i32>,
}

/// `color`'s lead in material.
fn lead(pos: &VariantPosition, color: Color) -> i32 {
    material::of(pos.board(), color) - material::of(pos.board(), color.other())
}

/// A piece of `color` on `square`, as `Qe4`.
fn named(pos: &VariantPosition, square: Square) -> Option<(Role, String)> {
    let piece = pos.board().piece_at(square)?;
    let letter = match piece.role {
        Role::Pawn => "",
        role => role_letter(role),
    };
    Some((piece.role, format!("{letter}{square}")))
}

fn role_letter(role: Role) -> &'static str {
    match role {
        Role::Pawn => "",
        Role::Knight => "N",
        Role::Bishop => "B",
        Role::Rook => "R",
        Role::Queen => "Q",
        Role::King => "K",
    }
}

/// One move of a line, with the position it left.
struct Step {
    mover: Color,
    played: Move,
    san: String,
    after: VariantPosition,
}

/// `line` from `start` while it stays legal, up to `LINE_PLIES`.
fn walk<S: AsRef<str>>(start: &VariantPosition, line: &[S]) -> Vec<Step> {
    let mut pos = start.clone();
    let mut steps = Vec::new();
    for text in line.iter().take(LINE_PLIES) {
        let Some(played) =
            rules::parse_uci(text.as_ref()).and_then(|uci| rules::legal_move(&pos, uci))
        else {
            break;
        };
        let mover = pos.turn();
        let san = rules::san_and_play(&mut pos, played);
        steps.push(Step {
            mover,
            played,
            san,
            after: pos.clone(),
        });
    }
    steps
}

/// `side`'s gain over `steps`. A line ending on `side`'s capture has not shown the recapture, so
/// a capture the other side could still answer is not counted.
fn settled_gain(start: &VariantPosition, steps: &[Step], side: Color) -> i32 {
    let open = steps.last().is_some_and(|last| {
        let board = last.after.board();
        last.mover == side
            && last.played.is_capture()
            && !board
                .attacks_to(last.played.to(), side.other(), board.occupied())
                .is_empty()
    });
    let settled = steps.len() - usize::from(open);
    let end = settled
        .checked_sub(1)
        .map_or(start, |last| &steps[last].after);
    lead(end, side) - lead(start, side)
}

/// Whether `steps` from `from` on take a piece of the other side on `square` for `side`.
fn taken_on(steps: &[Step], from: usize, square: Square, side: Color) -> bool {
    steps
        .iter()
        .skip(from)
        .any(|step| step.mover == side && step.played.is_capture() && step.played.to() == square)
}

/// A capture of `victim` by `side` that the line leaves standing: not answered on that square.
fn hanging(start: &VariantPosition, steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    let index = steps
        .iter()
        .position(|step| step.mover == side && step.played.is_capture())?;
    // Only the line's first blow: later ones are the combination's, not a loose piece's.
    if index > 1 {
        return None;
    }
    let step = &steps[index];
    let square = step.played.to();
    let before = if index == 0 {
        start
    } else {
        &steps[index - 1].after
    };
    let (role, _) = named(before, square)?;
    let answered = steps
        .get(index + 1)
        .is_some_and(|reply| reply.played.is_capture() && reply.played.to() == square);
    (!answered && gain >= value(role)).then(|| Tactic::Hanging {
        role: role_name(role),
        square: square.to_string(),
        san: step.san.clone(),
    })
}

/// The pieces of `victim` that `square`'s piece attacks and could profitably take: the king, a
/// bigger piece, or one left undefended.
fn real_targets(pos: &VariantPosition, square: Square, victim: Color) -> Vec<Square> {
    let board = pos.board();
    let Some(attacker) = board.piece_at(square) else {
        return Vec::new();
    };
    (board.attacks_from(square) & board.by_color(victim))
        .into_iter()
        .filter(|&target| {
            let Some(piece) = board.piece_at(target) else {
                return false;
            };
            piece.role != Role::Pawn
                && (piece.role == Role::King
                    || value(piece.role) > value(attacker.role)
                    || board
                        .attacks_to(target, victim, board.occupied())
                        .is_empty())
        })
        .collect()
}

/// A move of `side` attacking two targets at once, one of which the line then takes.
fn fork(steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    if gain <= 0 {
        return None;
    }
    steps.iter().enumerate().find_map(|(index, step)| {
        if step.mover != side {
            return None;
        }
        let square = step.played.to();
        let targets = real_targets(&step.after, square, side.other());
        if targets.len() < 2 {
            return None;
        }
        let won = targets
            .iter()
            .copied()
            .find(|&target| taken_on(steps, index + 1, target, side))?;
        let (role, _) = named(&step.after, square)?;
        Some(Tactic::Fork {
            role: role_name(role),
            square: square.to_string(),
            san: step.san.clone(),
            targets: targets
                .iter()
                .filter_map(|&target| named(&step.after, target).map(|(_, name)| name))
                .collect(),
            won: named(&step.after, won)?.1,
        })
    })
}

/// In `pos`, a slider of `side` looking through one enemy piece at the enemy's king or queen.
fn pins(pos: &VariantPosition, side: Color) -> Vec<(Square, Square, Square)> {
    let board = pos.board();
    let occupied = board.occupied();
    let enemy = board.by_color(side.other());
    let mut found = Vec::new();
    for slider in board.by_color(side) {
        let Some(piece) = board.piece_at(slider) else {
            continue;
        };
        for behind in enemy {
            let Some(back) = board.piece_at(behind) else {
                continue;
            };
            if !matches!(back.role, Role::King | Role::Queen) {
                continue;
            }
            if !attacks::attacks(slider, piece, Bitboard::EMPTY).contains(behind) {
                continue;
            }
            let Some(pinned) = (attacks::between(slider, behind) & occupied).single_square() else {
                continue;
            };
            let Some(front) = board.piece_at(pinned) else {
                continue;
            };
            if front.color != side
                && (back.role == Role::King || value(front.role) < value(back.role))
            {
                found.push((slider, pinned, behind));
            }
        }
    }
    found
}

/// A pin of `side`'s, standing in the line, whose pinned piece the line then takes.
fn pin(start: &VariantPosition, steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    if gain <= 0 {
        return None;
    }
    let positions = std::iter::once((0, start)).chain(
        steps
            .iter()
            .enumerate()
            .map(|(index, step)| (index + 1, &step.after)),
    );
    for (next, pos) in positions.take(4) {
        for (slider, pinned, behind) in pins(pos, side) {
            if taken_on(steps, next, pinned, side)
                && let (Some((role, _)), Some((_, pinned)), Some((_, behind))) =
                    (named(pos, slider), named(pos, pinned), named(pos, behind))
            {
                return Some(Tactic::Pin {
                    role: role_name(role),
                    square: slider.to_string(),
                    pinned,
                    behind,
                });
            }
        }
    }
    None
}

/// What `line`, played from `start`, wins for `side`.
pub(crate) fn line_facts<S: AsRef<str>>(
    start: &VariantPosition,
    line: &[S],
    side: Color,
) -> Option<LineFacts> {
    let steps = walk(start, line);
    if steps.is_empty() {
        return None;
    }
    // Checkmate is the whole story: what fell on the way there is not what the line is about.
    if steps.last().is_some_and(|step| step.san.ends_with('#')) {
        return Some(LineFacts {
            san: steps.into_iter().map(|step| step.san).collect(),
            material: 0,
            tactics: Vec::new(),
        });
    }
    let gain = settled_gain(start, &steps, side);
    // A fork or pin says more than the piece it won, so it goes first and speaks for that piece.
    let mut tactics: Vec<Tactic> = [fork(&steps, side, gain), pin(start, &steps, side, gain)]
        .into_iter()
        .flatten()
        .collect();
    if tactics.is_empty() {
        tactics.extend(hanging(start, &steps, side, gain));
    }
    Some(LineFacts {
        san: steps.into_iter().map(|step| step.san).collect(),
        material: gain,
        tactics,
    })
}

/// The moves until mate `score` (positive: White mates) means for `side`, when `side` mates.
fn mate_for(score: Option<i32>, side: Color) -> Option<u32> {
    let score = score.filter(|&score| score != 0)?;
    let white_mates = score > 0;
    (white_mates == (side == Color::White)).then(|| score.unsigned_abs())
}

/// What `played` (UCI) did in `fen`. `best` starts with the engine's move there, `refutation` is
/// the engine's line after `played`; either may be empty, as when Lichess did the analysis.
pub(crate) fn move_facts<S: AsRef<str>, T: AsRef<str>>(
    fen: &str,
    played: &str,
    best: &[S],
    refutation: &[T],
    mates: Mates,
) -> Option<MoveFacts> {
    let start = rules::standard_from_fen(fen)?;
    let mover = start.turn();
    let chosen = rules::parse_uci(played).and_then(|uci| rules::legal_move(&start, uci))?;
    let mut after = start.clone();
    let san = rules::san_and_play(&mut after, chosen);
    let same = best.first().is_some_and(|first| first.as_ref() == played);
    let mated_in = mate_for(mates.after, mover.other());
    let had_mate = mate_for(mates.before, mover);
    Some(MoveFacts {
        san,
        refutation: line_facts(&after, refutation, mover.other()),
        better: if same {
            None
        } else {
            line_facts(&start, best, mover)
        },
        mated_in,
        missed_mate: had_mate.filter(|_| mate_for(mates.after, mover).is_none()),
    })
}

/// What a puzzle's solution wins: `solution` from the solver's position `fen`.
pub(crate) fn puzzle_facts<S: AsRef<str>>(fen: &str, solution: &[S]) -> Option<LineFacts> {
    let start = rules::standard_from_fen(fen)?;
    let side = start.turn();
    line_facts(&start, solution, side)
}

/// One move of a stored review, as its facts are read: the position before it, the move, the
/// engine's line there and its line after the move, and the mates the scores held.
pub(crate) struct Moment<'a> {
    pub fen: String,
    pub played: &'a str,
    pub best: Vec<String>,
    pub refutation: Vec<String>,
    pub mates: Mates,
}

/// Move `index` of `review`, played from `fen`.
pub(crate) fn moment(review: &StoredReview, index: usize, fen: String) -> Option<Moment<'_>> {
    let played = review.moves.get(index)?;
    let eval = |i: usize| review.evals.get(i).and_then(Option::as_ref);
    let (before, after) = (eval(index), eval(index + 1));
    let line = |eval: Option<&ReviewEval>| -> Vec<String> {
        let Some(eval) = eval else {
            return Vec::new();
        };
        eval.pv
            .clone()
            .filter(|pv| !pv.is_empty())
            .or_else(|| eval.best.clone().map(|best| vec![best]))
            .unwrap_or_default()
    };
    Some(Moment {
        fen,
        played,
        best: line(before),
        refutation: line(after),
        mates: Mates {
            before: before.and_then(|eval| eval.mate).map(|mate| mate as i32),
            after: after.and_then(|eval| eval.mate).map(|mate| mate as i32),
        },
    })
}

crate::wire_enum!(
    #[doc = "The tactic behind a mistake: one the move let the opponent play, or one it missed."]
    MissedTactic, MISSED_TACTICS {
        /// The opponent took a piece left undefended.
        Hanging = "hanging",
        AllowedFork = "allowedFork",
        AllowedPin = "allowedPin",
        AllowedMate = "allowedMate",
        /// A piece the opponent left undefended was there to take.
        MissedCapture = "missedCapture",
        MissedFork = "missedFork",
        MissedPin = "missedPin",
        MissedMate = "missedMate",
    }
);

impl MissedTactic {
    /// What a list of them calls this kind.
    pub const fn label(self) -> &'static str {
        match self {
            MissedTactic::Hanging => "Pieces left hanging",
            MissedTactic::AllowedFork => "Forks allowed",
            MissedTactic::AllowedPin => "Pins allowed",
            MissedTactic::AllowedMate => "Mates allowed",
            MissedTactic::MissedCapture => "Free pieces missed",
            MissedTactic::MissedFork => "Forks missed",
            MissedTactic::MissedPin => "Pins missed",
            MissedTactic::MissedMate => "Mates missed",
        }
    }

    /// The tactic behind a move, read as `coach::reason` words it: a mate before anything,
    /// then what the opponent's reply wins, then what the better move would have.
    pub(crate) fn of(facts: &MoveFacts) -> Option<MissedTactic> {
        let refutation = facts.refutation.as_ref();
        let better = facts.better.as_ref();
        if facts.mated_in.is_some() || refutation.is_some_and(LineFacts::ends_in_mate) {
            return Some(MissedTactic::AllowedMate);
        }
        if facts.missed_mate.is_some() {
            return Some(MissedTactic::MissedMate);
        }
        if let Some(line) = refutation {
            if let Some(tactic) = line.tactics.first() {
                return Some(match tactic {
                    Tactic::Hanging { .. } => MissedTactic::Hanging,
                    Tactic::Fork { .. } => MissedTactic::AllowedFork,
                    Tactic::Pin { .. } => MissedTactic::AllowedPin,
                });
            }
            // Material lost to no named tactic is no tactic missed, and no better line explains it.
            if line.material > 0 {
                return None;
            }
        }
        let line = better?;
        if line.ends_in_mate() {
            return Some(MissedTactic::MissedMate);
        }
        line.tactics.first().map(|tactic| match tactic {
            Tactic::Hanging { .. } => MissedTactic::MissedCapture,
            Tactic::Fork { .. } => MissedTactic::MissedFork,
            Tactic::Pin { .. } => MissedTactic::MissedPin,
        })
    }
}

/// The tactic behind move `index` of `review`, played from `fen`. None in a variant's review.
pub fn missed_at(review: &StoredReview, index: usize, fen: String) -> Option<MissedTactic> {
    if review.variant.is_some() {
        return None;
    }
    let moment = moment(review, index, fen)?;
    let facts = move_facts(
        &moment.fen,
        moment.played,
        &moment.best,
        &moment.refutation,
        moment.mates,
    )?;
    MissedTactic::of(&facts)
}

/// Whether move `index` of `review` has an answer to practise: the engine's move there, other
/// than the one played, from a deep enough search (any for Lichess's analysis), or the endgame
/// tablebases'. A mistake drill is made only from such a move, and the tactics counted are
/// those of such moves, so every kind counted can be practised.
pub fn has_answer(review: &StoredReview, index: usize) -> bool {
    let Some(eval) = review.evals.get(index).and_then(Option::as_ref) else {
        return false;
    };
    let Some(best) = eval.best.as_deref().filter(|best| !best.is_empty()) else {
        return false;
    };
    // A shallow engine score is no answer to drill; the tablebases' always is.
    let deep = review.source == ReviewSource::Lichess
        || eval.tablebase
        || eval.depth.unwrap_or(0.0) >= 10.0;
    deep && review.moves.get(index).map(String::as_str) != Some(best)
}

/// The tactics behind `side`'s mistakes and blunders in `review` that have an answer to
/// practise (`has_answer`), by move index, as `verdicts` (the review's analysis) judge them.
/// None in a variant's review.
pub fn missed_in(
    review: &StoredReview,
    verdicts: &[MoveVerdict],
    side: Color,
) -> Vec<(usize, MissedTactic)> {
    let mut found = Vec::new();
    if review.variant.is_some() {
        return found;
    }
    let Some(mut pos) = rules::standard_from_fen(&review.fen) else {
        return found;
    };
    for (index, played) in review.moves.iter().enumerate() {
        let Some(chosen) = rules::parse_uci(played).and_then(|uci| rules::legal_move(&pos, uci))
        else {
            break;
        };
        let judged = verdicts.get(index).is_some_and(|verdict| {
            verdict.color == side
                && matches!(
                    verdict.judgment,
                    Some(Judgment::Mistake | Judgment::Blunder)
                )
        });
        if judged
            && has_answer(review, index)
            && let Some(tactic) = missed_at(review, index, rules::make_fen(&pos))
        {
            found.push((index, tactic));
        }
        pos.play_unchecked(chosen);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(facts: &LineFacts) -> Vec<&'static str> {
        facts
            .tactics
            .iter()
            .map(|tactic| match tactic {
                Tactic::Hanging { .. } => "hanging",
                Tactic::Fork { .. } => "fork",
                Tactic::Pin { .. } => "pin",
            })
            .collect()
    }

    fn facts(fen: &str, line: &[&str]) -> LineFacts {
        let start = rules::standard_from_fen(fen).unwrap();
        let side = start.turn();
        line_facts(&start, line, side).unwrap()
    }

    #[test]
    fn a_knight_fork_is_credited_when_the_line_collects() {
        // Nc7+ forks the king on e8 and the rook on a8.
        let line = facts(
            "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1",
            &["b5c7", "e8d7", "c7a8"],
        );
        assert_eq!(line.material, 5);
        assert_eq!(kinds(&line), ["fork"]);
        let Tactic::Fork { targets, won, .. } = &line.tactics[0] else {
            panic!("{line:?}");
        };
        assert_eq!(targets, &["Ra8", "Ke8"]);
        assert_eq!(won, "Ra8");
    }

    #[test]
    fn pawns_and_defended_equals_are_no_fork_targets() {
        let pawns = rules::standard_from_fen("4k3/8/2p1p3/1p3p2/3N4/8/8/4K3 w - - 0 1").unwrap();
        assert!(real_targets(&pawns, Square::D4, Color::Black).is_empty());
        let loose = rules::standard_from_fen("4k3/p7/5n2/8/4N3/8/8/4K3 w - - 0 1").unwrap();
        assert_eq!(real_targets(&loose, Square::E4, Color::Black), [Square::F6]);
        let defended = rules::standard_from_fen("4k3/6p1/5n2/8/4N3/8/8/4K3 w - - 0 1").unwrap();
        assert!(real_targets(&defended, Square::E4, Color::Black).is_empty());
    }

    #[test]
    fn a_line_ending_on_an_answerable_capture_counts_nothing_for_it() {
        let line = facts("4k3/4n3/8/3q4/8/8/8/3RK3 w - - 0 1", &["d1d5"]);
        assert_eq!(line.material, 0);
        assert!(line.tactics.is_empty(), "{line:?}");
    }

    #[test]
    fn a_pin_is_credited_when_the_pinned_piece_falls() {
        // The bishop pins the knight to the king; the pawn takes it.
        let line = facts(
            "4k3/8/2n5/1B1P4/8/8/8/4K3 w - - 0 1",
            &["d5c6", "e8e7", "e1d2"],
        );
        assert_eq!(line.material, 3);
        assert_eq!(kinds(&line), ["pin"]);
    }

    #[test]
    fn moves_are_judged_from_both_sides_of_the_board() {
        // White walks the queen next to a pawn.
        let facts = move_facts(
            "4k3/8/8/4p3/8/8/8/3QK3 w - - 0 1",
            "d1d4",
            &["e1e2"],
            &["e5d4", "e1e2"],
            Mates::default(),
        )
        .unwrap();
        assert_eq!(facts.san, "Qd4");
        let refutation = facts.refutation.unwrap();
        assert_eq!(refutation.material, 9);
        assert_eq!(kinds(&refutation), ["hanging"]);
        assert_eq!(facts.better.unwrap().san, ["Ke2"]);
    }

    #[test]
    fn mates_read_from_the_side_that_mates() {
        let mated = move_facts(
            "4k3/8/8/8/8/8/8/4K2R b - - 0 1",
            "e8d8",
            &["e8e7"],
            &[] as &[&str],
            Mates {
                before: None,
                after: Some(3),
            },
        )
        .unwrap();
        assert_eq!(mated.mated_in, Some(3));
        let missed = move_facts(
            "4k3/8/8/8/8/8/8/4K2R w - - 0 1",
            "e1e2",
            &["h1h8"],
            &[] as &[&str],
            Mates {
                before: Some(4),
                after: Some(0),
            },
        )
        .unwrap();
        assert_eq!(missed.missed_mate, Some(4));
        // Still mating after the move: nothing was missed.
        let kept = move_facts(
            "4k3/8/8/8/8/8/8/4K2R w - - 0 1",
            "e1e2",
            &["h1h8"],
            &[] as &[&str],
            Mates {
                before: Some(4),
                after: Some(5),
            },
        )
        .unwrap();
        assert_eq!(kept.missed_mate, None);
    }

    #[test]
    fn a_puzzle_is_read_for_the_side_to_move() {
        let line = puzzle_facts(
            "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1",
            &["b5c7", "e8d7", "c7a8"],
        )
        .unwrap();
        assert_eq!(line.material, 5);
        assert_eq!(kinds(&line), ["fork"]);
    }

    fn steps_of(fen: &str, line: &[&str]) -> (VariantPosition, Vec<Step>) {
        let start = rules::standard_from_fen(fen).unwrap();
        let steps = walk(&start, line);
        assert_eq!(steps.len(), line.len(), "{line:?} is legal from {fen}");
        (start, steps)
    }

    #[test]
    fn every_role_has_its_name() {
        let names = Role::ALL.map(role_name);
        assert_eq!(names, ["pawn", "knight", "bishop", "rook", "queen", "king"]);
    }

    #[test]
    fn a_square_is_taken_only_by_a_capture_of_the_side_on_it() {
        let (_, steps) = steps_of("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", &["e4d5", "e8e7"]);
        assert!(taken_on(&steps, 0, Square::D5, Color::White));
        // Not by the other side, not from a later step, not on another square.
        assert!(!taken_on(&steps, 0, Square::D5, Color::Black));
        assert!(!taken_on(&steps, 1, Square::D5, Color::White));
        assert!(!taken_on(&steps, 0, Square::E7, Color::Black));
        // A quiet move to the square is not a capture, and neither side's capture elsewhere counts.
        let (_, quiet) = steps_of("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", &["e1d1", "d5e4"]);
        assert!(!taken_on(&quiet, 0, Square::D1, Color::White));
        assert!(taken_on(&quiet, 0, Square::E4, Color::Black));
        assert!(!taken_on(&quiet, 0, Square::E4, Color::White));
    }

    #[test]
    fn a_loose_piece_is_hanging_unless_answered_on_its_square() {
        let hung = |fen: &str, line: &[&str], side: Color, gain: i32| {
            let (start, steps) = steps_of(fen, line);
            hanging(&start, &steps, side, gain)
        };
        let white = Color::White;
        // The pawn on d5 is taken and the reply is elsewhere.
        let loose = hung(
            "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1",
            &["e4d5", "e8e7"],
            white,
            1,
        );
        assert_eq!(
            loose,
            Some(Tactic::Hanging {
                role: "pawn",
                square: "d5".into(),
                san: "exd5".into()
            })
        );
        // Winning less than the piece is worth makes it no loose piece.
        assert_eq!(
            hung(
                "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1",
                &["e4d5", "e8e7"],
                white,
                0
            ),
            None
        );
        // A recapture on the square answers it; a capture elsewhere does not.
        assert_eq!(
            hung(
                "4k3/8/3r4/3p4/4P3/8/8/4K3 w - - 0 1",
                &["e4d5", "d6d5"],
                white,
                1
            ),
            None
        );
        assert!(
            hung(
                "4k3/8/8/3p4/4P3/8/6Pr/4K3 w - - 0 1",
                &["e4d5", "h2g2"],
                white,
                1
            )
            .is_some()
        );
        // The line's own side may take second: its first blow can follow the other side's capture.
        let second = hung(
            "4k3/8/8/3p4/2P5/8/8/2R1K3 b - - 0 1",
            &["d5c4", "c1c4"],
            white,
            1,
        );
        assert_eq!(
            second,
            Some(Tactic::Hanging {
                role: "pawn",
                square: "c4".into(),
                san: "Rxc4".into()
            })
        );
        // But not a third move: later blows are the combination's.
        assert_eq!(
            hung(
                "4k3/8/8/3p4/2P5/8/8/2R1K3 b - - 0 1",
                &["e8e7", "e1d1", "d5c4", "c1c4"],
                white,
                1
            ),
            None
        );
    }

    #[test]
    fn a_bigger_or_loose_piece_is_a_target_and_a_defended_smaller_one_is_not() {
        // The knight attacks a rook that a pawn defends: still worth forking.
        let rook = rules::standard_from_fen("4k3/8/4p3/3r4/8/2N5/8/4K3 w - - 0 1").unwrap();
        assert_eq!(real_targets(&rook, Square::C3, Color::Black), [Square::D5]);
        // The rook attacks a knight that a pawn defends: not.
        let knight = rules::standard_from_fen("4k3/8/4p3/3n4/8/8/8/3RK3 w - - 0 1").unwrap();
        assert!(real_targets(&knight, Square::D1, Color::Black).is_empty());
    }

    #[test]
    fn only_an_enemy_piece_can_be_pinned_and_to_a_bigger_one() {
        let found = |fen: &str| {
            let pos = rules::standard_from_fen(fen).unwrap();
            pins(&pos, Color::White)
        };
        // A knight pinned to the king, and to the queen.
        assert_eq!(
            found("k7/8/8/8/n7/8/8/R6K w - - 0 1"),
            [(Square::A1, Square::A4, Square::A8)]
        );
        assert_eq!(
            found("q6k/8/8/8/n7/8/8/R6K w - - 0 1"),
            [(Square::A1, Square::A4, Square::A8)]
        );
        // Our own piece in between is no pin, nor is a queen in front of a queen.
        assert!(found("k7/8/8/8/N7/8/8/R6K w - - 0 1").is_empty());
        assert!(found("q6k/8/8/8/q7/8/8/R6K w - - 0 1").is_empty());
        // A queen in front of the king is pinned.
        assert_eq!(
            found("k7/8/8/8/q7/8/8/R6K w - - 0 1"),
            [(Square::A1, Square::A4, Square::A8)]
        );
    }

    /// The kind behind `played` in `fen`, given the engine's best line there and its reply.
    fn kind_of(
        fen: &str,
        played: &str,
        best: &[&str],
        reply: &[&str],
        mates: Mates,
    ) -> Option<MissedTactic> {
        MissedTactic::of(&move_facts(fen, played, best, reply, mates).unwrap())
    }

    const FORK_START: &str = "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3";
    const PIN_START: &str = "4k3/7p/2n5/1B1P4/8/8/8/4K3";

    #[test]
    fn a_piece_taken_for_nothing_was_left_hanging() {
        let kind = kind_of(
            "4k3/8/8/4p3/8/8/8/3QK3 w - - 0 1",
            "d1d4",
            &["e1e2"],
            &["e5d4", "e1e2"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::Hanging));
    }

    #[test]
    fn a_fork_the_reply_plays_was_allowed() {
        let kind = kind_of(
            &format!("{FORK_START} b - - 0 1"),
            "h7h6",
            &["a8c8"],
            &["b5c7", "e8d7", "c7a8"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::AllowedFork));
    }

    #[test]
    fn a_pin_the_reply_collects_was_allowed() {
        let kind = kind_of(
            &format!("{PIN_START} b - - 0 1"),
            "h7h6",
            &["e8d8"],
            &["d5c6", "e8e7", "e1d2"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::AllowedPin));
    }

    #[test]
    fn a_forced_mate_against_the_mover_was_allowed() {
        let after = Mates {
            before: None,
            after: Some(3),
        };
        let kind = kind_of(
            "4k3/8/8/8/8/8/8/4K2R b - - 0 1",
            "e8d8",
            &["e8e7"],
            &[],
            after,
        );
        assert_eq!(kind, Some(MissedTactic::AllowedMate));
        // A reply line that ends in mate says the same without a score.
        let kind = kind_of(
            "6k1/5ppp/8/8/8/8/5PPP/R5K1 b - - 0 1",
            "g8h8",
            &["h7h6"],
            &["a1a8"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::AllowedMate));
    }

    #[test]
    fn a_free_piece_the_better_move_takes_was_missed() {
        let kind = kind_of(
            "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1",
            "e1d1",
            &["e4d5", "e8e7"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedCapture));
    }

    #[test]
    fn a_fork_the_better_move_plays_was_missed() {
        let kind = kind_of(
            &format!("{FORK_START} w - - 0 1"),
            "e1e2",
            &["b5c7", "e8d7", "c7a8"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedFork));
    }

    #[test]
    fn a_pin_the_better_move_collects_was_missed() {
        let kind = kind_of(
            &format!("{PIN_START} w - - 0 1"),
            "e1e2",
            &["d5c6", "e8e7", "e1d2"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedPin));
    }

    #[test]
    fn a_forced_mate_the_mover_let_go_was_missed() {
        let lost = Mates {
            before: Some(4),
            after: Some(0),
        };
        let kind = kind_of(
            "4k3/8/8/8/8/8/8/4K2R w - - 0 1",
            "e1e2",
            &["h1h8"],
            &[],
            lost,
        );
        assert_eq!(kind, Some(MissedTactic::MissedMate));
        // A better line that mates says the same without a score.
        let kind = kind_of(
            "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1",
            "h2h3",
            &["a1a8"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedMate));
    }

    #[test]
    fn what_the_reply_does_comes_before_what_was_missed() {
        // The rook walks into the knight while exd5 was there: the rook left hanging is the
        // tactic, not the free knight.
        let kind = kind_of(
            "4k3/8/8/3n4/4P3/8/8/2R1K3 w - - 0 1",
            "c1c3",
            &["e4d5", "e8e7"],
            &["d5c3", "e1d2"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::Hanging));
        // Material lost to no named tactic (a pawn queening) is no tactic, whatever the better
        // move did.
        let kind = kind_of(
            "4k3/8/8/3n4/4P3/8/p7/4K3 w - - 0 1",
            "e1f2",
            &["e4d5", "e8e7"],
            &["a2a1q"],
            Mates::default(),
        );
        assert_eq!(kind, None);
        // A quiet mistake has nothing to name.
        let kind = kind_of(
            "4k3/8/8/8/8/8/8/4K3 w - - 0 1",
            "e1d1",
            &["e1e2"],
            &["e8e7"],
            Mates::default(),
        );
        assert_eq!(kind, None);
    }

    #[test]
    fn every_kind_has_its_own_name() {
        let labels: std::collections::HashSet<_> =
            MissedTactic::ALL.iter().map(|kind| kind.label()).collect();
        assert_eq!(labels.len(), MissedTactic::ALL.len());
    }

    fn review(
        fen: &str,
        moves: &[&str],
        evals: serde_json::Value,
        variant: Option<&str>,
    ) -> StoredReview {
        serde_json::from_value(serde_json::json!({
            "key": "k", "fen": fen, "moves": moves, "source": "local", "evals": evals,
            "depth": 20, "complete": true, "updatedAt": 0, "variant": variant,
        }))
        .unwrap()
    }

    fn verdict(color: Color, judgment: Option<Judgment>) -> MoveVerdict {
        MoveVerdict {
            color,
            chances: None,
            judgment,
            accuracy: None,
        }
    }

    #[test]
    fn a_review_names_the_tactics_behind_one_sides_mistakes_and_blunders() {
        // White misses Nc7 twice: once a blunder, once an inaccuracy. Black's own mistake is
        // Black's.
        let fen = format!("{FORK_START} w - - 0 1");
        let fork = serde_json::json!({ "cp": 600, "best": "b5c7", "depth": 20, "pv": ["b5c7", "e8d7", "c7a8"] });
        let evals = serde_json::json!([fork, { "cp": 0 }, fork, { "cp": 0 }, fork]);
        let moves = ["a2a3", "h7h6", "a3a4", "h6h5"];
        let review = review(&fen, &moves, evals.clone(), None);
        let verdicts = [
            verdict(Color::White, Some(Judgment::Blunder)),
            verdict(Color::Black, Some(Judgment::Mistake)),
            verdict(Color::White, Some(Judgment::Inaccuracy)),
            verdict(Color::Black, None),
        ];
        assert_eq!(
            missed_in(&review, &verdicts, Color::White),
            [(0, MissedTactic::MissedFork)]
        );
        // The same index read on its own, from the position before it.
        assert_eq!(
            missed_at(
                &review,
                2,
                "r3k3/pp3pp1/7p/1N6/8/P7/1PP2PPP/4K3 w - - 0 2".into()
            ),
            Some(MissedTactic::MissedFork)
        );
        // A shallow local search, or one that picked the move played, is no answer to practise.
        let mut shallow = review.clone();
        if let Some(Some(eval)) = shallow.evals.get_mut(0) {
            eval.depth = Some(8.0);
        }
        assert!(!has_answer(&shallow, 0));
        assert!(missed_in(&shallow, &verdicts, Color::White).is_empty());
        let mut lichess = shallow.clone();
        lichess.source = ReviewSource::Lichess;
        assert!(has_answer(&lichess, 0), "Lichess's analysis has no depth");
        let mut same = review.clone();
        same.moves[0] = "b5c7".into();
        assert!(!has_answer(&same, 0));
        // A variant's review names none.
        let crazy = self::review(&fen, &moves, evals, Some("crazyhouse"));
        assert!(missed_in(&crazy, &verdicts, Color::White).is_empty());
        assert_eq!(missed_at(&crazy, 0, fen), None);
    }
}
