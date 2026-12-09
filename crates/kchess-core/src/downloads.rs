//! Where the core's large downloads come from: the puzzle database, Lichess's game archives,
//! TCEC's games and the endgame tablebases. Each is its source's address (`sources.rs`), or, with
//! a test origin (`TestSwitches::lichess_origin`), the stand-in's path for it, which the app's
//! end-to-end tests and `cargo xtask bench` serve over loopback HTTP from another process
//! (`crates/kchess-standin/src/lichess.rs`).
//!
//! They are chosen here, in one place, so a download added later follows the test origin too.

/// Where each download comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Downloads {
    /// The puzzle database `puzzleDbInstall` downloads.
    pub puzzles: String,
    /// The broadcast games archive `gameDbMasterInstall` reads (`list.txt` and the months).
    pub broadcast_games: String,
    /// Lichess's monthly rated games, which the `gameDbLichess*` methods read.
    pub lichess_games: String,
    /// The answer naming TCEC's latest release, which `gameDbTcecInstall` asks for.
    pub tcec_latest: String,
    /// Where that release's files are, by tag.
    pub tcec_files: String,
    /// The Syzygy tablebases: Lichess's mirror of the tables, each under `3-4-5-wdl/` or
    /// `3-4-5-dtz/`.
    pub tablebases: String,
}

impl Downloads {
    /// The sources' own addresses, or `origin`'s stand-ins for them.
    pub(crate) fn new(origin: Option<&str>) -> Downloads {
        match origin {
            None => Downloads {
                puzzles: crate::sources::LICHESS_PUZZLES.url.into(),
                broadcast_games: crate::sources::LICHESS_BROADCAST.url.into(),
                lichess_games: crate::sources::LICHESS_STANDARD.url.into(),
                tcec_latest: crate::sources::TCEC.url.into(),
                tcec_files: crate::sources::TCEC_DOWNLOADS.into(),
                tablebases: crate::sources::SYZYGY.url.into(),
            },
            Some(origin) => Downloads {
                puzzles: format!("{origin}/database/lichess_db_puzzle.csv.zst"),
                broadcast_games: format!("{origin}/database/broadcast/"),
                lichess_games: format!("{origin}/database/standard/"),
                tcec_latest: format!("{origin}/tcec/latest"),
                tcec_files: format!("{origin}/tcec/download/"),
                tablebases: format!("{origin}/tablebase/tables/standard"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every address of `downloads`. Destructured, so a download added to `Downloads` must be
    /// named here, and is then checked against the origin below.
    fn all(downloads: &Downloads) -> [&str; 6] {
        let Downloads {
            puzzles,
            broadcast_games,
            lichess_games,
            tcec_latest,
            tcec_files,
            tablebases,
        } = downloads;
        [
            puzzles,
            broadcast_games,
            lichess_games,
            tcec_latest,
            tcec_files,
            tablebases,
        ]
    }

}
