# 0307. A review's analysis skips the game-end check when every position has a score

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The analysis needs each position's side to move, and the end of the game (checkmate, a variant's
win) only to score a position the review left unscored. Finding the end generates every legal move
at every ply, the costliest part of replaying a game.

## Decision
`analyse_moves` replays the game for sides to move only, and asks `replay_turns_in` for the end
only when the review does not score every position.

## Consequences
A new use of a position's end in the analysis must ask for it whatever the scores, or it reads
None when every position is scored.

## Where
- `crates/kchess-domain/src/review.rs`: `analyse_moves`, `Review::scores_every_position`
- `crates/kchess-domain/src/replay.rs`: `replay_turns_in`
