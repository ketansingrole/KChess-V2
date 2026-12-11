# 0156. The board is drawn as a cached view

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Pages that hold a board redraw often for reasons that do not touch it: a clock tick, an engine
line. Painting the squares, highlights and pieces again on each of those is wasted work.

## Decision
`cached` wraps the board in `Entity::cached`: its last frame is reused while only its parent
redraws, and it is drawn again when the board itself changes (`set_state`, a drag, an animation
step) or the windows refresh (settings, preferences). It fills its slot's width and is square,
as its own root is.

## Consequences
Every change the board shows must notify the board entity, or the cached frame stays on screen.
The cached style must keep the same size as the board's own root.

## Where
- `crates/kchess-ui-board/src/board/mod.rs`: `cached`
