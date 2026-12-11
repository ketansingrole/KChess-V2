# 0229. An open tournament is read again every 15 seconds while it runs, every minute before it starts, and only while Tournaments is shown

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A running tournament's standings and games move quickly. An event that has not started only
needs to notice that it has; a finished one does not change. A refresh timer ticks every
`REFRESH_EVERY`, but the time since the last read counts from its answer, which comes a little
after the tick that asked, so a strict comparison would refresh a running event only on every
other tick. Between reads the top game's side to move keeps losing time on its clock. A running
team battle's teams move with its standings.

## Decision
- `refresh_due` reads a running event again after `REFRESH_EVERY` (15 s), one not started after
  `WAITING_REFRESH_EVERY` (60 s), and a finished one never, with two seconds of slack (`SLACK`)
  so a running event is read on every tick.
- `TournamentsPage::refresh_due` asks only while the page is visible: `PageView::hidden` stops it
  and `PageView::shown` reads a due event at once.
- `Open::received` keeps when the detail arrived; the top game's clocks are as they were then,
  and `TournamentsPage::tick_clock` redraws the page every `CLOCK_TICK` (250 ms) while that game
  runs, counting down from `received`.
- `TournamentsPage::load_event` reads a team battle's teams again with every read while it runs,
  and once after it is over.

## Consequences
A page hidden behind another one makes no tournament reads. Shortening the intervals multiplies
the Lichess requests of every open window; the clock tick only redraws and reads nothing.

## Where
- `crates/kchess-page-tournaments/src/lib.rs`: `REFRESH_EVERY`, `WAITING_REFRESH_EVERY`, `CLOCK_TICK`, `refresh_due`, `Open`, `TournamentsPage::tick_clock`, `TournamentsPage::refresh_due`, `TournamentsPage::hidden`, `TournamentsPage::shown`, `TournamentsPage::load_event`
- `crates/kchess-page-tournaments/src/event.rs`: `featured_running`
