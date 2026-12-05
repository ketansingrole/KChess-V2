//! The variants KChess plays: each one's Lichess key, name, hint and rules.

use serde::{Deserialize, Serialize};

crate::wire_enum!(
    /// A variant KChess plays, by its Lichess key on the wire. `ALL` lists them standard first, in
    /// the order the variant pickers list them, and `VARIANTS` their keys: the one list every crate
    /// checks a variant against.
    #[derive(Default)]
    Variant, VARIANTS {
        #[default]
        Standard = "standard",
        Chess960 = "chess960",
        KingOfTheHill = "kingOfTheHill",
        ThreeCheck = "threeCheck",
        Antichess = "antichess",
        Atomic = "atomic",
        Horde = "horde",
        RacingKings = "racingKings",
        Crazyhouse = "crazyhouse",
    }
);

impl Variant {
    /// The variant a Lichess game is played in: `fromPosition` (or none) is standard rules from
    /// another start; none for a variant KChess does not play.
    pub fn from_lichess(key: Option<&str>) -> Option<Variant> {
        match key {
            None | Some("" | "fromPosition") => Some(Variant::Standard),
            Some(key) => Variant::from_key(key),
        }
    }

    /// Its usual start as a FEN (Chess960's is the standard one).
    pub fn default_fen(self) -> String {
        crate::rules::make_fen(&crate::rules::default_position(self.rules()))
    }

    /// Why a game of it ends when its own goal is reached; none for the variants that end only
    /// as chess does.
    pub(crate) const fn win_reason(self) -> Option<&'static str> {
        Some(match self {
            Variant::KingOfTheHill => "King reached the centre",
            Variant::ThreeCheck => "Third check",
            Variant::Antichess => "Lost every piece",
            Variant::Atomic => "King exploded",
            Variant::Horde => "Horde captured",
            Variant::RacingKings => "King reached the eighth rank",
            Variant::Standard | Variant::Chess960 | Variant::Crazyhouse => return None,
        })
    }

    /// The name people and PGN readers know it by ("King of the Hill").
    pub const fn label(self) -> &'static str {
        match self {
            Variant::Standard => "Standard",
            Variant::Chess960 => "Chess960",
            Variant::KingOfTheHill => "King of the Hill",
            Variant::ThreeCheck => "Three-check",
            Variant::Antichess => "Antichess",
            Variant::Atomic => "Atomic",
            Variant::Horde => "Horde",
            Variant::RacingKings => "Racing Kings",
            Variant::Crazyhouse => "Crazyhouse",
        }
    }

    /// Its rules in one line, for a variant picker.
    pub const fn hint(self) -> &'static str {
        match self {
            Variant::Standard => "Normal chess.",
            Variant::Chess960 => "Pieces on the back rank are shuffled; castling still works.",
            Variant::KingOfTheHill => {
                "Win by bringing your king to one of the four centre squares."
            }
            Variant::ThreeCheck => "Win by giving check three times.",
            Variant::Antichess => "Captures are forced; lose all your pieces to win.",
            Variant::Atomic => "Captures explode, removing every piece next to them except pawns.",
            Variant::Horde => "White has 36 pawns and must checkmate; Black must capture them all.",
            Variant::RacingKings => {
                "No checks allowed; the first king to reach the eighth rank wins."
            }
            Variant::Crazyhouse => {
                "Captured pieces change sides and can be dropped back onto the board."
            }
        }
    }

    /// The rules a position follows: Chess960's are standard chess from another start.
    pub(crate) const fn rules(self) -> shakmaty::variant::Variant {
        use shakmaty::variant::Variant as Rules;
        match self {
            Variant::Standard | Variant::Chess960 => Rules::Chess,
            Variant::KingOfTheHill => Rules::KingOfTheHill,
            Variant::ThreeCheck => Rules::ThreeCheck,
            Variant::Antichess => Rules::Antichess,
            Variant::Atomic => Rules::Atomic,
            Variant::Horde => Rules::Horde,
            Variant::RacingKings => Rules::RacingKings,
            Variant::Crazyhouse => Rules::Crazyhouse,
        }
    }

    pub fn is_standard(&self) -> bool {
        *self == Variant::Standard
    }

    /// Whether it plays by standard rules (standard chess, and Chess960 with king-takes-rook
    /// castling), which Stockfish analyses.
    pub const fn standard_rules(self) -> bool {
        matches!(self, Variant::Standard | Variant::Chess960)
    }

    /// Fairy-Stockfish's `UCI_Variant`, for the variants Stockfish does not analyse.
    pub const fn fairy_name(self) -> Option<&'static str> {
        Some(match self {
            Variant::Standard | Variant::Chess960 => return None,
            Variant::Crazyhouse => "crazyhouse",
            Variant::Atomic => "atomic",
            Variant::Antichess => "antichess",
            Variant::Horde => "horde",
            Variant::KingOfTheHill => "kingofthehill",
            Variant::RacingKings => "racingkings",
            Variant::ThreeCheck => "3check",
        })
    }

    /// Whether repetition and the fifty-move rule draw a game, as Lichess counts them.
    pub(crate) const fn counts_repetition(self) -> bool {
        matches!(
            self,
            Variant::Standard
                | Variant::Chess960
                | Variant::KingOfTheHill
                | Variant::ThreeCheck
                | Variant::Atomic
        )
    }

    /// The variant a PGN `Variant` header names, standard without one; Chess960 for a name of
    /// standard rules that says 960 or Fischer.
    pub fn from_pgn_name(name: Option<&str>) -> Option<Variant> {
        use shakmaty::variant::Variant as Rules;
        Some(match crate::rules::pgn_variant(name)? {
            Rules::Chess => {
                let name = name.unwrap_or_default().to_lowercase();
                if name.contains("960") || name.contains("fischer") {
                    Variant::Chess960
                } else {
                    Variant::Standard
                }
            }
            Rules::Crazyhouse => Variant::Crazyhouse,
            Rules::KingOfTheHill => Variant::KingOfTheHill,
            Rules::ThreeCheck => Variant::ThreeCheck,
            Rules::Antichess => Variant::Antichess,
            Rules::Atomic => Variant::Atomic,
            Rules::Horde => Variant::Horde,
            Rules::RacingKings => Variant::RacingKings,
        })
    }
}

