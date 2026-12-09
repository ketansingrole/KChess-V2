//! Broadcast alerts: the core keeps the rounds the player chose and watches Lichess's schedule
//! for them, telling each one once when it goes live and never a round nobody chose.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::fixtures::{Recording, Reply, serve};
use kchess_contracts::types::{BroadcastAlert, BroadcastRoundRef, BroadcastTourDetail};
use kchess_core::{Config, Core, TestSwitches};
use kchess_core_lichess::lichess::watch::alerts::{self, LATER, NEAR, SOON};
use serde_json::{Value, json};

const TOUR: &str = "tourAAAA";
const OTHER: &str = "tourBBBB";
const ROUNDS: [&str; 3] = ["roundA01", "roundA02", "roundA03"];
const OTHER_ROUND: &str = "roundB01";

/// A round as Lichess lists it: under way, over, or due at `starts_at`.
#[derive(Clone, Copy, Default)]
struct State {
    ongoing: bool,
    finished: bool,
}

/// The two tournaments' rounds, which the test moves along.
type Schedule = Arc<Mutex<Vec<(&'static str, &'static str, State)>>>;

fn tour(schedule: &Schedule, id: &str) -> Value {
    let hour = 3_600_000i64;
    let now = kchess_core::time::now_ms();
    let rounds: Vec<Value> = schedule
        .lock()
        .unwrap()
        .iter()
        .filter(|(tour, _, _)| *tour == id)
        .enumerate()
        .map(|(index, (_, round, state))| {
            json!({
                "id": round,
                "name": format!("Round {}", index + 1),
                "ongoing": state.ongoing,
                "finished": state.finished,
                "startsAt": now + (index as i64 - 1) * hour,
            })
        })
        .collect();
    json!({ "tour": { "id": id, "name": format!("Open {id}") }, "rounds": rounds })
}

fn set(schedule: &Schedule, round: &str, state: State) {
    for entry in schedule.lock().unwrap().iter_mut() {
        if entry.1 == round {
            entry.2 = state;
        }
    }
}

const LIVE: State = State {
    ongoing: true,
    finished: false,
};
const OVER: State = State {
    ongoing: false,
    finished: true,
};

/// The rounds told so far, in order.
fn told(host: &Recording) -> Vec<String> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "broadcast:round-started")
        .map(|(_, payload)| payload["roundId"].as_str().unwrap_or_default().to_string())
        .collect()
}

async fn look(core: &Core) {
    tokio::time::timeout(
        Duration::from_secs(20),
        core.look_at_broadcast_alerts_for_tests(),
    )
    .await
    .expect("the alert watch looked");
}

async fn alerts(core: &Core) -> Vec<BroadcastAlert> {
    serde_json::from_value(core.call("broadcastAlerts", vec![]).await.unwrap()).unwrap()
}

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
