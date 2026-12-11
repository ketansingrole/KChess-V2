# 0449. A clock is low exactly when its text shows tenths

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A clock's text shows tenths of a second only in its last ten seconds ("0:09.4"), where sub-second
time decides blitz games (`format_clock`).

## Decision
`low_time` reads a clock as low from its text: it starts with "0:0" and holds a decimal point. It
does not parse the time again.

## Consequences
`low_time` relies on `format_clock` showing tenths under ten seconds and only then. A change to
when tenths show changes when a clock reads as low.

## Where
- `crates/kchess-ui/src/widgets/status.rs`: `low_time`
- `crates/kchess-domain/src/training/clock.rs`: `format_clock`
- `crates/kchess-ui-board/src/widgets/players.rs`: the players' clocks
