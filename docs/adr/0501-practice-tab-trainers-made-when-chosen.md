# 0501. Practice makes a tab's trainer when the tab is chosen, and the page holds the keys

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Practice page shows one trainer at a time, chosen by a view preference (`PracticeTab`) that
can change from the page's pills, from Quick Pick or from another window. Drawing reads the
page (`PracticePage::body` takes `&self`), so it cannot make a trainer. GPUI starts an observer
only once the update that registers it ends, so a tab stored in that update (a link that opens
the page on a tab) is not seen by the page's own preference observer.

Your mistakes has an overview and the drills of one tactic. Opening the tab again should start
at the overview, but a link that practises one tactic must land on that tactic.

Some trainers answer keys themselves (Coordinates, Square colours, Visualise); others hold a
move box of their own, which keeps its own focus; and the lesson, endgame and mistake boards
use keys that the page hands on (Return or Space to go on, F to flip, arrows to step).

## Decision
- `PracticePage::make_tab_view` makes the stored tab's trainer the first time the tab is chosen
  and keeps it: as the page is made, in the observer of the preferences, and once more after the
  update that makes the page (`kchess_ui::with_window`), so a tab chosen in that update is made
  before it is drawn.
- `PracticePage::follow_tab` remembers the tab last shown (`shown_tab`); a change to Your
  mistakes calls `Mistakes::shown`, which returns it to its overview. `practise_tactic` sets
  `shown_tab` to Your mistakes before storing the tab, so `follow_tab` does not replace the
  tactic with the overview. `PageView::shown` clears `shown_tab`, so the tab opened again from
  the sidebar starts afresh.
- The page tracks one focus handle and routes keys to the trainer on screen (`PracticePage::key`).
  A press focuses the page only on Coordinates, Square colours and Visualise; on Lessons,
  Endgames and Your mistakes the board gives the keys back to the page (`TakesKeys::takes_keys`);
  other trainers keep their own move box's focus.

## Consequences
A new tab needs an arm in `make_tab_view`, `body` and, if it answers keys, `key` and the
mouse-down list. Dropping the after-update `make_tab_view` leaves a page opened on a tab by a
link blank until the preference changes again. Setting `shown_tab` after storing the tab in
`practise_tactic`, or not at all, opens a tactic link at the overview. Focusing the page on
every press would take the focus from a trainer's move box.

## Where
- `crates/kchess-page-practice/src/lib.rs`: `PracticePage::new`, `PracticePage::make_tab_view`, `PracticePage::body`, `PracticePage::follow_tab`, `PracticePage::practise_tactic`, `PracticePage::key`, `PracticePage` `render`, `PracticePage` `PageView::shown`