impl crate::named::Named<Variant> {
    /// The variant a Lichess game of this key is played in (`Variant::from_lichess`):
    /// `fromPosition` and the empty key are standard chess; none for a variant KChess does not
    /// play.
    pub fn played(&self) -> Option<Variant> {
        match self.known() {
            Some(variant) => Some(variant),
            None => Variant::from_lichess(Some(self.as_str())),
        }
    }

    /// Its name; a key KChess does not know reads as itself.
    pub fn label(&self) -> &str {
        match self.known() {
            Some(variant) => variant.label(),
            None => self.as_str(),
        }
    }
}

/// Where a game starts: its variant and the position before the first move.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct Setup {
    pub variant: Variant,
    pub fen: String,
}

impl Setup {
    /// The ordinary game from the usual start.
    pub fn standard() -> Setup {
        Setup {
            variant: Variant::Standard,
            fen: crate::rules::INITIAL_FEN.into(),
        }
    }

    /// Standard chess from `fen`.
    pub fn standard_at(fen: impl Into<String>) -> Setup {
        Setup {
            variant: Variant::Standard,
            fen: fen.into(),
        }
    }

    /// A game of `variant` from its usual start.
    pub fn of(variant: Variant) -> Setup {
        Setup {
            variant,
            fen: variant.default_fen(),
        }
    }

    pub fn is_standard_start(&self) -> bool {
        self.variant == Variant::Standard && self.fen == crate::rules::INITIAL_FEN
    }

