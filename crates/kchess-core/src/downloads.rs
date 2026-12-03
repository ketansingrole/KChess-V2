//! Where the core's large downloads come from: the puzzle database, Lichess's game archives,
//! TCEC's games and the endgame tablebases. Each is its source's address (`sources.rs`), or, with
//! a test origin (`TestSwitches::lichess_origin`), the stand-in's path for it, which the app's
//! end-to-end tests and xtask's stand-in Lichess serve over loopback HTTP from another process
//! (`apps/gpui/src/e2e/fake_lichess.rs`, `tooling/xtask/src/fake_lichess.rs`).
//!
//! They are chosen here, in one place, so a download added later follows the test origin too.

/// Where each download comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloads {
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
    pub fn new(origin: Option<&str>) -> Downloads {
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

    /// Without a test origin each download is its source's; with one, every download is the
    /// stand-in's, so no test reaches a real server for one of them.
    #[test]
    fn every_download_follows_the_test_origin() {
        let real = Downloads::new(None);
        assert_eq!(real.puzzles, crate::sources::LICHESS_PUZZLES.url);
        assert_eq!(real.broadcast_games, crate::sources::LICHESS_BROADCAST.url);
        assert_eq!(real.lichess_games, crate::sources::LICHESS_STANDARD.url);
        assert_eq!(real.tcec_latest, crate::sources::TCEC.url);
        assert_eq!(real.tcec_files, crate::sources::TCEC_DOWNLOADS);
        assert_eq!(real.tablebases, crate::sources::SYZYGY.url);

        let origin = "http://127.0.0.1:9";
        let stand_in = Downloads::new(Some(origin));
        for address in all(&stand_in) {
            assert!(address.starts_with(&format!("{origin}/")), "{address}");
        }
        assert_eq!(
            stand_in.puzzles,
            "http://127.0.0.1:9/database/lichess_db_puzzle.csv.zst"
        );
        assert_eq!(stand_in.tcec_files, "http://127.0.0.1:9/tcec/download/");
    }
}
