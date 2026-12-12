pub use kchess_domain::trainer::puzzle_session::{Phase, PuzzleSession, Selection, Step};
pub use kchess_domain::training::puzzle::{
    PuzzleColor, PuzzleDifficulty, PuzzleStatus, PuzzleTrainMode,
};
pub(crate) use kchess_games::puzzle::OnBoard;

pub fn local_day() -> String {
    crate::dates::today_iso()
}
