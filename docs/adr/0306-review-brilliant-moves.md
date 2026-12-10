# 0306. A brilliant move is a deep, sound, accepted piece sacrifice in standard rules, shown only

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Display classifications (brilliant, best, excellent, good) add to a review's labels. They must not
change Lichess's judgments, the counts of inaccuracies, mistakes and blunders, or what practice
drills. A loose test for brilliancy marks ordinary exchanges of defended pieces, and material does
not measure a sacrifice in the variants (drops in Crazyhouse, explosions in Atomic).

## Decision
`classifications` keeps every judgment as it is and only labels the moves without one. A brilliant
is deliberately conservative: a best move with a choice of moves (not forced), not a pawn or king
move, from a search at least 18 deep before and after it, keeping at least equality without an
already won position, whose engine line both takes the moved piece on its square and plays the
mover's next move, leaving the mover at least two points of material down. It is given only in
variants played by standard rules.

## Consequences
Brilliants are rare and missed in some real sacrifices; widening the test must keep the trade
cases in the tests unlabelled. Nothing outside the display reads a classification.

## Where
- `crates/kchess-domain/src/review.rs`: `classifications`, `sound_sacrifice`
