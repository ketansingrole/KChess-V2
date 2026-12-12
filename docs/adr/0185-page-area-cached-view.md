# 0185. The page is drawn as a cached view, told of the shared models it reads

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The shell redraws often on its own: the sidebar, the command palette, the top bar's state, a
swipe. Drawing the page again each time would cost every page's whole layout. GPUI redraws a
cached view only when it or a view inside it notifies, so a page that only reads an entity while
rendering (an update, an account, the network, the library, the puzzle database, voice) or reads
settings without observing them (the board's theme and pieces) would keep its old frame.

## Decision
- The page fills its slot as a cached view (`page_style`): a redraw of the shell alone reuses the
  page's last frame.
- When a model the shell and the pages read changes, the shell notifies itself and the page's view
  (`Workspace::shared_changed`).
- A change to the settings refreshes the window (`window.refresh()` in `Workspace::follow_window`),
  which redraws cached views too.
- The page area's probe (`kchess_ui_nav::play_layout::page_area_probe`) is drawn every frame,
  outside the cached page, so a page opens laid out for the area it opens in.
- The drop zone is always drawn over the page, invisible and taking no clicks or scrolls, and is
  shown by `drag_over` while a file from outside the app is over it, so the drop has somewhere to
  land before it is let go. The page area underneath opens the file (`links::open_dropped`).
- The Over the board page draws its side panel and each clock face as cached views of their own
  (`Part`): a clock tick notifies only a face whose text changed (`LocalPage::tick`, `Faces`), not
  the page. The page observes `PlayedHandle` itself, so a failed save is said on the page
  (`SessionSaver::problems`) until one succeeds.

The analysis board draws its side panel as a cached view of its own, as the Over the board page
does.
- Beside the board the Over the board page's side panel is its cached `Part`
  (`LocalPage::board_panel`); stacked under the board it is drawn afresh with the page. The page's
  render stores which clock faces run (`LocalPage::faces_active`) for the faces to read when a
  tick redraws only them. The face that runs is the live side to move's, whichever earlier move is
  being looked at: the faces show the time left now.

The Watch page draws the live game's panel, the channels or players beside it, and White's and
Black's clock faces as cached views of their own (`Part`): a sliding move redraws the page around
the board alone, and a tick redraws only a face whose text changed
(`WatchPage::redraw_faces_if_ticked`), the page only when a clock comes or goes.

## Consequences
A new shared model a page reads while rendering is observed in `Workspace::follow_shared` and goes
through `shared_changed`, or the page shows it stale. A new setting a view reads without observing
it is redrawn by the window's refresh. While a screen reader is connected, the cache is bypassed
(ADR 0076). A page that draws something of a model it observes notifies itself in the observer
even when its own state did not change: the Database page draws the databases' import progress, so
its observer of `GameDbHandle` calls `cx.notify()` after syncing the picker.

## Where
- `apps/gpui/src/shell.rs`: `page_style`, `Workspace::shared_changed`, `Workspace::follow_shared`, `Workspace::follow_window`, `drop_zone`
- `crates/kchess-ui-nav/src/play_layout.rs`: `page_area_probe`
- `apps/gpui/src/links.rs`: `open_dropped`
- `crates/kchess-page-local/src/lib.rs`: `LocalPage::panel`, `LocalPage::faces`, `LocalPage::tick`, `LocalPage::new`
- `crates/kchess-page-analysis/src/lib.rs`: `AnalysisPage::panel`, `AnalysisPage::new`
- `crates/kchess-page-analysis/src/view.rs`: `AnalysisPage::render_panel`
- `crates/kchess-page-watch/src/lib.rs`: `WatchPage::live_panel`, `WatchPage::live_list`,
  `WatchPage::live_faces`, `WatchPage::live_faces_shown`, `WatchPage::live_clocks`
- `crates/kchess-page-watch/src/page.rs`: `WatchPage::redraw_faces_if_ticked`
- `crates/kchess-page-watch/src/live.rs`: `WatchPage::render_live_panel`,
  `WatchPage::render_live_list`, `WatchPage::render_live_face`
- `crates/kchess-page-local/src/draw.rs`: `LocalPage::board_panel`, `LocalPage::render_clock_face`, `faces_active`
- `crates/kchess-page-database/src/follow.rs`: `DatabasePage::follow_databases`
