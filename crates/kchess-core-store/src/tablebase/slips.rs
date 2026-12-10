//! What one of your games came to in the endgame tablebases (`scan`): the first position at your
//! move they decide, and the first of your moves that let a win or a draw go. Your endgames
//! (`gamedb::endgames`) lists those moves; Insights (`store::insights`) counts the endgames.

use shakmaty::fen::Fen;
use shakmaty::{Chess, Color, EnPassantMode, Move, Position as _, Role};
use shakmaty_syzygy::Tablebase;

use super::outcome;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{EndgameGoal, SlippedTo};

/// The pieces of `pos`, `color`'s first: "KRP vs KR".
pub fn material(pos: &Chess, color: Color) -> String {
    let side = |color: Color| {
        let mut text = String::from("K");
        for (role, letter) in [
            (Role::Queen, 'Q'),
            (Role::Rook, 'R'),
            (Role::Bishop, 'B'),
            (Role::Knight, 'N'),
            (Role::Pawn, 'P'),
        ] {
            let count = (pos.board().by_role(role) & pos.board().by_color(color)).count();
            text.extend(std::iter::repeat_n(letter, count));
        }
        text
    };
    format!("{} vs {}", side(color), side(!color))
}

/// What one of your games came to in the tablebases.
#[derive(Default)]
pub struct Scanned {
    /// The first position at your move the tables decide: its outcome for you (2 won, 0 drawn,
    /// -2 lost) and its pieces.
    pub reached: Option<(i8, String)>,
    /// The first of your moves that let a win or a draw go.
    pub slip: Option<Slip>,
}

/// A move of yours that let a win or a draw go.
pub struct Slip {
    /// The position before it.
    pub pos: Chess,
    pub played: Move,
    /// What the position held, and what it became after the move.
    pub goal: EndgameGoal,
    pub became: SlippedTo,
}

impl Slip {
    /// The position as written in Your endgames, and in Insights' endgames that lead there.
    pub fn fen(&self) -> String {
        Fen::from_position(&self.pos, EnPassantMode::Legal).to_string()
    }
}

/// `moves` from `pos`, played by `you` and the opponent, judged at each of your moves from five
/// pieces or fewer: the first position the tables decide, and the first move that let a win or
/// a draw go (what follows it comes of it).
pub fn scan(
    mut pos: Chess,
    moves: &[Move],
    you: Color,
    tables: &Tablebase<Chess>,
) -> Result<Scanned> {
    let judge = |pos: &Chess| {
        outcome(tables, pos).map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::A_TABLEBASE_PROBE_FAILED, cause)
        })
    };
    let mut scanned = Scanned::default();
    for m in moves {
        if pos.turn() == you && pos.board().occupied().count() <= super::PIECES as usize {
            let before = judge(&pos)?;
            if scanned.reached.is_none()
                && let Some(decided @ (2 | 0 | -2)) = before
            {
                scanned.reached = Some((decided, material(&pos, you)));
            }
            if matches!(before, Some(2 | 0)) {
                let mut after = pos.clone();
                after.play_unchecked(*m);
                // After your move it is the opponent's turn: their outcome, turned round.
                let slipped = match (before, judge(&after)?.map(|theirs| -theirs)) {
                    (Some(2), Some(-2)) => Some((EndgameGoal::Win, SlippedTo::Loss)),
                    (Some(2), Some(now)) if now <= 0 => Some((EndgameGoal::Win, SlippedTo::Draw)),
                    (Some(0), Some(-2)) => Some((EndgameGoal::Draw, SlippedTo::Loss)),
                    _ => None,
                };
                if let Some((goal, became)) = slipped {
                    scanned.slip = Some(Slip {
                        pos,
                        played: *m,
                        goal,
                        became,
                    });
                    return Ok(scanned);
                }
            }
        }
        pos.play_unchecked(*m);
    }
    Ok(scanned)
}
