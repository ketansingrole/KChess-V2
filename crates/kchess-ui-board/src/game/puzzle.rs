//! Puzzle training: the session is the rules' (`kchess_domain::trainer::puzzle_session`), which
//! hand the page the host call each step asks for (a puzzle to fetch, a result to send) and the
//! attempt to log. A single puzzle on the board is `OnBoard`, moved on by the rules too.

pub use kchess_domain::trainer::puzzle_session::{Phase, PuzzleSession, Selection, Step};
pub use kchess_domain::training::puzzle::{
    PuzzleColor, PuzzleDifficulty, PuzzleStatus, PuzzleTrainMode,
};
pub(crate) use kchess_games::puzzle::OnBoard;

/// The local calendar day, `YYYY-MM-DD`, which the day streak counts.
pub fn local_day() -> String {
    crate::dates::today("%Y-%m-%d")
}

#[cfg(test)]
mod tests {
    use super::*;

}
