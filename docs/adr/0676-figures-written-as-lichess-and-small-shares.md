# 0676. Time controls name fractions of a minute as Lichess does, and a share under 10% keeps one decimal

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess writes a clock of 30 seconds as "½" in a time control ("½+0"), and players read time
controls in that form on Lichess and in KChess alike; a clock of 90 seconds is "1.5". A
percentage rounded to a whole number hides a small share: 7.5% and 8% read alike, and 0.4%
reads as 0%.

## Decision
- `clock_minutes` writes a quarter, a half and three quarters of a minute as "¼", "½" and "¾",
  whole minutes without a decimal, and any other fraction to at most two decimals ("1.5").
  `time_control` writes "minutes+increment" with it ("5+3", "½+0").
- `format_percent` writes a whole percentage ("42%"), but to one decimal when the share, rounded
  to tenths, is under 10% and not whole ("7.5%").

## Consequences
Every page that shows a clock's minutes or a time control goes through `clock_minutes`, so they
read as on Lichess. A page that needs a fixed number of decimals for a percentage does not use
`format_percent`.

## Where
- `crates/kchess-ui/src/widgets/badges.rs`: `clock_minutes`, `time_control`, `format_percent`
- `crates/kchess-page-tournaments/src/create.rs`
- `crates/kchess-page-tournaments/src/pairings.rs`
- `crates/kchess-page-local/src/draw.rs`
