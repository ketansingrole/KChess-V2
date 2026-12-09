//! A repertoire's move against the games of the databases: whether games played it, how often,
//! and whether it scored as well as the move most played instead.

/// A move's games and how they ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Counts {
    pub games: u64,
    pub white: u64,
    pub draws: u64,
    pub black: u64,
}

impl Counts {
    /// The share of the points won by the side that played the move, in its games with a result;
    /// `None` without one.
    pub fn score(&self, white_played: bool) -> Option<f64> {
        let decided = self.white + self.draws + self.black;
        let won = if white_played { self.white } else { self.black };
        (decided > 0).then(|| (won as f64 + self.draws as f64 / 2.) / decided as f64)
    }
}

/// What the games say of a repertoire's move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Played often enough, and scoring about as well as the main alternative; or too few games
    /// reached the position to say otherwise.
    Played,
    /// No game that reached the position played it.
    Unplayed,
    /// Played in under `RARE` of the games.
    Rare,
    /// It scored at least `WEAKER` below the most played other move.
    Weaker,
}

/// The fewest games a position needs before a move of it is judged.
pub const ENOUGH: u64 = 20;
/// The share of a position's games under which a move is rare.
pub(crate) const RARE: f64 = 0.05;
/// The fewest games a move needs for its score to count.
pub(crate) const SCORED: u64 = 10;
/// How far below the main alternative's score a move's must be to be weaker.
pub(crate) const WEAKER: f64 = 0.08;

/// The verdict on a move with `yours` of a position's `total` games, played by White when
/// `white`, beside `main`, the most played of the others.
pub fn verdict(yours: Counts, main: Option<Counts>, total: u64, white: bool) -> Verdict {
    if total < ENOUGH {
        return Verdict::Played;
    }
    if yours.games == 0 {
        return Verdict::Unplayed;
    }
    if (yours.games as f64) < RARE * total as f64 {
        return Verdict::Rare;
    }
    let weaker = main
        .filter(|main| main.games >= SCORED && yours.games >= SCORED)
        .and_then(|main| Some((yours.score(white)?, main.score(white)?)))
        .is_some_and(|(mine, theirs)| mine + WEAKER <= theirs);
    if weaker {
        Verdict::Weaker
    } else {
        Verdict::Played
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(games: u64, white: u64, draws: u64) -> Counts {
        Counts {
            games,
            white,
            draws,
            black: games - white - draws,
        }
    }

}
