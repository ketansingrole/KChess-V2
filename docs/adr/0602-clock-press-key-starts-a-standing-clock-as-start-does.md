# 0602. The chess clock's press key starts a standing clock as Start does

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
On the Over the board page's chess clock, Space presses the clock for the side whose turn it is.
When the clock stands (not started, or paused), there is no running side to press for. Pressing
for Player 1 there gave Player 2 the turn whoever's turn it was when the clock was paused.

## Decision
- Space on a standing clock that has not flagged does what Start does (`LocalPage::start_or_pause`,
  `OtbClock::start`): a paused clock resumes the side it stopped, and a fresh one starts.
- Space on a flagged clock does nothing; Start begins a new session.

## Consequences
A change to the clock's keys must keep Space on a standing clock going through `start_or_pause`,
not `press`, or a pause hands the turn to the wrong player.

## Where
- `crates/kchess-page-local/src/clock.rs`: `LocalPage::clock_key`, `LocalPage::start_or_pause`
- `crates/kchess-page-local/src/lib.rs`: `ClockKey`, `CLOCK_KEYS`
- `crates/kchess-domain/src/games/otb_clock.rs`: `OtbClock::start`
