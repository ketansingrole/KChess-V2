# 0307. The Studies page makes, lays out and draws only the rows of cards in view

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Making, laying out and drawing all fifty study cards (the library's limit, `MAX_STUDIES`) was
most of the time spent opening the Studies page.

## Decision
The page tracks its scrolling (`StudiesPage::scroll`) and where the cards' grid lies in it
(`StudiesPage::grid`), and makes only the rows of cards in view and a margin around it. The
rows' heights as last laid out, and the card width then, are kept in `RowHeights`; a row not yet
made is taken to be as tall as the first measured one.

## Consequences
Opening the page costs the visible rows, not the library. Rows out of view are space, so their
heights are estimates until made; a change must keep measured heights in step with the card
width.

## Where
- `crates/kchess-page-studies/src/lib.rs`: `StudiesPage`
- `crates/kchess-page-studies/src/grid.rs`: `RowHeights`, `rows_in_view`
