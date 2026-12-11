# 0507. A game clock is minutes plus an increment in seconds, each 0 to 180, and times are milliseconds

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A saved session stores each side's `Clock` and the remaining `Times`. A clock of `1e306` minutes
made both times infinite; JSON stores infinity as `null`, so every later move failed to read the
state and the game could only be reset. Negative minutes flagged at once.

## Decision
- `Clock` holds `minutes` and `increment` in seconds; `Clock::fits` accepts each only from 0 to
  180, and `Clock::checked` refuses any other clock with `Refusal::ClockOutOfRange` before a game
  starts with it.
- `Times` holds each side's remaining time in milliseconds. `Clocking` charges the side to move
  from `turn_started` while the game says its clock runs; `Clocking::charged` adds the increment
  in milliseconds.

## Consequences
Every clock a session keeps is finite and serializable. Widening the range must keep times finite
after conversion to milliseconds. The test `a_clock_no_game_can_have_is_refused_at_the_start`
holds the failure.

## Where
- `crates/kchess-domain/src/games.rs`: `Clock`, `Clock::fits`, `Clock::checked`, `Times`, `Clocking`
- `crates/kchess-domain/src/games/local.rs`: test `a_clock_no_game_can_have_is_refused_at_the_start`
