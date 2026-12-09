//! Broadcast alerts: the core keeps the rounds the player chose and watches Lichess's schedule
//! for them, telling each one once when it goes live and never a round nobody chose.

use kchess_contracts::types::{BroadcastRoundRef, BroadcastTourDetail};
use kchess_core_lichess::lichess::watch::alerts::{self};

const TOUR: &str = "tourAAAA";
const ROUNDS: [&str; 3] = ["roundA01", "roundA02", "roundA03"];

/// A round as Lichess lists it: under way, over, or due at `starts_at`.
#[derive(Clone, Copy, Default)]
struct State {
    ongoing: bool,
    finished: bool,
}

const LIVE: State = State {
    ongoing: true,
    finished: false,
};

fn detail(rounds: &[(&str, State, Option<i64>)]) -> BroadcastTourDetail {
    BroadcastTourDetail {
        id: TOUR.into(),
        name: "Open".into(),
        description: None,
        rounds: rounds
            .iter()
            .enumerate()
            .map(|(index, (id, state, starts_at))| BroadcastRoundRef {
                id: (*id).into(),
                name: format!("Round {}", index + 1),
                ongoing: state.ongoing,
                finished: state.finished,
                starts_at: *starts_at,
            })
            .collect(),
        default_round_id: None,
        info: Default::default(),
        team_table: false,
        group: None,
    }
}

/// Turning one round off under a whole tournament's alert keeps the rounds still to come.
#[test]
fn one_round_off_under_a_tournaments_alert_keeps_the_others() {
    let tour = detail(&[
        (ROUNDS[0], LIVE, None),
        (ROUNDS[1], State::default(), None),
        (ROUNDS[2], State::default(), None),
    ]);
    let mut alerts_set = Vec::new();
    alerts::set(&mut alerts_set, TOUR, None, true, Some(&tour)).unwrap();
    assert_eq!(alerts_set[0].told, [ROUNDS[0]]);
    // A round's alert under the tournament's changes nothing.
    alerts::set(&mut alerts_set, TOUR, Some(ROUNDS[1]), true, Some(&tour)).unwrap();
    assert_eq!(alerts_set.len(), 1);
    alerts::set(&mut alerts_set, TOUR, Some(ROUNDS[1]), false, Some(&tour)).unwrap();
    let rounds: Vec<_> = alerts_set
        .iter()
        .map(|alert| alert.round_id.as_deref())
        .collect();
    assert_eq!(rounds, [Some(ROUNDS[2])]);
    alerts::set(&mut alerts_set, TOUR, None, false, None).unwrap();
    assert!(alerts_set.is_empty());
}
