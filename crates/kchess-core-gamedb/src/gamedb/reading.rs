//! Reading one database: its games a page at a time, one game, its opening tree, a position
//! looked up in it, and its reports on a player, an event and its names.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::{GameDbService, StopOnDrop, event, explore, names, report, scan, search, tree};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    GameDbEventReport, GameDbNameGroup, GameDbPage, GameDbPlayerReport, GameDbQuery, LookupOptions,
    PositionLookup,
};

impl GameDbService {
    /// The player named `name` in database `id`, at a glance.
    pub async fn player_report(&self, id: &str, name: String) -> Result<GameDbPlayerReport> {
        let lane = self.inner.reader(id)?;
        let result = lane.run(move |db| report::player(db, &name)).await;
        self.inner.logged("player report", result)
    }

    /// The edition of game `game`'s event in database `id`, with its standings.
    pub async fn event_report(&self, id: &str, game: u64) -> Result<GameDbEventReport> {
        let lane = self.inner.reader(id)?;
        let result = lane.run(move |db| event::report(db, game)).await;
        self.inner.logged("event report", result)
    }

    /// The names of database `id` that are likely one player's.
    pub async fn name_groups(&self, id: &str) -> Result<Vec<GameDbNameGroup>> {
        let lane = self.inner.reader(id)?;
        let result = lane.run(names::groups).await;
        self.inner.logged("name groups", result)
    }

    pub async fn games(&self, query: GameDbQuery) -> Result<GameDbPage> {
        // A search the caller dropped (a newer one replaced it, typed a letter later) stops
        // replaying games and counting matches for nobody, and frees the file's lane.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let listed = Arc::clone(&self.inner.listed);
        let result = match self.inner.reader(&query.database) {
            Ok(lane) if query.position.is_some() || scan::deep(&query) => {
                let flag = Arc::clone(&stopped);
                lane.run_stoppable(stopped, move |db| {
                    explore::games_at(db, &query, &listed, &flag)
                })
                .await
            }
            Ok(lane) => {
                lane.run_stoppable(stopped, move |db| search::games(db, &query))
                    .await
            }
            Err(error) => Err(error),
        };
        drop(stop);
        self.inner.logged("games", result)
    }

    pub async fn game(&self, id: &str, game: u64) -> Result<String> {
        let result = match self.inner.reader(id) {
            Ok(lane) => lane.run(move |db| search::pgn(db, game)).await,
            Err(error) => Err(error),
        };
        self.inner.logged("game", result)
    }

    /// The opening tree's moves from the position `key` in database `id`.
    #[doc(hidden)]
    pub async fn tree(&self, id: &str, key: u64) -> Result<Vec<tree::TreeMove>> {
        let result = match self.inner.reader(id) {
            Ok(lane) => lane.run(move |db| tree::moves(db, key)).await,
            Err(error) => Err(error),
        };
        self.inner.logged("tree", result)
    }

    /// The position `fen` looked up in the database `options` names, as the explorer shows it.
    pub async fn lookup(&self, fen: String, options: LookupOptions) -> Result<PositionLookup> {
        let Some(id) = options.database.clone() else {
            return Err(CoreError::new("Choose a game database."));
        };
        // A caller that drops the lookup (a newer one replaced it) stops its replay, which would
        // otherwise run on, holding the file's reader, for nobody.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = match self.inner.reader(&id) {
            Ok(lane) => {
                let flag = Arc::clone(&stopped);
                lane.run_stoppable(stopped, move |db| {
                    explore::lookup(db, &id, &fen, &options, crate::time::now_ms(), &flag)
                })
                .await
            }
            Err(error) => Err(error),
        };
        drop(stop);
        let saved = self.inner.logged("lookup", result)?;
        Ok(PositionLookup {
            saved,
            cached: false,
            stale: false,
            message: None,
        })
    }
}
