//! Use my Lichess settings: the account's Lichess preferences that KChess has a setting for,
//! applied once after the person sees what changes. Each is mapped to KChess's own choice; one
//! Lichess did not send, or a piece set or board KChess does not have, is left as it is.

use kchess_contracts::types::{
    CoordinateMode, FrontendPreferences, LichessPreferences, PieceAnimation, PromotionMode,
};
use kchess_ui_board::board::looks;

use kchess_ui_app::settings::SettingKey;

use super::{ANIMATIONS, COORDINATES, PROMOTIONS, defaults, name_of};

/// A yes/no setting: its stored name, what Lichess has, and the setting itself.
type Toggle = (
    SettingKey,
    Option<bool>,
    fn(&mut FrontendPreferences) -> &mut bool,
);

/// A setting that changes: its name as its Settings row has it, and its new value.
#[derive(Debug, PartialEq)]
pub(crate) struct Change {
    pub setting: String,
    pub value: String,
}

/// `now` with `prefs` applied, and what that changes, in Settings' order.
pub(crate) fn adopted(
    prefs: &LichessPreferences,
    now: &FrontendPreferences,
) -> (FrontendPreferences, Vec<Change>) {
    let mut next = now.clone();
    let mut changes = Vec::new();
    let mut note = |key: SettingKey, value: String| {
        let setting = defaults::name(key)
            .map_or(key.stored_name(), |(name, _)| name)
            .to_string();
        changes.push(Change { setting, value });
    };
    let on_off = |on: bool| if on { "On" } else { "Off" }.to_string();

    if let Some(id) = prefs.board_theme.as_deref()
        && let Some(board) = looks::boards().iter().find(|board| board.id == id)
        && next.board_theme != id
    {
        next.board_theme = id.to_string();
        note(SettingKey::BoardTheme, board.name.clone());
    }
    if let Some(id) = prefs.piece_set.as_deref()
        && let Some(set) = looks::piece_sets().iter().find(|set| set.id == id)
        && next.piece_set != id
    {
        next.piece_set = id.to_string();
        note(SettingKey::PieceSet, set.name.clone());
    }
    if let Some(animation) = prefs.animation.and_then(animation)
        && next.piece_animation != animation
    {
        next.piece_animation = animation;
        note(
            SettingKey::PieceAnimation,
            name_of(&ANIMATIONS, animation).to_string(),
        );
    }
    if let Some(coordinates) = prefs.coords.and_then(coordinates)
        && next.coordinates != coordinates
    {
        next.coordinates = coordinates;
        note(
            SettingKey::Coordinates,
            name_of(&COORDINATES, coordinates).to_string(),
        );
    }
    if let Some(promotion) = prefs.auto_queen.and_then(promotion)
        && next.promotion != promotion
    {
        next.promotion = promotion;
        note(
            SettingKey::Promotion,
            name_of(&PROMOTIONS, promotion).to_string(),
        );
    }
    let toggles: [Toggle; 5] = [
        (SettingKey::ShowLegalMoves, prefs.destination, |f| {
            &mut f.show_legal_moves
        }),
        (SettingKey::HighlightMoves, prefs.highlight, |f| {
            &mut f.highlight_moves
        }),
        (SettingKey::Premove, prefs.premove, |f| &mut f.premove),
        // Lichess's zen has "in games only" (2) besides on (1): KChess's is for games anyway.
        (
            SettingKey::Blindfold,
            prefs.blindfold.map(|on| on != 0),
            |f| &mut f.blindfold,
        ),
        (SettingKey::ZenMode, prefs.zen.map(|zen| zen != 0), |f| {
            &mut f.zen_mode
        }),
    ];
    for (key, wanted, field) in toggles {
        if let Some(wanted) = wanted
            && *field(&mut next) != wanted
        {
            *field(&mut next) = wanted;
            note(key, on_off(wanted));
        }
    }
    (next, changes)
}

