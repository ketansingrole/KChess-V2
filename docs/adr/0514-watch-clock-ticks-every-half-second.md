# 0514. The Watch page looks at its clocks every 500 ms and redraws only the clock face that changed

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The app's shared tick (`timer::TICK`) is 100 ms, because a clock's face shows tenths of a second in
its last ten seconds ([0449](0449-low-time-shown-by-tenths.md)). The games played in the app (the
computer, over the board) redraw a clock only when a face's text changed (`Faces::changed`), not
the whole page. On the Watch page a broadcast's tick redraws every board of the round, so ticking
at the shared rate redraws the whole round ten times a second.

## Decision
- The page ticks at its own `TICK`, 500 ms, while it is shown.
- While a broadcast is ticking the tick redraws the page; otherwise, for a live game,
  `WatchPage::redraw_faces_if_ticked` redraws a clock face only when what it shows changed, and
  only that face, and redraws the page only when a clock appears or goes.

## Consequences
Watched clocks move in half-second steps. A change that ticks faster pays for every board of a
round on each tick.

## Where
- `crates/kchess-page-watch/src/page.rs`: `TICK`, `WatchPage::start_ticking`,
  `WatchPage::redraw_faces_if_ticked`
- `crates/kchess-ui-app/src/timer.rs`: `TICK`
- `crates/kchess-ui-board/src/game/surface.rs`: `Faces::changed`