    /// Its position; none when the FEN is not a legal one in its variant.
    pub fn position(&self) -> Option<shakmaty::variant::VariantPosition> {
        crate::rules::setup_start(self.variant, &self.fen)
    }
}

/// Whether a PGN's `Variant` header names a game the analysis board can play (any variant KChess
/// knows, or none at all).
pub fn pgn_analysable(pgn: &str) -> bool {
    pgn_variant(pgn).is_some()
}

/// The variant a PGN's `Variant` header names, standard without one; `None` for a variant KChess
/// does not know.
pub fn pgn_variant(pgn: &str) -> Option<Variant> {
    // The tags before the moves, one per line or (pasted into a one-line field) side by side.
    let mut name = None;
    let mut rest = pgn.trim_start();
    while let Some(tag) = rest.strip_prefix('[') {
        let Some(end) = tag.find(']') else { break };
        if let Some(value) = tag[..end].strip_prefix("Variant ") {
            name = value
                .trim()
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'));
        }
        rest = tag[end + 1..].trim_start();
    }
    Variant::from_pgn_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_variant_reads_back_from_its_pgn_name() {
        for &variant in Variant::ALL {
            assert_eq!(Variant::from_pgn_name(Some(variant.label())), Some(variant));
        }
        assert_eq!(VARIANTS[2], "kingOfTheHill");
        assert_eq!(Variant::from_pgn_name(None), Some(Variant::Standard));
        assert_eq!(
            Variant::from_pgn_name(Some("Fischerandom")),
            Some(Variant::Chess960)
        );
        assert_eq!(Variant::from_key("bughouse"), None);
        assert_eq!(Variant::from_lichess(None), Some(Variant::Standard));
        assert_eq!(
            Variant::from_lichess(Some("fromPosition")),
            Some(Variant::Standard)
        );
        assert_eq!(
            Variant::from_lichess(Some("crazyhouse")),
            Some(Variant::Crazyhouse)
        );
        assert_eq!(Variant::from_lichess(Some("bughouse")), None);
        assert_eq!(Variant::Chess960.default_fen(), crate::rules::INITIAL_FEN);
        assert!(Variant::Crazyhouse.default_fen().contains("[]"));
        assert_eq!(Variant::Horde.win_reason(), Some("Horde captured"));
        assert_eq!(Variant::Crazyhouse.win_reason(), None);
    }

    /// A Lichess variant key reads as the variant KChess plays, and writes back as it came:
    /// every known key unchanged, and one KChess does not know kept as Lichess sent it.
    #[test]
    fn a_lichess_variant_key_round_trips() {
        use crate::named::Named;
        for &variant in Variant::ALL {
            let json = serde_json::to_string(&variant).unwrap();
            assert_eq!(json, format!("\"{}\"", variant.as_str()));
            let read: Named<Variant> = serde_json::from_str(&json).unwrap();
            assert_eq!(read, Named::Known(variant));
            assert_eq!(read.played(), Some(variant));
            assert_eq!(read.label(), variant.label());
            assert_eq!(serde_json::to_string(&read).unwrap(), json);
        }
        for (key, played) in [
            ("fromPosition", Some(Variant::Standard)),
            ("", Some(Variant::Standard)),
            ("bughouse", None),
        ] {
            let json = serde_json::to_string(key).unwrap();
            let read: Named<Variant> = serde_json::from_str(&json).unwrap();
            assert_eq!(read, Named::Other(key.to_string()));
            assert_eq!(read.played(), played);
            assert_eq!(read.label(), key);
            assert_eq!(serde_json::to_string(&read).unwrap(), json);
        }
    }

    #[test]
    fn a_setup_crosses_as_its_variant_key_and_fen() {
        let setup = Setup::of(Variant::KingOfTheHill);
        let wire = serde_json::to_value(&setup).unwrap();
        assert_eq!(wire["variant"], "kingOfTheHill");
        assert_eq!(serde_json::from_value::<Setup>(wire).unwrap(), setup);
        assert!(Setup::standard().is_standard_start());
        assert!(!Setup::of(Variant::Chess960).is_standard_start());
    }

    /// Each variant's engine name, rules for a draw by repetition and picker hint.
    #[test]
    fn each_variant_names_its_engine_repetition_and_hint() {
        let table = [
            (Variant::Standard, None, true, "Normal chess."),
            (Variant::Chess960, None, true, "Pieces on the back rank"),
            (
                Variant::KingOfTheHill,
                Some("kingofthehill"),
                true,
                "four centre squares",
            ),
            (
                Variant::ThreeCheck,
                Some("3check"),
                true,
                "check three times",
            ),
            (
                Variant::Antichess,
                Some("antichess"),
                false,
                "Captures are forced",
            ),
            (Variant::Atomic, Some("atomic"), true, "Captures explode"),
            (Variant::Horde, Some("horde"), false, "36 pawns"),
            (
                Variant::RacingKings,
                Some("racingkings"),
                false,
                "No checks",
            ),
            (
                Variant::Crazyhouse,
                Some("crazyhouse"),
                false,
                "change sides",
            ),
        ];
        for (variant, fairy, repetition, hint) in table {
            assert_eq!(variant.fairy_name(), fairy, "{variant:?}");
            assert_eq!(variant.counts_repetition(), repetition, "{variant:?}");
            assert!(variant.hint().contains(hint), "{variant:?}");
        }
    }

    /// A setup's position is its own variant's, from its own FEN; none for an unusable FEN.
    #[test]
    fn a_setup_reads_its_own_position() {
        let position = Setup::of(Variant::Crazyhouse).position().unwrap();
        assert_eq!(
            crate::rules::variant_of(&position),
            shakmaty::variant::Variant::Crazyhouse
        );
        let fen = "4k3/8/8/8/8/8/8/4K2R w K - 0 1";
        let position = Setup::standard_at(fen).position().unwrap();
        assert_eq!(crate::rules::make_fen(&position), fen);
        assert!(Setup::standard_at("not a fen").position().is_none());
    }
}

