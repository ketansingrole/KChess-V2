# 0159. Coordinates drawn outside the board sit in a gutter inside its own bounds

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
With coordinates set outside, the file and rank labels sit right of and below the squares. If
they were drawn past the board's bounds, the controls beside it would cover them, and what stands
beside it (the evaluation bar) could not tell where the squares end.

## Decision
The board keeps a 16 pixel strip, `OUTSIDE_GUTTER`, inside its own bounds for those labels, and
`outside_gutter` tells a page that follows Settings how wide that strip is, so it can end its
evaluation bar where the squares end.

## Consequences
The squares are smaller than the board's bounds by the gutter when coordinates are outside.
Anything aligned to the squares must subtract `outside_gutter`.

## Where
- `crates/kchess-ui-board/src/board/mod.rs`: `OUTSIDE_GUTTER`, `outside_gutter`
- `crates/kchess-ui-board/src/board/view.rs`
- `crates/kchess-page-watch/src/broadcast_engine.rs`: `WatchPage::broadcast_eval_bar` (pads the bar by `outside_gutter` so it ends where the squares end)
