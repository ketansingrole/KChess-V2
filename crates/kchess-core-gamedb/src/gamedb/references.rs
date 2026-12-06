//! The board's and the repertoire's checks across databases: every database but Your games as
//! references, Your games for your own play, and a player's games.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::{
    GameDbService, StopOnDrop, endgames, insights, novelty, open_references, open_stoppable,
    opening, own, repertoire,
};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{GameDbNovelty, GameDbOpeningReport};

impl GameDbService {
    /// Every database but Your games, which follows the games you play: the games the board's
    /// lookups compare with.
    fn reference_files(&self) -> Vec<(String, PathBuf)> {
        self.inner
            .ids()
            .into_iter()
            .filter(|id| id != own::OWN_ID)
            .map(|id| {
                let file = self.inner.file(&id);
                (id, file)
            })
            .collect()
    }

    /// The position `fen` through every database but Your games.
    pub async fn opening_report(&self, fen: String) -> Result<GameDbOpeningReport> {
        let files = self.reference_files();
        // Dropped by its caller (the dialog closed), the walk stops at its next lookup.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            opening::report(&open_references(files, &stopped), &fen, &stopped)
        })
        .await
        .map_err(|_| CoreError::new("Game database stopped. Retry the operation."))
        .and_then(|result| result);
        drop(stop);
        self.inner.logged("opening report", result)
    }

    /// The line's first move no game of the databases played (Your games aside, which follows
    /// the games you play).
    pub async fn novelty(&self, line: novelty::Line) -> Result<GameDbNovelty> {
        let files = self.reference_files();
        // Dropped by its caller (the board moved on), the walk stops at its next lookup.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            novelty::find(&open_references(files, &stopped), &line, &stopped)
        })
        .await
        .map_err(|_| CoreError::new("The databases could not be read. Try again."))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("novelty", result)
    }

    /// Each of a repertoire's positions through every database but Your games, which follows
    /// the games you play.
    pub async fn repertoire(
        &self,
        steps: Vec<kchess_contracts::types::RepertoireStep>,
    ) -> Result<Vec<kchess_contracts::types::GameDbRepertoireCheck>> {
        let files = self.reference_files();
        // Dropped by its caller (the dialog closed), the check stops at its next position.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            repertoire::check(&open_references(files, &stopped), &steps, &stopped)
        })
        .await
        .map_err(|_| CoreError::new("The databases could not be read. Try again."))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("repertoire check", result)
    }

    /// A repertoire's positions through your games in Your games where one of `names` had
    /// `color`: none without Your games.
    pub async fn repertoire_games(
        &self,
        steps: Vec<kchess_contracts::types::RepertoireStep>,
        color: shakmaty::Color,
        names: Vec<String>,
    ) -> Result<kchess_contracts::types::GameDbRepertoireGames> {
        if !self.inner.ids().iter().any(|id| id == own::OWN_ID) {
            return Ok(Default::default());
        }
        let file = self.inner.file(own::OWN_ID);
        // Dropped by its caller (the dialog closed), the check stops at its next game.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let db = open_stoppable(&file, &stopped)?;
            repertoire::your_games(&db, &steps, color, &names, &stopped)
        })
        .await
        .map_err(|_| CoreError::new("Your games could not be read. Try again."))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("repertoire check of your games", result)
    }

    /// A repertoire of `color`'s through the games of player's database `database`, where its
    /// player had the other side.
    pub async fn repertoire_player(
        &self,
        steps: Vec<kchess_contracts::types::RepertoireStep>,
        color: shakmaty::Color,
        database: String,
    ) -> Result<kchess_contracts::types::GameDbRepertoireGames> {
        let Some(info) = self.inner.info(&database).await? else {
            return Err(CoreError::new("That database is gone."));
        };
        let Some(player) = info.player else {
            return Err(CoreError::new("Choose a player's games."));
        };
        let file = self.inner.file(&database);
        // Dropped by its caller (the dialog closed), the check stops at its next game.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let db = open_stoppable(&file, &stopped)?;
            repertoire::player_games(&db, &steps, color, &player.username, &stopped)
        })
        .await
        .map_err(|_| CoreError::new("The player's games could not be read. Try again."))
        .and_then(|found| found);
        drop(stop);
        self.inner
            .logged("repertoire check of a player's games", result)
    }

    /// Insights over the games of player's database `database`, as an account's, of the games
    /// `filters` keep; endgames are decided with `tablebases` when they are on this computer.
    pub async fn insights(
        &self,
        database: String,
        filters: kchess_contracts::types::InsightsFilters,
        tablebases: crate::tablebase::Tablebases,
    ) -> Result<kchess_contracts::types::InsightsReport> {
        let Some(info) = self.inner.info(&database).await? else {
            return Err(CoreError::new("That database is gone."));
        };
        let Some(player) = info.player else {
            return Err(CoreError::new("Choose a player's games."));
        };
        let file = self.inner.file(&database);
        let host = Arc::clone(&self.inner.host);
        let now = crate::time::now_ms() as f64;
        // Dropped by its caller (the page moved on), the report stops at its next game.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            // Opening the tables reads their folder: off the async threads.
            let tables = tablebases.tables();
            let db = open_stoppable(&file, &stopped)?;
            insights::insights(
                &*host,
                &db,
                &filters.of(&player.username),
                player.rated,
                now,
                tables.as_deref(),
                &stopped,
            )
        })
        .await
        .map_err(|_| CoreError::new("The player's games could not be read. Try again."))
        .and_then(|report| report);
        drop(stop);
        self.inner.logged("player insights", result)
    }

    /// The endgames of Your games, whose player is any of `names`, where a move gave away a win
    /// or a draw in `tablebases`; none without the tables or Your games.
    pub async fn your_endgames(
        &self,
        names: Vec<String>,
        tablebases: crate::tablebase::Tablebases,
    ) -> Result<kchess_contracts::types::YourEndgames> {
        use kchess_contracts::types::YourEndgames;
        let own = self.inner.ids().iter().any(|id| id == own::OWN_ID);
        let file = self.inner.file(own::OWN_ID);
        // Dropped by its caller, the search stops at its next game.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            // Opening the tables reads their folder: off the async threads.
            let Some(tables) = tablebases.tables() else {
                return Ok(YourEndgames::default());
            };
            if !own {
                return Ok(YourEndgames {
                    tables: true,
                    ..YourEndgames::default()
                });
            }
            let db = open_stoppable(&file, &stopped)?;
            let (games, endgames) = endgames::your_endgames(&db, &names, &tables, &stopped)?;
            Ok(YourEndgames {
                tables: true,
                games,
                endgames,
            })
        })
        .await
        .map_err(|_| CoreError::new("Your games could not be read. Try again."))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("your endgames", result)
    }

    /// A repertoire of `color` made from `database`'s games where its player had it: Your
    /// games, whose player is any of `names`, or a player's from Player's games.
    pub async fn repertoire_build(
        &self,
        color: shakmaty::Color,
        database: String,
        names: Vec<String>,
    ) -> Result<kchess_contracts::types::GameDbRepertoireBuilt> {
        let Some(info) = self.inner.info(&database).await? else {
            return Err(CoreError::new("That database is gone."));
        };
        let names = match info.player {
            Some(player) => vec![player.username],
            None if database == own::OWN_ID => names,
            None => return Err(CoreError::new("Choose Your games or a player's games.")),
        };
        let file = self.inner.file(&database);
        // Dropped by its caller, the build stops at its next game.
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let db = open_stoppable(&file, &stopped)?;
            let (games, tree) = repertoire::build(&db, color, &names, &stopped)?;
            let moves = tree_moves(&tree);
            let pgn = tree.to_pgn().map_err(CoreError::new)?;
            Ok(kchess_contracts::types::GameDbRepertoireBuilt { games, moves, pgn })
        })
        .await
        .map_err(|_| CoreError::new("The games could not be read. Try again."))
        .and_then(|built| built);
        drop(stop);
        self.inner.logged("repertoire from games", result)
    }
}

