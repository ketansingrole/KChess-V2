# 0036. A spare piece is chosen on mouse down and on click

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Pressing a spare piece chooses it, and dragging it puts a new one on the board. Enter or Space on the focused piece must choose it too.

## Decision
The spare piece handles `on_mouse_down` to choose it, `on_drag` to drag it, and `on_click`, which keyboard activation reaches, to choose it as well.

## Consequences
The `on_click` handler looks redundant next to `on_mouse_down` but is the keyboard's way in.

## Where
- `crates/kchess-page-editor/src/draw.rs`: `EditorPage::render_spare_piece`
