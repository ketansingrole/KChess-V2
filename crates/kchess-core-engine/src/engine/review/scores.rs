//! Scores known without a search: the end of a game and the endgame tablebases.

use std::sync::Arc;

use kchess_domain::records::review::Score;

use super::{Job, ReviewEval, Shared};
use crate::host::Level;

/// Whether the evaluation carries a score.
pub(super) fn has_score(score: Option<&ReviewEval>) -> bool {
    score.is_some_and(|score| score.cp.is_some() || score.mate.is_some())
}

/// The positions of `job` the endgame tablebases decide, judged by them: a win 1000 and a loss
/// -1000 from White's side, a draw 0, with the tables' best move. None for each other position,
/// and for all of them in a variant or without the tables. A probe that fails leaves its position
/// to the engine.
pub(super) async fn tablebase_evals(s: &Shared, job: &Job) -> Vec<Option<ReviewEval>> {
    let Some(tablebases) = s
        .tablebases
        .get()
        .cloned()
        .filter(|_| job.variant.is_none())
    else {
        return Vec::new();
    };
    let positions: Vec<(String, &'static str)> = job
        .positions
        .iter()
        .map(|position| (position.fen.clone(), position.turn))
        .collect();
    let host = Arc::clone(&s.ctx.host);
    tokio::task::spawn_blocking(move || {
        let tables = tablebases.tables()?;
        let pieces = |fen: &str| {
            fen.split(' ')
                .next()
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_alphabetic)
                .count()
        };
        Some(
            positions
                .iter()
                .map(|(fen, turn)| {
                    if pieces(fen) > crate::tablebase::PIECES as usize {
                        return None;
                    }
                    let (outcome, best) = match crate::tablebase::verdict(&tables, fen) {
                        Ok(verdict) => verdict?,
                        Err(cause) => {
                            host.log(
                                Level::Warn,
                                "review",
                                &format!("A tablebase probe failed: {cause}"),
                            );
                            return None;
                        }
                    };
                    let white = if *turn == "white" { outcome } else { -outcome };
                    Some(ReviewEval {
                        cp: Some(f64::from(white.signum()) * 1000.0),
                        pv: best.clone().map(|best| vec![best]),
                        best,
                        tablebase: true,
                        ..ReviewEval::default()
                    })
                })
                .collect(),
        )
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// The score of a finished game's last position.
pub(super) fn end_eval(end: &str, turn: &str) -> ReviewEval {
    let (cp, mate) = match kchess_domain::records::review::end_eval(end, turn) {
        Score::Cp(cp) => (Some(cp), None),
        Score::Mate(mate) => (None, Some(mate)),
    };
    ReviewEval {
        cp,
        mate,
        ..ReviewEval::default()
    }
}

/// The score of position `index` known without a search: the game's end, or the tablebases'
/// verdict (`judged`).
pub(super) fn settled(
    job: &Job,
    judged: &[Option<ReviewEval>],
    index: usize,
) -> Option<ReviewEval> {
    let position = &job.positions[index];
    match position.end {
        Some(end) => Some(end_eval(end, position.turn)),
        None => judged.get(index).cloned().flatten(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_score_is_centipawns_or_mate() {
        let cp = ReviewEval {
            cp: Some(0.0),
            ..ReviewEval::default()
        };
        let mate = ReviewEval {
            mate: Some(2.0),
            ..ReviewEval::default()
        };
        assert!(has_score(Some(&cp)) && has_score(Some(&mate)));
        assert!(!has_score(Some(&ReviewEval::default())));
        assert!(!has_score(None));
    }

    /// A game's end needs no engine: a draw is level, a mate is mate.
    #[test]
    fn the_end_of_a_game_is_scored_without_the_engine() {
        assert_eq!(end_eval("stalemate", "white").cp, Some(0.0));
        assert_eq!(end_eval("stalemate", "white").mate, None);
        assert_eq!(end_eval("checkmate", "black").mate, Some(0.0));
        assert_eq!(end_eval("checkmate", "black").cp, None);
    }
}
