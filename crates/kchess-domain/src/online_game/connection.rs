//! The core's report on an online connection (`online:state`), as the core writes it and the
//! online game reads it.

use serde::{Deserialize, Serialize};
use serde_json::Number;

use crate::misc::constants::ErrorKind;

crate::union!(
    /// Which online stream a message arrived on.
    Lane {
        Events = "events",
        Game = "game",
        Seek = "seek",
    }
);

crate::union!(
    /// Connection state of the online play session.
    OnlinePhase {
        Checking = "checking",
        Connecting = "connecting",
        Connected = "connected",
        Reconnecting = "reconnecting",
        Disconnected = "disconnected",
        AuthRequired = "auth-required",
        Idle = "idle",
    }
);

/// One report on a connection. `session` is the connection's epoch: a report from an older
/// session than the board follows is stale.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnlineConnection {
    /// A whole number as the core counts it; the board's own report while it checks for a game
    /// (`Run::checking`) writes the epoch it holds, which stays the number it was.
    pub session: Number,
    pub account: String,
    pub game_id: String,
    pub lane: Lane,
    pub phase: OnlinePhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The kind of failure that caused this state, so the page offers what can help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ErrorKind>,
}

impl OnlineConnection {
    /// The epoch, as the board compares it.
    pub(crate) fn epoch(&self) -> f64 {
        self.session.as_f64().unwrap_or(f64::NAN)
    }

    /// Lichess is asked for a game in progress.
    pub fn checking(&self) -> bool {
        self.lane == Lane::Game && self.phase == OnlinePhase::Checking
    }

    /// The phases that mean the game is not reachable right now.
    pub(crate) fn unreachable(&self) -> bool {
        matches!(
            self.phase,
            OnlinePhase::Checking
                | OnlinePhase::Reconnecting
                | OnlinePhase::Disconnected
                | OnlinePhase::AuthRequired
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

}
