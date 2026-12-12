# 0525. The broadcast page runs one engine: the open board's search first, else short grid estimates one board at a time

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The broadcasts page shows the engine in two places: Stockfish on the board followed, with its
lines, arrows and evaluation bar, and an evaluation bar on each board of the grid. A tournament
round can have many boards at once, and the page has one engine to lend.

## Decision
One engine (`BroadcastEngine::engine`) serves both. While a board is open, it follows that board
and nothing else. With no board open, it estimates the grid's ongoing boards in turn: each board
whose estimate is missing or was made for another position gets one line, and the estimate stops
at `PREVIEW_DEPTH` or after `PREVIEW_TIME` of the engine's search (an `EngineLook`), or on an
engine error, and the next board's starts. Estimates are kept per board with the position they
were made in (`Preview`), forgotten for boards that are gone and when the engine's readiness
changes. None of it runs while engine help is withheld for the player's own Lichess game
(`assistance`).

Every change of the board shown tells the engine (`WatchPage::engine_changed`): leaving the
tournament (`WatchPage::leave_tour`), Back to the round's boards (`WatchPage::all_boards`) and a
swipe out of or back into a board (`WatchPage::step`), as a card does. Without it, a swipe out of
a board left the engine searching the board left, and a swipe back into it showed it with nothing
asked.

## Consequences
Grid estimates are shallow and fill in one board after another, never in parallel, and stop while
a board is open. A change that adds searches must keep the open board's search first and every
estimate bounded, so the grid cannot hold the engine.

## Where
- `crates/kchess-page-watch/src/broadcast_engine.rs`: `BroadcastEngine`, `Preview`,
  `PREVIEW_DEPTH`, `PREVIEW_TIME`, `WatchPage::engine_request`, `WatchPage::engine_changed`,
  `WatchPage::finish_preview`, `WatchPage::engine_update`, `assistance`
- `crates/kchess-page-watch/src/broadcasts/navigate.rs`: `WatchPage::leave_tour`,
  `WatchPage::step`, `WatchPage::all_boards`
