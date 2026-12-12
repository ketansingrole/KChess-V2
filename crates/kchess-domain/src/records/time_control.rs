use crate::perf::Speed;
use crate::time_control;

pub fn total_seconds(minutes: f64, increment: f64) -> f64 {
    time_control::estimated_seconds(minutes * 60.0, increment)
}

pub(crate) fn speed_for(minutes: f64, increment: f64) -> Speed {
    time_control::speed(minutes * 60.0, increment)
}

pub fn perf_for(minutes: f64, increment: f64) -> &'static str {
    speed_for(minutes, increment).label()
}

pub fn can_board_seek(minutes: f64, increment: f64) -> bool {
    time_control::at_least(minutes * 60.0, increment, Speed::Rapid)
}

pub fn can_direct_challenge(minutes: f64, increment: f64) -> bool {
    time_control::at_least(minutes * 60.0, increment, Speed::Blitz)
}

pub fn can_play_online(minutes: f64, increment: f64, targeted: bool) -> bool {
    if targeted {
        can_direct_challenge(minutes, increment)
    } else {
        can_board_seek(minutes, increment)
    }
}
