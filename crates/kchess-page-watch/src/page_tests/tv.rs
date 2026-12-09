//! TV: the channels, the game on each, and the watched game's board, moves and buttons.

use std::time::Duration;

use kchess_contracts::types::{TvChannel, WatchPhase};
use kchess_ui_nav::page::{PageAction as _, PageView};

use super::*;
use crate::{Action, Tab, live};

fn channel_target(channel: &str) -> Value {
    json!({ "channel": channel })
}

fn game_target(game: &str) -> Value {
    json!({ "gameId": game })
}

/// A state of `session`'s feed.
fn state(session: u64, phase: &str, message: Option<&str>, kind: Option<&str>) -> CoreEvent {
    let mut state = json!({ "session": session, "phase": phase });
    if let Some(message) = message {
        state["message"] = json!(message);
    }
    if let Some(kind) = kind {
        state["kind"] = json!(kind);
    }
    CoreEvent::WatchState(from(state))
}

/// The player named at the top of the board (0) or at its foot (1).
fn player_at(page: &mut Watch, slot: usize) -> Option<String> {
    page.label(("watch-player", slot))
}