#[cfg(test)]
mod pgn_tests {
    use super::Variant;
    use super::{pgn_analysable, pgn_variant};

    #[test]
    fn known_variants_are_analysable_and_standard_ones_follow_standard_rules() {
        for pgn in [
            "1. e4 e5 *",
            "[Event \"x\"]\n\n1. e4 *",
            "[Variant \"Standard\"]\n\n1. e4 *",
            "[Variant \"Chess960\"]\n[FEN \"x\"]\n\n1. e4 *",
        ] {
            assert!(
                pgn_analysable(pgn) && pgn_variant(pgn).is_some_and(Variant::standard_rules),
                "{pgn}"
            );
        }
        for pgn in [
            "[Variant \"Atomic\"]\n\n1. e4 *",
            "[Event \"x\"]\n[Variant \"Crazyhouse\"]\n\n1. e4 *",
            // Pasted into a one-line field, the tags sit side by side.
            "[Event \"x\"] [Variant \"Crazyhouse\"] 1. e4 *",
        ] {
            assert!(
                pgn_analysable(pgn) && !pgn_variant(pgn).is_some_and(Variant::standard_rules),
                "{pgn}"
            );
        }
        assert!(!pgn_analysable("[Variant \"Something else\"]\n\n1. e4 *"));
        assert_eq!(pgn_variant("1. e4 *"), Some(Variant::Standard));
        assert_eq!(
            pgn_variant("[Variant \"Chess960\"]\n\n*"),
            Some(Variant::Chess960)
        );
        assert_eq!(
            pgn_variant("[Variant \"King of the Hill\"]\n\n*"),
            Some(Variant::KingOfTheHill)
        );
        assert_eq!(pgn_variant("[Variant \"Something else\"]\n\n*"), None);
    }
}
