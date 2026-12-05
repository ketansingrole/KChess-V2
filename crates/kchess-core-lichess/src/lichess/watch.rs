//! Watching Lichess games: TV channels and the games they show, a game by id, broadcast rounds
//! and the broadcast listings; players' games and boards side by side (`games`).
//!
//! One watch runs at a time. Starting another stops the last, and frames or states of a stopped
//! session are never reported. Frames go to a `WatchSink` (`HostSink` emits `watch:state`,
//! `watch:frame` and `watch:broadcast` on the host). Lining a TV game's moves up with its delayed
//! export runs in the background, and the board never waits for it: Lichess leaves an ongoing
//! game's last three plies out of the export, which the line-up finds from the feed's position
//! (`tv_moves`). A failure shows where the moves go.

use kchess_contracts::CoreEvent;
use std::sync::Arc;
use std::time::Duration;

pub use kchess_contracts::types::{
    BroadcastGame, BroadcastRoundPlace, BroadcastRoundRef, BroadcastSummary, BroadcastTourDetail,
    BroadcastUpdate, TvChannel, TvPastGame, WatchClock, WatchFrame, WatchPlayer, WatchState,
    WatchTarget,
};

use crate::host::Host;

pub mod alerts;
mod feed;
pub mod following;
mod games;
mod listings;
mod organise;
mod spectator;

pub(crate) use feed::display_fen;
pub use feed::{
    GameDetails, TvGame, TvMoves, align_tv_moves, broadcast_game, live_game, parse_game_details,
    parse_tv_game, tv_moves, tv_moves_since,
};
pub use games::GameStreams;
pub use listings::{
    broadcast_player_games, broadcast_players, broadcast_round, broadcast_summaries,
    broadcast_teams, broadcast_tour, broadcasts, current_game, current_simuls, game_chat,
    live_streamers, official_broadcasts, tv_channel_games, tv_channels, user_broadcasts,
};
pub use organise::{
    broadcast_games, create as create_broadcast, create_round as create_broadcast_round,
    my_rounds as my_broadcast_rounds, push as push_broadcast_round,
    reset_round as reset_broadcast_round, update as update_broadcast,
    update_round as update_broadcast_round,
};
pub use spectator::Spectator;

pub use kchess_domain::misc::constants::TV_CHANNELS;

/// How many earlier games a TV channel keeps for the session.
const PAST_GAMES: usize = 6;
/// The longest broadcast PGN read, in UTF-16 units.
const MAX_BROADCAST_PGN: usize = 200_000;
/// The most PGN text the round stream keeps waiting for a game to end.
const MAX_PGN: usize = 2_000_000;

/// Where watch frames, states and broadcast updates go.
pub trait WatchSink: Send + Sync {
    fn frame(&self, frame: WatchFrame);
    fn state(&self, state: WatchState);
    fn broadcast(&self, update: BroadcastUpdate);
}

/// The sink of the host: `watch:frame`, `watch:state` and `watch:broadcast` events.
pub struct HostSink {
    host: Arc<dyn Host>,
    /// The client watching (`crate::connection`), or every client.
    connection: Option<u64>,
}

impl HostSink {
    pub fn new(host: Arc<dyn Host>) -> HostSink {
        HostSink {
            host,
            connection: None,
        }
    }

    /// A sink whose events go to one client only.
    pub fn to(host: Arc<dyn Host>, connection: u64) -> HostSink {
        HostSink {
            host,
            connection: Some(connection),
        }
    }

    fn emit(&self, event: CoreEvent) {
        match self.connection {
            Some(connection) => self.host.emit_to(connection, event),
            None => self.host.emit(event),
        }
    }
}

impl WatchSink for HostSink {
    fn frame(&self, frame: WatchFrame) {
        self.emit(CoreEvent::WatchFrame(Box::new(frame)));
    }

    fn state(&self, state: WatchState) {
        self.emit(CoreEvent::WatchState(state));
    }

    fn broadcast(&self, update: BroadcastUpdate) {
        self.emit(CoreEvent::WatchBroadcast(update));
    }
}

/// The watches of every client: one `Spectator` per connection, so two windows watch two
/// channels at once. Each one's frames go to its own client. Cloning shares them.
#[derive(Clone)]
pub struct Spectators {
    lichess: Arc<crate::lichess::accounts::Lichess>,
    host: Arc<dyn Host>,
    watches: Arc<std::sync::Mutex<std::collections::BTreeMap<u64, Spectator>>>,
    /// The games streams beside the watches, which stop with them.
    games: GameStreams,
}

impl Spectators {
    pub(crate) fn new(
        lichess: Arc<crate::lichess::accounts::Lichess>,
        host: Arc<dyn Host>,
    ) -> Spectators {
        Spectators {
            games: GameStreams::new(Arc::clone(&lichess), Arc::clone(&host)),
            lichess,
            host,
            watches: Arc::default(),
        }
    }

    /// The calling connection's watch, made on first use.
    pub fn mine(&self) -> Spectator {
        let connection = crate::connection::current_or_app();
        let mut watches = crate::tasks::lock(&self.watches);
        watches
            .entry(connection)
            .or_insert_with(|| {
                Spectator::new(
                    Arc::clone(&self.lichess),
                    Arc::new(HostSink::to(Arc::clone(&self.host), connection)),
                )
            })
            .clone()
    }

    fn all(&self) -> Vec<Spectator> {
        self.watches
            .lock()
            .map(|watches| watches.values().cloned().collect())
            .unwrap_or_default()
    }

    /// The games streams: players' games and boards watched side by side.
    pub fn games(&self) -> &GameStreams {
        &self.games
    }

    /// Stops every client's watch and games streams: a live game, closing.
    pub fn stop(&self) {
        for spectator in self.all() {
            spectator.stop();
        }
        self.games.stop_all();
    }

    /// The calling connection's watch only.
    /// With `session`, only that watch: a stop sent before a newer watch began, but handled
    /// after it, must not end the newer one.
    pub fn stop_mine(&self, session: Option<u64>) {
        let connection = crate::connection::current_or_app();
        let spectator = self
            .watches
            .lock()
            .ok()
            .and_then(|watches| watches.get(&connection).cloned());
        if let Some(spectator) = spectator {
            match session {
                Some(session) => spectator.stop_session(session),
                None => spectator.stop(),
            }
        }
    }

    /// A client went away: its watch and games streams stop.
    pub fn forget(&self, connection: u64) {
        self.games.forget(connection);
        let spectator = self
            .watches
            .lock()
            .ok()
            .and_then(|mut watches| watches.remove(&connection));
        if let Some(spectator) = spectator {
            spectator.stop();
        }
    }
}

/// How a TV game is lined up with its delayed export: each move the feed sends fetches the
/// export at once, then every `delay` for `attempts` tries in all while the feed stays quiet.
#[derive(Clone, Copy, Debug)]
pub struct LineUpTiming {
    pub delay: Duration,
    pub attempts: u32,
}

impl Default for LineUpTiming {
    fn default() -> LineUpTiming {
        LineUpTiming {
            delay: Duration::from_secs(5),
            attempts: 4,
        }
    }
}
