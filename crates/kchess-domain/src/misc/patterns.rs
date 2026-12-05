//! The patterns the validators use, as hand-written matchers. Each is anchored, and `\d` and `\w`
//! are ASCII.

use super::unicode_tables::{LETTERS, NUMBERS};

/// `[a-zA-Z0-9]`
fn alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

/// `s` is `min..=max` bytes long and every byte satisfies `ok`; the classes used are ASCII, so
/// bytes and characters agree.
fn run(s: &str, min: usize, max: usize, ok: impl Fn(u8) -> bool) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(ok)
}

/// `^[a-zA-Z0-9_-]{2,30}$` (USERNAME)
pub fn username(s: &str) -> bool {
    run(s, 2, 30, |b| alnum(b) || b == b'_' || b == b'-')
}

/// `^[a-zA-Z0-9]{8,12}$|^cc-[ld][0-9]{1,20}$` (GAME_ID): a Lichess game, or a Chess.com one
/// (`cc-l` live, `cc-d` daily, then its number). The dash keeps the two apart.
pub fn game_id(s: &str) -> bool {
    run(s, 8, 12, alnum) || chesscom_game_id(s)
}

/// `^cc-[ld][0-9]{1,20}$`: a Chess.com game as KChess keeps it.
pub(crate) fn chesscom_game_id(s: &str) -> bool {
    crate::chesscom::is_game_id(s)
}

/// `^[a-zA-Z0-9_-]{3,25}$`: what Chess.com accepts as a name.
pub fn chesscom_username(s: &str) -> bool {
    crate::chesscom::is_username(s)
}

/// The account games are kept under: a Lichess username, or `name@chess.com`.
pub fn game_account(s: &str) -> bool {
    username(s) || crate::chesscom::username_of(s).is_some()
}

/// `^[a-zA-Z0-9]{3,12}$` (PUZZLE_ID)
pub fn puzzle_id(s: &str) -> bool {
    run(s, 3, 12, alnum)
}

/// `^[a-zA-Z0-9]{3,12}$`: a Lichess puzzle race (`lichess.org/racer/ID`).
pub fn racer_id(s: &str) -> bool {
    run(s, 3, 12, alnum)
}

/// `^\d{4}-\d{2}-\d{2}$`, and a real calendar day (LOCAL_DAY)
pub fn local_day(s: &str) -> bool {
    crate::trainer::puzzle_progress::day_number(s).is_some()
}

/// `^[a-zA-Z0-9_-]{1,60}$` (PUZZLE_ANGLE)
pub fn puzzle_angle(s: &str) -> bool {
    run(s, 1, 60, |b| alnum(b) || b == b'_' || b == b'-')
}

/// `^[a-zA-Z0-9]{8}$`: a Lichess id, tournament id or study id.
pub fn lichess_id(s: &str) -> bool {
    run(s, 8, 8, alnum)
}

/// `^[0-9a-f]{16}$`: a review key.
pub fn review_key(s: &str) -> bool {
    run(s, 16, 16, |b| {
        b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
    })
}

/// `^[a-z0-9-]{1,32}$`: board, colour, piece-set and theme identifiers.
pub fn theme_id(s: &str) -> bool {
    run(s, 1, 32, |b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
    })
}

/// `^[a-zA-Z0-9_]{1,30}$`: a key of a run's detail.
pub fn run_detail_key(s: &str) -> bool {
    run(s, 1, 30, |b| alnum(b) || b == b'_')
}

/// `^[a-zA-Z0-9_-]{0,40}$`: a run's variant.
pub fn run_variant(s: &str) -> bool {
    run(s, 0, 40, |b| alnum(b) || b == b'_' || b == b'-')
}

