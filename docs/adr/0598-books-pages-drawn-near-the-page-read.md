# 0598. A book's pages are drawn just around the page read, mostly ahead, and kept a little further

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Each page of an open book is drawn off the main thread into a texture, which is slow and holds
memory until released. A reader mostly reads forward, and often scrolls back and forth a little.
A diagram followed to on another page (the next or previous diagram, or the one restored when the
book opens) needs its page drawn before it can be chosen, wherever that page is.

The page read is the one across the middle of the book's side. GPUI's list gives its scroll top
and each item's bounds from the last layout; a page's height there is still right after a scroll,
though its place is not.

## Decision
- `BooksPage::read_on` draws the page read, `DRAWN_BEFORE` (1) page before it and `DRAWN_AFTER`
  (2) after it, since that is where a reader goes.
- Drawn pages within `KEPT_AROUND` (4) of the page read are kept, so scrolling back and forth does
  not draw them again; pages further away are let go (`BooksPage::release`), and so are pages still
  being drawn.
- A page a diagram waits for (`then` or `restore`) is drawn and kept wherever it is.
- `BooksPage::scrolled` takes the top item and moves to the next page when the middle of the view
  falls below the top page's height from its last layout.

## Consequences
Widening the window draws more pages at once and holds more textures; narrowing it makes the next
page appear blank as it scrolls in, or draws pages again on a small scroll back. Letting go of a
page a diagram waits for leaves the next or previous diagram unreached. Reading a page's place from
`bounds_for_item` after a scroll gives a stale position.

## Where
- `crates/kchess-page-books/src/pages.rs`: `DRAWN_BEFORE`, `DRAWN_AFTER`, `KEPT_AROUND`, `BooksPage::read_on`, `BooksPage::release`, `BooksPage::scrolled`
