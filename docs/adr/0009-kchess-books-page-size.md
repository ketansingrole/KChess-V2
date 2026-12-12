# 0009. Book pages are drawn on opaque white, at most 2,400 pixels wide and 6,000 tall

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A page is drawn for the Book page to show and for diagram recognition (`kchess_recognise::find_boards`). 2,400 pixels is four times a printed page's width in points, enough for a diagram's squares to be read; a tall strip of a page must not be drawn without bound. `hayro`'s pixmap holds premultiplied colours.

## Decision
`Book::render` clamps the width to `MAX_WIDTH` (2,400) and the scale so the height stays within `MAX_HEIGHT` (6,000), and draws over opaque white (`bg_color: WHITE`), so the premultiplied pixmap is read directly as straight RGBA (`image::RgbaImage::from_raw`).

## Consequences
Drawing on a transparent or non-opaque background would require un-premultiplying the pixels. Raising the bounds costs memory per drawn page; lowering `MAX_WIDTH` risks diagrams too small to recognise.

A page is white whatever the theme (`kchess_ui::theme::paper`), so a diagram's outline on it is the
primary colour at `Tint::Heavy` when not chosen, seen against white rather than against the
theme's background.

## Where
- `crates/kchess-books/src/lib.rs`: `MAX_WIDTH`
- `crates/kchess-books/src/lib.rs`: `MAX_HEIGHT`
- `crates/kchess-books/src/lib.rs`: `Book::render`
- `crates/kchess-page-books/src/pages.rs`: `BooksPage::render_page`
