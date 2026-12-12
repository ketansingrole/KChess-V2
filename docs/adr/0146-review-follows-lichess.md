# 0146. A review judges moves by Lichess's curve, and reads Lichess's own analysis where it exists

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Reviews made in KChess and reviews synced from Lichess sit side by side, so they must label and
score moves the same way Lichess does. Facts about Lichess the code cannot show on its own:

- Lichess scores the standard start position as +0.15 when it works out accuracy.
- A Lichess game export carries the analysis as a `[%eval …]` comment after each move only when
  asked for evals, and carries no move labels.
- Tablebase verdicts are as sure as a mate, but carry no distance to it.
- In Lichess's analysis of a game, entry i scores the position after move i+1, and its `best`
  (with `variation`) is what should have been played instead of move i+1; only numbers are
  scores, and a mate outranks an eval.
- Lichess's analysis has no entry for the mating move, since the final position speaks for itself,
  so the position after a mate's last move has no score (`None`).

## Decision
- Labels and accuracy follow Lichess's winning-chances curve and thresholds; in a Lichess review,
  Lichess's own labels and accuracy figures are kept and the computed ones fill only what is
  missing.
- A tablebase win or loss counts as sure as a mate: a mate that turns into a tablebase win is not
  a lost mate, and a mate that follows a tablebase loss was already there.
- A PGN's evals become a review of Lichess's at depth 0, as a synced game's is, labelled by
  `analyse` from the scores; its standard start is scored +0.15.
- `review_from_lichess` keeps entry i's score on the position after move i+1 and its best move and
  line on the position before it, and scores the standard start (`INITIAL_FEN`) +0.15.
- A review saved under a key that already holds a better one keeps the stored one (its game is
  still linked): a finished review beats one in progress, and of two equally finished, a Lichess
  review beats a local one (`rank`).

## Consequences
Changing a threshold or the curve changes every stored review's labels and figures, KChess's and
Lichess's alike, and parts them from what Lichess shows for the same game.

## Where
- `crates/kchess-domain/src/review.rs`: `judge`, `win_chances`, `move_accuracy`, `analyse_moves`, `pgn_review`
- `crates/kchess-core-lichess/src/lichess/reviews.rs`: `review_from_lichess`, `INITIAL_FEN`
- `crates/kchess-core-store/src/store/reviews.rs`: `write_review`, `rank`
- `crates/kchess-core-engine/src/engine/review/store.rs`: `ReviewStore::write_review_if`
- `crates/kchess-core-lichess/tests/lichess/lichess_reviews.rs`:
  `maps_scores_the_better_move_and_the_labels_onto_the_positions`
