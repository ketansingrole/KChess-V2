# 0066. A book page is drawn at 2.5 pixels per point to show and 4 to read a diagram, read with 12% of its size around it

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A page drawn at 2.5 pixels per point is sharp on a Retina screen with the book's side half the window, and takes a quarter of the memory of a page drawn to be read. To read a diagram, a printed diagram's squares must come out some fifty pixels wide, which the reader reads well; at half that it misreads pieces. A diagram's coordinates, printed around it, say which way up it is.

## Decision
`SHOWN_PER_POINT` is 2.5 and `READ_PER_POINT` is 4: `draw_page` draws a page to show, and `read_diagram` draws it again at the higher resolution and cuts out the diagram grown by `AROUND_DIAGRAM` (0.12 of its size), so its coordinates come with it.

## Consequences
Lowering `READ_PER_POINT` toward 2 makes the reader misread pieces; raising `SHOWN_PER_POINT` costs memory for every page shown. Cutting a diagram without the margin loses the coordinates that tell its orientation.

## Where
- `crates/kchess-ui-reader/src/book.rs`: `SHOWN_PER_POINT`
- `crates/kchess-ui-reader/src/book.rs`: `READ_PER_POINT`
- `crates/kchess-ui-reader/src/book.rs`: `AROUND_DIAGRAM`
