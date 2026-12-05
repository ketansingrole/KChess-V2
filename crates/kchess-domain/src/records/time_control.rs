//! Lichess Board API time-control rules.

use crate::perf::Speed;
use crate::time_control;

/// Lichess perf formula: estimated game length = initial time + 40 × increment
/// (`crate::time_control::estimated_seconds`), for a clock set in minutes.
pub fn total_seconds(minutes: f64, increment: f64) -> f64 {
    time_control::estimated_seconds(minutes * 60.0, increment)
}

/// The Lichess speed of a time control set in minutes (`crate::time_control::speed`).
pub(crate) fn speed_for(minutes: f64, increment: f64) -> Speed {
    time_control::speed(minutes * 60.0, increment)
}

/// The name of a time control's Lichess perf: "Blitz".
pub fn perf_for(minutes: f64, increment: f64) -> &'static str {
    speed_for(minutes, increment).label()
}

/// Public matchmaking (`POST /api/board/seek`): Rapid and slower only.
pub fn can_board_seek(minutes: f64, increment: f64) -> bool {
    time_control::at_least(minutes * 60.0, increment, Speed::Rapid)
}

/// Direct challenge (`POST /api/challenge/{username}`): Blitz and slower.
pub fn can_direct_challenge(minutes: f64, increment: f64) -> bool {
    time_control::at_least(minutes * 60.0, increment, Speed::Blitz)
}

/// Whether the Board API plays this clock: a challenge to someone (`targeted`) from Blitz, a
/// seek from Rapid.
pub fn can_play_online(minutes: f64, increment: f64, targeted: bool) -> bool {
    if targeted {
        can_direct_challenge(minutes, increment)
    } else {
        can_board_seek(minutes, increment)
    }
}
