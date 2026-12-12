use serde::{Deserialize, Serialize};
use serde_json::Number;

use crate::misc::constants::ErrorKind;

crate::union!(
    Lane {
        Events = "events",
        Game = "game",
        Seek = "seek",
    }
);

crate::union!(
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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnlineConnection {
    pub session: Number,
    pub account: String,
    pub game_id: String,
    pub lane: Lane,
    pub phase: OnlinePhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ErrorKind>,
}

impl OnlineConnection {
    pub(crate) fn epoch(&self) -> f64 {
        self.session.as_f64().unwrap_or(f64::NAN)
    }

    pub fn checking(&self) -> bool {
        self.lane == Lane::Game && self.phase == OnlinePhase::Checking
    }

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
