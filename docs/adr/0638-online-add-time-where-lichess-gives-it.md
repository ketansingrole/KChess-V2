# 0638. A live game offers "+15 seconds" only where Lichess gives time

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess adds time only to a running clock: a correspondence game has none to add to. It adds no
time to its computer opponent, and an arena keeps its own clocks, so time cannot be given there
either. A button Lichess would refuse is noise.

## Decision
`playing_actions` offers `LiveAction::AddTime` only when the game is not correspondence, the
opponent is a player (`opponent_id` is set), the game has a clock, and it is not part of a
tournament. Quick Pick and the row under the moves both read `live_actions`, so neither offers it
elsewhere.

## Consequences
Should Lichess start accepting time in another kind of game, this condition is the one place to
widen.

## Where
- `crates/kchess-page-online/src/game/actions.rs`: `playing_actions`, `live_row`
