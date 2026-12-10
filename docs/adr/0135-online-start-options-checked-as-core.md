# 0135. A game asked for is checked by the core's own validators before it is started

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`startOnline`'s validators reject null fields and numbers that are not whole. The find-a-game
form holds its numbers as floats. Lichess's computer is an opponent in place of a player, and
its games are never rated.

## Decision
The form, or a rematch over it, becomes `Wanted`, which leaves unset options out and keeps the
form's numbers as they are; `typed` runs it through the contract type's validation and a refusal
is shown as a notice, without a call. A computer game sets `ai_level` instead of a target and is
sent unrated.

## Consequences
Every optional field of `Wanted` must skip serialising when unset.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `Wanted`, `typed`, `OnlineState::start`
