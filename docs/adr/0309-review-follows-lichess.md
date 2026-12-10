# 0309. A review judges moves by Lichess's curve, and reads Lichess's own analysis where it exists

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Reviews made in KChess and reviews synced from Lichess sit side by side, so they must label and
score moves the same way Lichess does. Facts about Lichess the code cannot show on its own:

- Lichess scores the standard start position as +0.15 when it works out accuracy.
- A Lichess game export carries the analysis as a `[%eval …]` comment after each move only when
  asked for evals, and carries no move labels.
- Tablebase verdicts are as sure as a mate, but carry no distance to it.

## Decision
- Labels and accuracy follow Lichess's winning-chances curve and thresholds; in a Lichess review,
  Lichess's own labels and accuracy figures are kept and the computed ones fill only what is
  missing.
- A tablebase win or loss counts as sure as a mate: a mate that turns into a tablebase win is not
  a lost mate, and a mate that follows a tablebase loss was already there.
- A PGN's evals become a review of Lichess's at depth 0, as a synced game's is, labelled by
  `analyse` from the scores; its standard start is scored +0.15.

## Consequences
Changing a threshold or the curve changes every stored review's labels and figures, KChess's and
Lichess's alike, and parts them from what Lichess shows for the same game.

## Where
- `crates/kchess-domain/src/review.rs`: `judge`, `win_chances`, `move_accuracy`, `analyse_moves`, `pgn_review`
