# 0435. An opening drill expects the most played move and answers with the popular replies

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Beyond an opening's named line, a drill continues from the opening explorer's moves for the
position. The player should learn the main move; the opponent should vary, but not into moves
almost nobody plays.

## Decision
`opening_replies` orders the explorer's moves by games played, with a stable sort so equally played
moves keep the explorer's order. On the player's turn it expects only the most played move. On the
opponent's turn it picks replies in that order: at most `REPLIES_MAX` (three), stopping once they
cover `REPLIES_COVER` (80%) of the games or at the first reply played in less than
`REPLY_SHARE_MIN` (one game in twenty); the most played reply is always picked.

## Consequences
An unstable sort would make the drill's choice between equally played moves vary between runs.
The thresholds are tested through `crates/kchess-domain/tests/corpus/training.rs`.

## Where
- `crates/kchess-domain/src/training/openings.rs`: `opening_replies`, `ExplorerMove`, `REPLIES_MAX`, `REPLIES_COVER`, `REPLY_SHARE_MIN`
