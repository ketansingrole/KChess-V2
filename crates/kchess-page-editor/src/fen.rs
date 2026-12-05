//! A position's FEN in its variant, and the pieces a castling right names.

use kchess_domain::variant::Variant;
use shakmaty::{ByColor, ByRole, RemainingChecks};

/// The FEN of `fen` (the editor's standard one) in `variant`: Crazyhouse adds the pockets and
/// Three-check the checks left, as pasted (empty pockets, three checks each, otherwise).
pub(crate) fn variant_fen(
    variant: Variant,
    fen: &str,
    pockets: Option<ByColor<ByRole<u8>>>,
    checks: Option<ByColor<RemainingChecks>>,
) -> String {
    let Some(mut setup) = kchess_domain::rules::parse_fen(fen) else {
        return fen.to_string();
    };
    match variant {
        Variant::Crazyhouse => setup.pockets = Some(pockets.unwrap_or_default()),
        Variant::ThreeCheck => setup.remaining_checks = Some(checks.unwrap_or_default()),
        _ => return fen.to_string(),
    }
    kchess_domain::rules::make_setup_fen(&setup)
}

/// The files (0 = a) of the king and of the outermost rook on the side `key` castles to, on that
/// colour's back rank: what a castling right in X-FEN names.
pub(crate) fn castling_pieces(board: &str, key: &str) -> (Option<usize>, Option<usize>) {
    let white = key.chars().all(|c| c.is_ascii_uppercase());
    let row = if white {
        board.split('/').nth(7)
    } else {
        board.split('/').next()
    };
    let mut rank = [None; 8];
    let mut file = 0;
    for c in row.unwrap_or_default().chars() {
        match c.to_digit(10) {
            Some(skip) => file += skip as usize,
            None => {
                if let Some(slot) = rank.get_mut(file) {
                    *slot = Some(c);
                }
                file += 1;
            }
        }
    }
    let (king, rook) = if white { ('K', 'R') } else { ('k', 'r') };
    let king_file = rank.iter().position(|piece| *piece == Some(king));
    let rook_file = king_file.and_then(|king_file| {
        let rooks = (0..8).filter(|file| rank[*file] == Some(rook));
        if key.eq_ignore_ascii_case("k") {
            rooks.filter(|file| *file > king_file).max()
        } else {
            rooks.filter(|file| *file < king_file).min()
        }
    });
    (king_file, rook_file)
}

/// The king on e and the rook on h (short) or a (long), as the standard start has them.
pub(crate) fn standard_castling_pieces(key: &str) -> (Option<usize>, Option<usize>) {
    (
        Some(4),
        Some(if key.eq_ignore_ascii_case("k") { 7 } else { 0 }),
    )
}

#[cfg(test)]
mod tests {
    use super::{castling_pieces, standard_castling_pieces};

    /// What a castling right names: the king's file and the outermost rook's on that side.
    #[test]
    fn a_castling_right_names_its_king_and_rook() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
        for key in ["K", "Q", "k", "q"] {
            assert_eq!(
                castling_pieces(start, key),
                standard_castling_pieces(key),
                "{key}"
            );
        }
        // Chess960 start 0: king on g, rooks on f and h.
        let shuffled = "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR";
        assert_eq!(castling_pieces(shuffled, "K"), (Some(6), Some(7)));
        assert_eq!(castling_pieces(shuffled, "q"), (Some(6), Some(5)));
        // The king stepped to d1: no longer the standard pieces, so that tick is cleared.
        let moved = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBK1BNR";
        assert_ne!(castling_pieces(moved, "Q"), standard_castling_pieces("Q"));
    }
}