/// `^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$`
pub fn hex_color(s: &str) -> bool {
    let Some(digits) = s.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `^\d{4}(-\d{2})?$`: a year or a year and month.
pub fn since(s: &str) -> bool {
    if !s.is_ascii() {
        return false;
    }
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    match s.len() {
        4 => digits(s),
        7 => digits(&s[..4]) && s.as_bytes()[4] == b'-' && digits(&s[5..]),
        _ => false,
    }
}

/// `^[a-zA-Z0-9]*$`-style castling and en-passant pieces of the FEN pattern.
fn castling_letter(b: u8) -> bool {
    matches!(b, b'K' | b'Q' | b'k' | b'q' | b'A'..=b'H' | b'a'..=b'h')
}

/// The loose FEN shape: placement, side, castling, en passant and the
/// optional counters.
pub fn fen(s: &str) -> bool {
    let parts: Vec<&str> = s.split(' ').collect();
    if parts.len() != 4 && parts.len() != 6 {
        return false;
    }
    let ranks: Vec<&str> = parts[0].split('/').collect();
    let rank_ok = |r: &str| {
        !r.is_empty()
            && r.bytes().all(|b| {
                matches!(
                    b,
                    b'1'..=b'8'
                        | b'p'
                        | b'n'
                        | b'b'
                        | b'r'
                        | b'q'
                        | b'k'
                        | b'P'
                        | b'N'
                        | b'B'
                        | b'R'
                        | b'Q'
                        | b'K'
                )
            })
    };
    if ranks.len() != 8 || !ranks.iter().all(|r| rank_ok(r)) {
        return false;
    }
    if !matches!(parts[1], "w" | "b") {
        return false;
    }
    let castling = parts[2];
    let castling_ok = castling == "-"
        || (1..=4).contains(&castling.len()) && castling.bytes().all(castling_letter);
    let ep = parts[3].as_bytes();
    let ep_ok = parts[3] == "-"
        || (ep.len() == 2 && (b'a'..=b'h').contains(&ep[0]) && matches!(ep[1], b'3' | b'6'));
    if !castling_ok || !ep_ok {
        return false;
    }
    parts.len() == 4
        || (1..=3).contains(&parts[4].len())
            && parts[4].bytes().all(|b| b.is_ascii_digit())
            && (1..=4).contains(&parts[5].len())
            && parts[5].bytes().all(|b| b.is_ascii_digit())
}

/// `^[a-h][1-8][a-h][1-8][qrbn]?$`: a move in UCI notation, or a Crazyhouse drop
/// (`^[PNBRQ]@[a-h][1-8]$`).
pub fn uci_move(s: &str) -> bool {
    crate::rules::is_uci_text(s) || crate::rules::is_drop_text(s)
}

fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    ranges
        .binary_search_by(|(lo, hi)| {
            if c < *lo {
                std::cmp::Ordering::Greater
            } else if c > *hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `^[\p{L}\p{N} ,.'&()-]*$` (with the `u` flag): a new arena's name.
pub fn arena_name(s: &str) -> bool {
    s.chars().all(|c| {
        matches!(c, ' ' | ',' | '.' | '\'' | '&' | '(' | ')' | '-')
            || in_ranges(LETTERS, c)
            || in_ranges(NUMBERS, c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The checked-in `unicode_tables.rs`, rebuilt from the Unicode data `regex-syntax` ships (the
    /// general categories JavaScript's `\p{L}` and `\p{N}` use). `regex-syntax` is only a
    /// dev-dependency, so the shipped rules carry two small tables instead of a regex parser.
    /// After a Unicode update, rewrite with `KCHESS_WRITE_UNICODE=1 cargo test -p kchess-domain`.
    #[test]
    fn unicode_tables_match_regex_syntax() {
        fn ranges(category: char) -> Vec<(char, char)> {
            use regex_syntax::hir::{Class, HirKind};
            let hir = regex_syntax::Parser::new()
                .parse(&format!(r"\p{{{category}}}"))
                .expect("general category");
            match hir.kind() {
                HirKind::Class(Class::Unicode(set)) => {
                    set.ranges().iter().map(|r| (r.start(), r.end())).collect()
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        let mut text = String::from(
            "//! `\\p{L}` and `\\p{N}` as sorted, disjoint `char` ranges. Generated by\n\
             //! `patterns::tests::unicode_tables_match_regex_syntax`; do not edit by hand.\n",
        );
        for (name, category) in [("LETTERS", 'L'), ("NUMBERS", 'N')] {
            text.push_str(&format!(
                "\n#[rustfmt::skip]\npub(crate) const {name}: &[(char, char)] = &[\n"
            ));
            for (lo, hi) in ranges(category) {
                text.push_str(&format!(
                    "    ('\\u{{{:x}}}', '\\u{{{:x}}}'),\n",
                    lo as u32, hi as u32
                ));
            }
            text.push_str("];\n");
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/misc/unicode_tables.rs");
        if kchess_host::env::var_os("KCHESS_WRITE_UNICODE").is_some() {
            std::fs::write(path, &text).expect("write tables");
        }
        // A Windows checkout with `core.autocrlf` has the file in CRLF.
        assert_eq!(
            std::fs::read_to_string(path)
                .expect("read tables")
                .replace("\r\n", "\n"),
            text,
            "unicode_tables.rs is stale; rerun with KCHESS_WRITE_UNICODE=1"
        );
    }

    #[test]
    fn fen_shapes() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert!(fen(start));
        assert!(fen("8/8/8/8/8/8/8/8 b - -"));
        assert!(!fen("8/8/8/8/8/8/8 w - -"));
        assert!(!fen("8/8/8/8/8/8/8/8 x - -"));
        assert!(!fen("8/8/8/8/8/8/8/8 w - - 0"));
        assert!(!fen("9/8/8/8/8/8/8/8 w - -"));
        assert!(!fen("8/8/8/8/8/8/8/8 w - e4"));
        assert!(!fen("8/8/8/8/8/8/8/8 w - - 1000 1"));
    }

    #[test]
    fn moves_and_names() {
        assert!(uci_move("e2e4") && uci_move("a7a8q"));
        assert!(!uci_move("e2e9") && !uci_move("e7e8k") && !uci_move("e2e4q1"));
        assert!(uci_move("P@e3") && uci_move("Q@h7"));
        assert!(!uci_move("K@e3") && !uci_move("p@e3") && !uci_move("P@e9"));
        assert!(arena_name("Éclair (2026) & co.") && arena_name(""));
        assert!(!arena_name("bad;name") && !arena_name("emoji 😀"));
        assert!(since("2026") && since("2026-03") && !since("26") && !since("2026-3"));
    }

    #[test]
    fn usernames_are_bounded() {
        assert!(username("ab") && username(&"a".repeat(30)));
        assert!(!username("a") && !username(&"a".repeat(31)) && !username("a b"));
    }

    #[test]
    fn castling_and_en_passant_fields_of_a_fen() {
        let with = |castling: &str, ep: &str| fen(&format!("8/8/8/8/8/8/8/8 w {castling} {ep}"));
        for castling in ["-", "K", "KQkq", "Kq", "AHah", "bg"] {
            assert!(with(castling, "-"), "{castling}");
        }
        for castling in ["", "X", "KQkqK", "ZZ", "I", "i", "k-", "KQkq1"] {
            assert!(!with(castling, "-"), "{castling:?}");
        }
        for ep in ["-", "e3", "a6", "h3"] {
            assert!(with("-", ep), "{ep}");
        }
        for ep in ["", "e4", "i3", "e", "e33", "E3"] {
            assert!(!with("-", ep), "{ep:?}");
        }
    }

    #[test]
    fn game_ids_and_account_names() {
        assert!(game_id("AbCd1234") && game_id("AbCd1234Ef56"));
        assert!(!game_id("AbCd123") && !game_id("AbCd1234Ef567") && !game_id("AbCd-234"));
        assert!(game_id("cc-l12345") && game_id("cc-d1"));
        assert!(chesscom_game_id("cc-l12345") && !chesscom_game_id("AbCd1234"));
        assert!(chesscom_username("abc") && chesscom_username("a_b-c"));
        assert!(!chesscom_username("ab") && !chesscom_username("a b"));
    }

    #[test]
    fn identifiers_take_their_own_characters() {
        assert!(puzzle_angle("a") && puzzle_angle("Opening_1-b") && puzzle_angle(&"a".repeat(60)));
        assert!(!puzzle_angle("") && !puzzle_angle("a b") && !puzzle_angle(&"a".repeat(61)));
        assert!(theme_id("dark-2") && theme_id("a") && theme_id(&"a".repeat(32)));
        assert!(
            !theme_id("") && !theme_id("Dark") && !theme_id("a_b") && !theme_id(&"a".repeat(33))
        );
        assert!(run_detail_key("a_B1") && run_detail_key("a") && run_detail_key(&"a".repeat(30)));
        assert!(!run_detail_key("") && !run_detail_key("a-b") && !run_detail_key(&"a".repeat(31)));
    }
}
