# 0263. The explorer's grid lets go of preview boards when a result arrives, not while drawing

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The grid layout draws a preview board for each continuation. Every position stepped through added
one board per move, and those boards stayed for as long as the page was open.

## Decision
When a lookup's result arrives, `PositionExplorer::prune_previews` keeps only the boards of the
positions that result shows, keyed by the position reached and the move. Drawing only reads which
boards to show and never prunes.

## Consequences
A new place that replaces the result shown must prune too, or boards build up again. A board's
key must stay the same in `PositionExplorer::prune_previews` and `PositionExplorer::preview`.

## Where
- `crates/kchess-ui-explorer/src/lib.rs`: `PositionExplorer::prune_previews`, `PositionExplorer::preview`, `next_fen`
- `crates/kchess-ui-board/src/board/previews.rs`: `Previews::retain`
- `crates/kchess-ui-explorer/src/draw.rs`: `PositionExplorer::render_move_tiles`
