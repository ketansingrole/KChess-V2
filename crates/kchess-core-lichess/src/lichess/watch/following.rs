//! Following alerts: the players on the Following list (the accounts added without a login) are
//! looked up on Lichess every `EVERY` while `notifyFollowing` and notifications are on, and a game
//! one of them starts is told once (`following:game-started`). Lichess streams the games between
//! a list of players, not each one's games, so their status (`/api/users/status`, the presence
//! the Following page shows) is read instead. A game already under way when a player is first
//! looked at (KChess started, the player just added, the alert just turned on) is not told.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use kchess_contracts::CoreEvent;
use kchess_contracts::types::{FollowedGameStarted, PresenceReport};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::host::{Host, Level};
use crate::lichess::online::OnlineSession;
use crate::store::{Database, games};

/// How often the Following list is looked up.
pub(crate) const EVERY: Duration = Duration::from_secs(60);
/// The most players Lichess answers the status of in one request.
pub(crate) const PER_REQUEST: usize = 100;

/// The game each player on the list was last seen playing, by lower-cased name; `None` for one
/// seen playing nothing yet.
pub(crate) type Seen = HashMap<String, Option<String>>;

/// The games `report` shows the list's `players` started since `seen`, which it brings up to date.
/// A player seen for the first time is only noted; one Lichess left out keeps what was seen.
pub(crate) fn look(
    seen: &mut Seen,
    players: &[String],
    report: &PresenceReport,
) -> Vec<FollowedGameStarted> {
    let mut started = Vec::new();
    seen.retain(|key, _| players.iter().any(|name| name.to_lowercase() == *key));
    for name in players {
        let key = name.to_lowercase();
        let Some(presence) = report.users.get(&key) else {
            continue;
        };
        let game = presence.playing_id.clone().filter(|_| presence.playing);
        match seen.get(&key) {
            None => {
                seen.insert(key, game);
            }
            Some(last) => {
                if let Some(game) = game
                    && last.as_ref() != Some(&game)
                {
                    seen.insert(key, Some(game.clone()));
                    started.push(FollowedGameStarted {
                        username: name.clone(),
                        game_id: game,
                    });
                }
            }
        }
    }
    started
}

/// The watch over the Following list: one task for the core's life.
#[derive(Default)]
pub struct FollowingWatch {
    wake: Arc<Notify>,
    started: AtomicBool,
    /// Tests only: the looks asked for (`look_now`), and the last one begun after an ask and
    /// finished.
    asked: Arc<AtomicU64>,
    served: Arc<AtomicU64>,
}

/// What the watch reads and tells.
pub struct Watching {
    pub database: Arc<Database>,
    pub online: OnlineSession,
    pub host: Arc<dyn Host>,
    pub lifetime: CancellationToken,
}

impl FollowingWatch {
    /// Starts the watch once, on `tracker` so the core's close waits for it.
    pub fn start(&self, tracker: &TaskTracker, watching: Watching) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let (wake, asked, served) = (
            Arc::clone(&self.wake),
            Arc::clone(&self.asked),
            Arc::clone(&self.served),
        );
        tracker.spawn(async move { run(watching, wake, asked, served).await });
    }

    /// Tests only: look now. Answers the look's number, which `served` reaches once a look begun
    /// after this ask has finished.
    #[cfg(any(test, feature = "test-support"))]
    pub fn look_now(&self) -> u64 {
        let ticket = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        self.wake.notify_one();
        ticket
    }

    /// Tests only: the last look asked for that has finished.
    #[cfg(any(test, feature = "test-support"))]
    pub fn served(&self) -> u64 {
        self.served.load(Ordering::SeqCst)
    }
}

/// The players to look up: none while the alert or notifications are off.
async fn players(database: &Arc<Database>) -> kchess_contracts::error::Result<Vec<String>> {
    database
        .read_async(|ctx| {
            let settings = games::get_settings(ctx.db)?.frontend;
            if !(settings.notifications_enabled && settings.notify_following) {
                return Ok(Vec::new());
            }
            Ok(games::load_app_data(ctx.db)?
                .accounts
                .into_iter()
                .filter(|account| !account.connected && account.game_alerts)
                .map(|account| account.username)
                .collect())
        })
        .await
}

