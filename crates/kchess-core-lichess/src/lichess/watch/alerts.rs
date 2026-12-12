use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::time::Instant;

use kchess_contracts::CoreEvent;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    BroadcastAlert, BroadcastRoundRef, BroadcastRoundStarted, BroadcastTourDetail, ProfileArea,
    ProfileChange,
};
use rusqlite::Connection;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::connection::NOBODY;
use crate::host::{Host, Level};
use crate::lichess::accounts::Lichess;
use crate::store::Database;
use crate::store::library;
use crate::time::now_ms;

pub const SOON: Duration = Duration::from_secs(60);
pub const NEAR: Duration = Duration::from_secs(10 * 60);
pub(crate) const LATE: Duration = Duration::from_secs(3 * 60 * 60);
pub const LATER: Duration = Duration::from_secs(15 * 60);
pub const RETRY: Duration = Duration::from_secs(60);

pub const MAX_ALERTS: usize = library::MAX_BROADCAST_ALERTS;

#[derive(Debug, PartialEq)]
pub struct Look {
    pub started: Vec<BroadcastRoundStarted>,
    pub alert: Option<BroadcastAlert>,
    pub next: Duration,
}

fn chosen(alert: &BroadcastAlert, round: &str) -> bool {
    alert.round_id.as_deref().is_none_or(|id| id == round)
}

pub fn look(alert: &BroadcastAlert, detail: &BroadcastTourDetail, now: i64) -> Look {
    let mut alert = alert.clone();
    alert.tour_name = detail.name.clone();
    let mut started = Vec::new();
    let wanted = alert.clone();
    for round in detail
        .rounds
        .iter()
        .filter(|round| chosen(&wanted, &round.id))
    {
        if alert.round_id.is_some() {
            alert.round_name = Some(round.name.clone());
        }
        if round.ongoing && !alert.told.contains(&round.id) {
            alert.told.push(round.id.clone());
            started.push(BroadcastRoundStarted {
                tour_id: detail.id.clone(),
                tour_name: detail.name.clone(),
                round_id: round.id.clone(),
                round_name: round.name.clone(),
            });
        }
    }
    alert
        .told
        .retain(|id| detail.rounds.iter().any(|round| &round.id == id));
    let waiting: Vec<_> = detail
        .rounds
        .iter()
        .filter(|round| chosen(&alert, &round.id))
        .filter(|round| !round.finished && !alert.told.contains(&round.id))
        .collect();
    let ended = match &alert.round_id {
        Some(_) => waiting.is_empty(),
        None => !detail.rounds.is_empty() && detail.rounds.iter().all(|round| round.finished),
    };
    let next = waiting
        .iter()
        .filter_map(|round| round.starts_at)
        .map(|at| wait_for(at, now))
        .min()
        .unwrap_or(LATER);
    Look {
        started,
        alert: (!ended).then_some(alert),
        next,
    }
}

fn wait_for(at: i64, now: i64) -> Duration {
    let until = at - now;
    let near = NEAR.as_millis() as i64;
    if until > near {
        return Duration::from_millis((until - near) as u64).min(LATER);
    }
    if -until <= LATE.as_millis() as i64 {
        SOON
    } else {
        LATER
    }
}

pub fn retry_after(failures: u32) -> Duration {
    RETRY
        .saturating_mul(1 << failures.saturating_sub(1).min(5))
        .min(LATER * 2)
}

fn begun(round: &BroadcastRoundRef) -> bool {
    round.ongoing || round.finished
}

pub fn set(
    alerts: &mut Vec<BroadcastAlert>,
    tour: &str,
    round: Option<&str>,
    on: bool,
    detail: Option<&BroadcastTourDetail>,
) -> Result<()> {
    let whole = |alert: &BroadcastAlert| alert.tour_id == tour && alert.round_id.is_none();
    let covered = alerts.iter().any(whole);
    let needed = || CoreError::new(kchess_contracts::said::LICHESS_DID_NOT_SEND_THE_BROADCAST);
    match (on, round) {
        (true, None) => {
            let detail = detail.ok_or_else(needed)?;
            alerts.retain(|alert| alert.tour_id != tour);
            alerts.push(BroadcastAlert {
                tour_id: tour.to_string(),
                tour_name: detail.name.clone(),
                round_id: None,
                round_name: None,
                told: detail
                    .rounds
                    .iter()
                    .filter(|round| begun(round))
                    .map(|round| round.id.clone())
                    .collect(),
            });
        }
        (true, Some(id)) => {
            if covered
                || alerts
                    .iter()
                    .any(|alert| alert.tour_id == tour && alert.round_id.as_deref() == Some(id))
            {
                return Ok(());
            }
            let detail = detail.ok_or_else(needed)?;
            let found = detail
                .rounds
                .iter()
                .find(|round| round.id == id)
                .ok_or_else(|| {
                    CoreError::new(kchess_contracts::said::THIS_ROUND_IS_NO_LONGER_IN_THE)
                })?;
            alerts.push(BroadcastAlert {
                tour_id: tour.to_string(),
                tour_name: detail.name.clone(),
                round_id: Some(id.to_string()),
                round_name: Some(found.name.clone()),
                told: begun(found).then(|| id.to_string()).into_iter().collect(),
            });
        }
        (false, None) => alerts.retain(|alert| alert.tour_id != tour),
        (false, Some(id)) => {
            alerts
                .retain(|alert| !(alert.tour_id == tour && alert.round_id.as_deref() == Some(id)));
            if covered {
                let detail = detail.ok_or_else(needed)?;
                let told = alerts
                    .iter()
                    .find(|alert| whole(alert))
                    .map(|alert| alert.told.clone())
                    .unwrap_or_default();
                alerts.retain(|alert| !whole(alert));
                alerts.extend(
                    detail
                        .rounds
                        .iter()
                        .filter(|round| {
                            round.id != id && !begun(round) && !told.contains(&round.id)
                        })
                        .map(|round| BroadcastAlert {
                            tour_id: tour.to_string(),
                            tour_name: detail.name.clone(),
                            round_id: Some(round.id.clone()),
                            round_name: Some(round.name.clone()),
                            told: Vec::new(),
                        }),
                );
            }
        }
    }
    if alerts.len() > MAX_ALERTS {
        return Err(CoreError::new(
            kchess_contracts::said::TOO_MANY_BROADCAST_ALERTS_REMOVE_ONE_FIRST,
        ));
    }
    Ok(())
}

