# 0054. A Chess.com archive game's date is bounded, so one bad header cannot fail a month's sync

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
An archive's `[UTCDate "300000000.01.01"]` (and huge or negative times) overflowed the date arithmetic: a panic in release builds, where overflow checks are on, so one such game failed its whole month's sync on every try.

## Decision
`started_at` goes through `kchess_domain::calendar::days_from_civil`, which bounds years to ±9999, and rejects hours, minutes and seconds out of range; the game then falls back to its `end_time`.

## Consequences
Date and time arithmetic on archive headers must stay checked; a bad header gives no start time, never a panic.

## Where
- `crates/kchess-readers/src/chesscom.rs`: `started_at`
- `crates/kchess-readers/src/chesscom.rs`: `an_impossible_date_or_time_falls_back_instead_of_overflowing`
