# 0457. The Books page keeps Stockfish off until asked for, and its board column and engine panel keep their size

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Books page reads a chess book beside a board: the page on the left as printed, its diagrams
outlined on it, and a clicked diagram set up on the board at the right. A reader studying a
diagram is meant to work the position out before seeing the engine's answer.

The page is split by two dividers: the book against the side column, and in the side column the
board against Stockfish's panel. When the window grows or shrinks, a plain resizable group shares
the change across every panel, so the board and the engine panel would change size each time.

GPUI's list (`ListState`) is borrowed while it calls its scroll handler, so the handler cannot
read the list (its scroll top, its items' bounds) to work out the page read.

## Decision
- Stockfish under the board is off until the reader turns it on (`BookEngine`, read by
  `BooksPage::engine_on` as off when unset), and the choice is kept.
- The side column keeps its width and the engine panel its height (`fixed`), as the dividers left
  them; the book and the board take what the window adds or loses. Each group's sizes are kept in
  the view preferences as they are dragged (`keep_sizes`), and before the first layout the page
  sizes from them (`kept`). The board's size follows the dividers as they move.
- The scroll handler defers the work out of the list's call (`defer_in`), so `BooksPage::scrolled`
  runs after the scroll is applied and the list is free.
- The row of Previous and Next diagram buttons under the board keeps its height (`DIAGRAM_ROW`
  less `DIAGRAM_GAP`) even with no book open and no buttons in it, so the board does not change
  size when a book is opened or closed.
- The panel under the board (`BooksPage::render_panel`) is drawn flat, not as a card, since the
  dividers already frame its column and a card there was a box in a box. It lists the position row
  first, as the position is the board's, then the engine on it.

## Consequences
A change that turns the engine on by default shows the answer before the reader has looked. A
change that drops `fixed` from either panel brings back a board and engine panel that resize with
the window. Reading the list inside its own scroll handler borrows it twice. Wrapping the panel
under the board in a card brings back the box in a box.

## Where
- `crates/kchess-page-books/src/lib.rs`: `BooksPage::new`, `kept`, `keep_sizes`, `BooksPage::render`
- `crates/kchess-page-books/src/engine.rs`: `BooksPage::engine_on`
- `crates/kchess-page-books/src/pages.rs`: `BooksPage::scrolled`
- `crates/kchess-page-books/src/study.rs`: `BooksPage::render_board`
- `crates/kchess-page-books/src/panel.rs`: `BooksPage::render_panel`