#[derive(Default)]
pub struct AlertWatch {
    wake: Arc<Notify>,
    started: AtomicBool,
}

pub struct Watching {
    pub database: Arc<Database>,
    pub lichess: Arc<Lichess>,
    pub host: Arc<dyn Host>,
    pub lifetime: CancellationToken,
}

impl AlertWatch {
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn start(&self, tracker: &TaskTracker, watching: Watching) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let wake = Arc::clone(&self.wake);
        tracker.spawn(async move { run(watching, wake).await });
    }
}

async fn run(watching: Watching, wake: Arc<Notify>) {
    let Watching {
        database,
        lichess,
        host,
        lifetime,
    } = watching;
    let mut due: HashMap<String, Instant> = HashMap::new();
    let mut failures: HashMap<String, u32> = HashMap::new();
    loop {
        let tours = alerted_tours(&database, &*host).await;
        due.retain(|tour, _| tours.contains(tour));
        failures.retain(|tour, _| tours.contains(tour));
        for tour in &tours {
            if lifetime.is_cancelled() {
                return;
            }
            if due.get(tour).is_some_and(|at| *at > Instant::now()) {
                continue;
            }
            let next = look_at_tour(&database, &lichess, &*host, tour, &mut failures).await;
            due.insert(tour.clone(), Instant::now() + next);
        }
        let wait = due
            .values()
            .min()
            .map(|at| at.saturating_duration_since(Instant::now()));
        tokio::select! {
            () = lifetime.cancelled() => return,
            () = wake.notified() => {}
            () = async {
                match wait {
                    Some(wait) => tokio::time::sleep(wait).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
    }
}

async fn alerted_tours(database: &Arc<Database>, host: &dyn Host) -> Vec<String> {
    match database
        .read_async(|ctx| library::broadcast_alerts(ctx.host, ctx.db))
        .await
    {
        Ok(alerts) => {
            let mut tours: Vec<String> = alerts.into_iter().map(|alert| alert.tour_id).collect();
            tours.sort();
            tours.dedup();
            tours
        }
        Err(cause) => {
            host.log(
                Level::Warn,
                "broadcasts",
                &format!("Broadcast alerts unreadable: {}", cause.message),
            );
            Vec::new()
        }
    }
}

async fn look_at_tour(
    database: &Arc<Database>,
    lichess: &Lichess,
    host: &dyn Host,
    tour: &str,
    failures: &mut HashMap<String, u32>,
) -> Duration {
    match super::broadcast_tour(lichess, tour).await {
        Ok(detail) => {
            failures.remove(tour);
            let at = now_ms();
            let looked = database
                .write_async(move |ctx| look_at_broadcast(ctx.host, ctx.db, &detail, at))
                .await;
            match looked {
                Ok(seen) => {
                    for started in seen.started {
                        host.emit(CoreEvent::BroadcastRoundStarted(started));
                    }
                    if seen.changed {
                        host.emit(CoreEvent::ProfileChanged(ProfileChange {
                            areas: vec![ProfileArea::Broadcasts],
                            origin: NOBODY,
                        }));
                    }
                    seen.next
                }
                Err(cause) => {
                    host.log(
                        Level::Warn,
                        "broadcasts",
                        &format!("Broadcast alerts not saved: {}", cause.message),
                    );
                    RETRY
                }
            }
        }
        Err(cause) => {
            let failed = failures.entry(tour.to_string()).or_default();
            *failed += 1;
            if !cause.aborted {
                host.log(
                    Level::Warn,
                    "broadcasts",
                    &format!(
                        "Broadcast unavailable for its alert: {tour} {}",
                        cause.message
                    ),
                );
            }
            retry_after(*failed)
        }
    }
}

pub(crate) struct Seen {
    pub started: Vec<BroadcastRoundStarted>,
    pub changed: bool,
    pub next: Duration,
}

pub(crate) fn look_at_broadcast(
    host: &dyn Host,
    db: &Connection,
    detail: &BroadcastTourDetail,
    now: i64,
) -> Result<Seen> {
    let before = library::broadcast_alerts(host, db)?;
    let mut after = Vec::with_capacity(before.len());
    let mut started: Vec<BroadcastRoundStarted> = Vec::new();
    let mut next = LATER;
    for alert in &before {
        if alert.tour_id != detail.id {
            after.push(alert.clone());
            continue;
        }
        let look = look(alert, detail, now);
        for round in look.started {
            if !started.iter().any(|told| told.round_id == round.round_id) {
                started.push(round);
            }
        }
        next = next.min(look.next);
        after.extend(look.alert);
    }
    let changed = after != before;
    if changed {
        library::write_broadcast_alerts(db, &after)?;
    }
    Ok(Seen {
        started,
        changed,
        next,
    })
}