async fn run(watching: Watching, wake: Arc<Notify>, asked: Arc<AtomicU64>, served: Arc<AtomicU64>) {
    let Watching {
        database,
        online,
        host,
        lifetime,
    } = watching;
    let mut seen = Seen::new();
    let mut failures = 0u32;
    loop {
        let serving = asked.load(Ordering::SeqCst);
        let players = players(&database).await.unwrap_or_else(|cause| {
            host.log(
                Level::Warn,
                "following",
                &format!("Following list unreadable: {}", cause.message),
            );
            Vec::new()
        });
        if players.is_empty() {
            // Off, or nobody to follow: a game under way when it comes back is not news.
            seen.clear();
        }
        let mut wait = EVERY;
        for chunk in players.chunks(PER_REQUEST) {
            if lifetime.is_cancelled() {
                return;
            }
            let ids: Vec<String> = chunk.iter().map(|name| name.to_lowercase()).collect();
            match online.fetch_presence(&ids, "").await {
                Ok(report) => {
                    failures = 0;
                    for started in look(&mut seen, &players, &report) {
                        host.emit(CoreEvent::FollowedGameStarted(started));
                    }
                }
                Err(cause) => {
                    failures += 1;
                    if !cause.aborted {
                        host.log(
                            Level::Warn,
                            "following",
                            &format!("Following list's status unavailable: {}", cause.message),
                        );
                    }
                    wait = super::alerts::retry_after(failures).max(EVERY);
                    break;
                }
            }
        }
        served.store(serving, Ordering::SeqCst);
        tokio::select! {
            () = lifetime.cancelled() => return,
            () = wake.notified() => {}
            () = tokio::time::sleep(wait) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_contracts::types::UserPresence;

    fn report(rows: &[(&str, Option<&str>)]) -> PresenceReport {
        PresenceReport {
            users: rows
                .iter()
                .map(|(name, game)| {
                    (
                        name.to_string(),
                        UserPresence {
                            online: true,
                            playing: game.is_some(),
                            signal: None,
                            playing_id: game.map(str::to_string),
                        },
                    )
                })
                .collect(),
            latency_ms: 0,
        }
    }

    fn told(started: &[FollowedGameStarted]) -> Vec<(&str, &str)> {
        started
            .iter()
            .map(|game| (game.username.as_str(), game.game_id.as_str()))
            .collect()
    }

    #[test]
    fn a_game_is_told_once_and_never_one_under_way_when_first_seen() {
        let players = vec!["Alice".to_string(), "Bob".to_string()];
        let mut seen = Seen::new();
        // Bob was already playing when first looked at.
        let first = look(
            &mut seen,
            &players,
            &report(&[("alice", None), ("bob", Some("g1"))]),
        );
        assert!(first.is_empty());
        let next = look(
            &mut seen,
            &players,
            &report(&[("alice", Some("g2")), ("bob", Some("g1"))]),
        );
        assert_eq!(told(&next), [("Alice", "g2")]);
        // The same game again, or Lichess leaving a player out, tells nothing.
        assert!(look(&mut seen, &players, &report(&[("alice", Some("g2"))])).is_empty());
        // Between games, then the same game id flickering back, is not a new game.
        assert!(
            look(
                &mut seen,
                &players,
                &report(&[("alice", None), ("bob", None)])
            )
            .is_empty()
        );
        assert!(look(&mut seen, &players, &report(&[("alice", Some("g2"))])).is_empty());
        let later = look(
            &mut seen,
            &players,
            &report(&[("alice", Some("g3")), ("bob", Some("g4"))]),
        );
        assert_eq!(told(&later), [("Alice", "g3"), ("Bob", "g4")]);
    }

    #[test]
    fn a_player_taken_off_the_list_and_added_again_starts_afresh() {
        let mut seen = Seen::new();
        let alice = vec!["Alice".to_string()];
        look(&mut seen, &alice, &report(&[("alice", None)]));
        look(&mut seen, &[], &report(&[]));
        assert!(seen.is_empty());
        // Back on the list mid-game: noted, not told.
        assert!(look(&mut seen, &alice, &report(&[("alice", Some("g1"))])).is_empty());
    }
}
