//! Following, Streamers, Simuls, TV's other games and the boards side by side.

use kchess_ui_nav::page::PageView;

use super::*;
use crate::Tab;

/// The followed players' games stream's session, as the core answers it.
const FOLLOWING: u64 = 40;
/// The boards' stream's session.
const BOARDS: u64 = 50;

/// A games stream's update: `games` now, and whether it ended (with `error`, unless empty).
fn games_update(session: u64, games: Vec<Value>, ended: Option<&str>) -> CoreEvent {
    let mut update = json!({ "session": session, "games": games });
    if let Some(error) = ended {
        update["ended"] = json!(true);
        if !error.is_empty() {
            update["error"] = json!(error);
        }
    }
    CoreEvent::WatchGames(from(update))
}

/// Presence: carol plays a game of her own, dave is online and idle, erin is offline.
fn presence() -> Value {
    json!({ "users": {
        "carol": { "online": true, "playing": true, "playingId": "carolgame" },
        "dave": { "online": true, "playing": false },
        "erin": { "online": false, "playing": false },
    }, "latencyMs": 10 })
}

/// A player's current game, found by their name.
fn current_game(
    call: calls::CurrentGame,
) -> Result<kchess_contracts::types::PlayerGame, kchess_contracts::CoreError> {
    Ok(from(json!({
        "gameId": format!("{}-now", call.username.0),
        "ongoing": true,
    })))
}

/// The page on Following, with carol, dave and erin followed.
fn following(cx: &mut gpui_kit::TestAppContext) -> Watch {
    let mut page = open_with(cx, &["carol", "dave", "erin"], |script| {
        script
            .answer::<calls::Presence>(from(presence()))
            .answer::<calls::WatchPlayersGames>(FOLLOWING)
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(())
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Friends);
    page
}

