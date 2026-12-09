//! The board from the keyboard: Tab reaches it, the arrows move a cursor square as the viewer
//! sees the board (up is toward the opponent), Enter or Space presses the square under it as a
//! click does, and Escape lets go. Each square is named for a screen reader ("e4, white
//! knight"), and the cursor's square is the one it reads.

use shakmaty::{Color, File, Piece, Rank, Role, Square};

/// The key context the board's element carries while it has the keys.
pub(super) const CONTEXT: &str = kchess_ui::keys::BOARD_CONTEXT;

/// The promotion picker's pieces, in the order it shows them from the last rank (lila's).
pub(super) const PROMOTION: [(Role, &str); 4] = [
    (Role::Queen, "Queen"),
    (Role::Knight, "Knight"),
    (Role::Rook, "Rook"),
    (Role::Bishop, "Bishop"),
];

/// Where an arrow key takes the cursor from `square`, on a board seen from `orientation`'s side;
/// the edge holds it. `None` for any other key.
pub(super) fn step(square: Square, orientation: Color, key: &str) -> Option<Square> {
    let (file, rank) = match key {
        "up" => (0, 1),
        "down" => (0, -1),
        "left" => (-1, 0),
        "right" => (1, 0),
        _ => return None,
    };
    let (file, rank) = match orientation {
        Color::White => (file, rank),
        Color::Black => (-file, -rank),
    };
    let file = i32::from(square.file()) + file;
    let rank = i32::from(square.rank()) + rank;
    if !(0..8).contains(&file) || !(0..8).contains(&rank) {
        return Some(square);
    }
    Some(Square::from_coords(
        File::new(file as u32),
        Rank::new(rank as u32),
    ))
}

/// Where the cursor starts: on the last move's square, or else in front of the viewer's king.
pub(super) fn start(orientation: Color, last_move: Option<(Square, Square)>) -> Square {
    match (last_move, orientation) {
        (Some((_, to)), _) => to,
        (None, Color::White) => Square::E2,
        (None, Color::Black) => Square::E7,
    }
}

/// A square's name for a screen reader: the square and what stands on it, which blindfold play
/// keeps to itself, and whether the piece picked can go there.
pub(super) fn square_name(
    square: Square,
    piece: Option<Piece>,
    blindfold: bool,
    target: bool,
) -> String {
    let mut name = square.to_string();
    if !blindfold {
        name.push_str(", ");
        match piece {
            Some(piece) => {
                name.push_str(if piece.color == Color::White {
                    "white "
                } else {
                    "black "
                });
                name.push_str(kchess_domain::material::name(piece.role));
            }
            None => name.push_str("empty"),
        }
    }
    if target {
        name.push_str(", legal move");
    }
    name
}

/// A key while the promotion picker is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromotionKey {
    /// The arrows move between the pieces.
    Highlight(usize),
    /// Enter or Space takes the highlighted piece; Q, R, B or N takes that piece.
    Pick(Role),
    Cancel,
}

/// What `key` does in the promotion picker with the piece at `highlighted` marked.
pub(super) fn promotion_key(highlighted: usize, key: &str) -> Option<PromotionKey> {
    let count = PROMOTION.len();
    let highlighted = highlighted % count;
    Some(match key {
        "left" | "up" => PromotionKey::Highlight((highlighted + count - 1) % count),
        "right" | "down" => PromotionKey::Highlight((highlighted + 1) % count),
        "enter" | "space" => PromotionKey::Pick(PROMOTION[highlighted].0),
        "q" => PromotionKey::Pick(Role::Queen),
        "r" => PromotionKey::Pick(Role::Rook),
        "b" => PromotionKey::Pick(Role::Bishop),
        "n" => PromotionKey::Pick(Role::Knight),
        "escape" => PromotionKey::Cancel,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(from: Square, orientation: Color, keys: &[&str]) -> Square {
        keys.iter().fold(from, |square, key| {
            step(square, orientation, key).expect("an arrow")
        })
    }

}