/// Lichess's piece animation: none, fast, normal, slow.
fn animation(code: u8) -> Option<PieceAnimation> {
    Some(match code {
        0 => PieceAnimation::None,
        1 => PieceAnimation::Fast,
        2 => PieceAnimation::Normal,
        3 => PieceAnimation::Slow,
        _ => return None,
    })
}

/// Lichess's coordinates: none, inside, outside, or on every square.
fn coordinates(code: u8) -> Option<CoordinateMode> {
    Some(match code {
        0 => CoordinateMode::None,
        1 => CoordinateMode::Inside,
        3 => CoordinateMode::Squares,
        2 => CoordinateMode::Outside,
        _ => return None,
    })
}

/// Lichess's auto-queen: never (1), when premoving (2), always (3).
fn promotion(code: u8) -> Option<PromotionMode> {
    Some(match code {
        1 => PromotionMode::Ask,
        2 => PromotionMode::Premove,
        3 => PromotionMode::Queen,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{Change, adopted};
    use kchess_contracts::types::{
        CoordinateMode, LichessPreferences, PieceAnimation, PromotionMode,
    };

    fn now() -> kchess_contracts::types::FrontendPreferences {
        let mut now = kchess_contracts::defaults::default_settings()
            .expect("defaults")
            .frontend;
        now.board_theme = "brown".into();
        now.piece_set = "cburnett".into();
        now.piece_animation = PieceAnimation::Normal;
        now.coordinates = CoordinateMode::Inside;
        now.promotion = PromotionMode::Ask;
        now.show_legal_moves = true;
        now.highlight_moves = true;
        now.premove = true;
        now.blindfold = false;
        now.zen_mode = false;
        now
    }

    #[test]
    fn lichess_coordinates_on_every_square_are_kept() {
        let prefs = LichessPreferences {
            coords: Some(3),
            ..LichessPreferences::default()
        };
        let (next, _) = adopted(&prefs, &now());
        assert_eq!(next.coordinates, CoordinateMode::Squares);
    }

    /// Each Lichess code reaches its KChess choice, and only what differs is listed.
    #[test]
    fn lichess_choices_become_kchess_settings() {
        let prefs = LichessPreferences {
            premove: Some(false),
            auto_queen: Some(3),
            animation: Some(1),
            coords: Some(2),
            destination: Some(true),
            highlight: Some(false),
            zen: Some(2),
            blindfold: Some(0),
            piece_set: Some("merida".into()),
            board_theme: Some("blue".into()),
        };
        let (next, changes) = adopted(&prefs, &now());
        assert_eq!(next.board_theme, "blue");
        assert_eq!(next.piece_set, "merida");
        assert_eq!(next.piece_animation, PieceAnimation::Fast);
        assert_eq!(next.coordinates, CoordinateMode::Outside);
        assert_eq!(next.promotion, PromotionMode::Queen);
        assert!(!next.highlight_moves);
        assert!(!next.premove);
        assert!(next.zen_mode);
        let settings: Vec<&str> = changes.iter().map(|c| c.setting.as_str()).collect();
        assert_eq!(
            settings,
            [
                "Board theme",
                "Piece set",
                "Piece animation",
                "Board coordinates",
                "Pawn promotion",
                "Highlight the last move and check",
                "Premoves",
                "Zen mode",
            ]
        );
        assert_eq!(
            changes[4],
            Change {
                setting: "Pawn promotion".into(),
                value: "Always queen".into()
            }
        );
    }

    /// A piece set or board KChess lacks, a code Lichess may add later and a preference it did
    /// not send leave the setting as it is.
    #[test]
    fn what_kchess_lacks_is_left_alone() {
        let prefs = LichessPreferences {
            piece_set: Some("no-such-set".into()),
            board_theme: Some("no-such-board".into()),
            animation: Some(9),
            coords: Some(9),
            ..LichessPreferences::default()
        };
        let (next, changes) = adopted(&prefs, &now());
        assert_eq!(next, now());
        assert!(changes.is_empty(), "{changes:?}");
    }
}