/// The moves of `tree`, every line's.
fn tree_moves(tree: &kchess_domain::tree::TreeNode) -> u64 {
    let mut count = 0;
    let mut open = vec![tree];
    while let Some(node) = open.pop() {
        count += node.children.len() as u64;
        open.extend(node.children.iter());
    }
    count
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, imported, service, source};
    use super::*;
    use crate::test_host::TestHost;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    /// The opening report reads every database but Your games, which follows the games you
    /// play: a copy of a database's games as Your games adds nothing to it.
    #[tokio::test]
    async fn the_opening_report_leaves_out_your_games() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let first = imported(&games, source(files.path(), "a.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let one = games.opening_report(START.into()).await.unwrap();
        assert_eq!((one.white, one.draws, one.black), (1, 1, 1));
        let dir = profile.path().join("databases");
        std::fs::copy(
            dir.join(format!("{first}.kdb")),
            dir.join(format!("{}.kdb", own::OWN_ID)),
        )
        .unwrap();
        let with_own = games.opening_report(START.into()).await.unwrap();
        assert_eq!((with_own.white, with_own.draws, with_own.black), (1, 1, 1));
        imported(&games, source(files.path(), "b.pgn", GAMES.as_bytes())).await;
        let two = games.opening_report(START.into()).await.unwrap();
        assert_eq!((two.white, two.draws, two.black), (2, 2, 2));
    }

    /// Without Your games, or without the tables, the checks of your own games find nothing
    /// and fail nothing; a repertoire is built only from Your games or a player's games.
    #[tokio::test]
    async fn the_checks_of_your_games_need_your_games() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let names = vec!["Smith".to_string()];
        let found = games
            .repertoire_games(Vec::new(), shakmaty::Color::White, names.clone())
            .await
            .unwrap();
        assert_eq!(found, Default::default());
        let tablebases = crate::tablebase::Tablebases::new(
            TestHost::quiet(),
            Arc::new(crate::usage::Unmetered),
            files.path().join("no tables"),
            String::new(),
            Vec::new(),
        );
        let endgames = games
            .your_endgames(names.clone(), tablebases)
            .await
            .unwrap();
        assert_eq!(endgames, Default::default());
        let built = games
            .repertoire_build(shakmaty::Color::White, id, names.clone())
            .await
            .unwrap_err();
        assert_eq!(built.message, "Choose Your games or a player's games.");
        let gone = games
            .repertoire_build(shakmaty::Color::White, "gone-000000".into(), names)
            .await
            .unwrap_err();
        assert_eq!(gone.message, "That database is not on this computer.");
    }
}
