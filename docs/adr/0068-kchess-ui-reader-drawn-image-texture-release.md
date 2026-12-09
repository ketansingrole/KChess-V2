# 0068. Whoever drops a drawn book page or cover releases its texture

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A page or cover is handed over as a GPUI `RenderImage`. Its texture is released by `App::drop_image`, not by dropping the image.

## Decision
`DrawnPage::image` and `Cover::Drawn` carry the `Arc<RenderImage>`, and the code that drops one calls `cx.drop_image` (`kchess-page-books`: `pages.rs`, `shelf.rs`).

## Consequences
Any new holder of a drawn page or cover must call `drop_image` when it lets go, or the texture leaks.

## Where
- `crates/kchess-ui-reader/src/book.rs`: `DrawnPage::image`
- `crates/kchess-ui-reader/src/book.rs`: `Cover::Drawn`
