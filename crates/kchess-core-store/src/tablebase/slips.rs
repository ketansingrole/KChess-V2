use shakmaty::fen::Fen;
use shakmaty::{Chess, Color, EnPassantMode, Move, Position as _, Role};
use shakmaty_syzygy::Tablebase;

use super::outcome;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{EndgameGoal, SlippedTo};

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

#[derive(Default)]
pub struct Scanned {
    pub reached: Option<(i8, String)>,
    pub slip: Option<Slip>,
}

pub struct Slip {
    pub pos: Chess,
    pub played: Move,
    pub goal: EndgameGoal,
    pub became: SlippedTo,
}

impl Slip {
    pub fn fen(&self) -> String {
        Fen::from_position(&self.pos, EnPassantMode::Legal).to_string()
    }
}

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
                let yours_after = judge(&after)?.map(|theirs| -theirs);
                let slipped = match (before, yours_after) {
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
