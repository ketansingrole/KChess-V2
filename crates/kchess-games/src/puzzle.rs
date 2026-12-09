use kchess_contracts::types::Puzzle;
use kchess_domain::training::puzzle::{self, PuzzleState, PuzzleStatus};

pub struct OnBoard {
    pub puzzle: Puzzle,
    pub state: PuzzleState,
}

impl OnBoard {
    pub fn start(puzzle: Puzzle) -> OnBoard {
        let state = puzzle::start_puzzle(&puzzle.fen, puzzle.last_move.as_deref(), puzzle.variant);
        OnBoard { puzzle, state }
    }

    pub fn fen(&self) -> &str {
        &self.state.fen
    }

    pub fn variant(&self) -> kchess_domain::variant::Variant {
        self.state.variant
    }

    pub fn status(&self) -> PuzzleStatus {
        self.state.status
    }

    pub fn playing(&self) -> bool {
        self.status() == PuzzleStatus::Playing
    }

    pub fn solved(&self) -> bool {
        self.status() == PuzzleStatus::Solved
    }

    pub fn index(&self) -> usize {
        self.state.index.max(0.) as usize
    }

    pub fn player_color(&self) -> shakmaty::Color {
        kchess_domain::rules::fen_turn(&self.puzzle.fen)
    }

    pub fn last_move(&self) -> Option<(shakmaty::Square, shakmaty::Square)> {
        squares(self.state.last_move.as_deref()?)
    }

    pub fn last_san(&self) -> String {
        self.state.sans.last().cloned().unwrap_or_default()
    }

    pub fn player_move(&mut self, uci: &str) -> (bool, Option<String>) {
        let played = puzzle::player_move(&self.puzzle.solution, self.state.clone(), uci);
        if played.correct {
            self.state = played.state;
        }
        (played.correct, played.reply)
    }

    pub fn opponent_reply(&mut self, uci: &str) {
        self.state = puzzle::opponent_reply(self.state.clone(), uci);
    }

    pub fn next_squares(&self) -> Option<(shakmaty::Square, shakmaty::Square)> {
        squares(&puzzle::next_solution_squares(
            &self.puzzle.solution,
            &self.state,
        )?)
    }

    pub(crate) fn solution(&self, index: usize) -> Option<String> {
        self.puzzle.solution.get(index).cloned()
    }

    pub fn reveal_next(&mut self) -> Option<Option<String>> {
        if !self.playing() {
            return None;
        }
        let uci = self.solution(self.index())?;
        let (correct, reply) = self.player_move(&uci);
        correct.then_some(reply)
    }

    pub fn player_moves(&self) -> usize {
        self.puzzle.solution.len().div_ceil(2)
    }
}

fn squares(names: &[String]) -> Option<(shakmaty::Square, shakmaty::Square)> {
    Some((names.first()?.parse().ok()?, names.get(1)?.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_domain::variant::Variant;

    const STANDARD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn line(fen: &str, solution: &[&str]) -> Puzzle {
        Puzzle {
            id: "line".into(),
            fen: fen.into(),
            last_move: None,
            solution: solution.iter().map(|uci| uci.to_string()).collect(),
            rating: 1000.,
            themes: Vec::new(),
            plays: None,
            game_id: None,
            variant: Variant::Standard,
        }
    }

    fn puzzle() -> Puzzle {
        line(
            "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
            &["h5f7"],
        )
    }

}
