//! Players as the page names them.

use super::*;

/// "GM Name (2800)": a player as Lichess labels them.
pub(crate) fn label(player: &WatchPlayer) -> String {
    player_label(player.title.as_deref(), &player.name, player.rating)
}

/// The player on `side` of a game.
pub(crate) fn player_of<'a>(
    white: &'a WatchPlayer,
    black: &'a WatchPlayer,
    side: Color,
) -> &'a WatchPlayer {
    match side {
        Color::White => white,
        Color::Black => black,
    }
}

/// A watched game's players, as the analysis board names them.
pub(crate) fn origin_of(
    white: &WatchPlayer,
    black: &WatchPlayer,
) -> crate::game::played::GameOrigin {
    crate::game::played::GameOrigin {
        white: Some(white.name.clone()),
        black: Some(black.name.clone()),
        ..Default::default()
    }
}

/// "GM Carlsen (2850)": a player's title, name and rating.
pub(crate) fn player_label(title: Option<&str>, name: &str, rating: Option<f64>) -> String {
    let mut text = String::new();
    if let Some(title) = title {
        text.push_str(title);
        text.push(' ');
    }
    text.push_str(name);
    if let Some(rating) = rating {
        text.push_str(&format!(" ({rating})"));
    }
    text
}
