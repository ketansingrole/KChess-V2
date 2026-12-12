# 0725. The Watch page offers a retry only for a feed that dropped, and gives an open broadcast's toolbar its own row

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A Watch feed can end for different reasons. A feed that dropped may work again; one Lichess
refused, has no game for, or that needs a login will fail the same way; a finished game's feed ends
with the game, so there is nothing to retry. An open broadcast adds a toolbar to the page's header
(a back button, the round chooser, round alerts and a menu): beside the tabs it had too little
room, and its menu was drawn under them.

## Decision
Try again is shown only when the feed dropped: a failure other than refused, not found or login, or
an ended feed whose game has not finished. It sits beside the error, as on every card that failed
to load. TV with neither channels nor a game shows its failure alone in place of the page's body
(`tv_unreachable`). An open broadcast's toolbar takes a row of its own under the tabs.

## Consequences
A new failure kind must be added to the kinds that offer no retry if retrying cannot change it. The
toolbar must stay out of the tabs' row.

## Where
- `crates/kchess-page-watch/src/draw.rs`: `WatchPage::notices`, `WatchPage::render`,
  `WatchPage::tv_unreachable`, `WatchPage::tv_error`
- `crates/kchess-page-watch/src/broadcasts/draw.rs`: `WatchPage::broadcasts_toolbar`
