# 0660. The computer player's random draw falls back to the clock when the system has no randomness

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The computer player draws a uniform number in [0, 1) to pick a human-like move and to decide on a
random move (`Search`, through its `RandomSource`). The draw reads eight bytes from `getrandom`,
which can fail when the system gives no randomness.

## Decision
`random_unit` uses the nanoseconds since the epoch as its bits when `getrandom::fill` fails, as a
Game history id does (ADR 0015): the clock still varies between calls. It keeps the top 53 bits as
the fraction.

## Consequences
The computer never fails to move for lack of randomness. Draws made from the clock are not
random, only varied between calls; nothing may rely on them as unpredictable. Tests that need a
fixed draw give `Search::with_random` their own source.

## Where
- `crates/kchess-core-engine/src/engine/mod.rs`: `random_unit`
- `crates/kchess-core-engine/src/engine/search.rs`: `Search::new`, `Search::with_random`
