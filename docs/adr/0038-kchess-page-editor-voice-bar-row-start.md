# 0038. The editor's voice bar sits at the start of its row

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The line that appears once voice is on grows away from the button. With the bar at the end of its row, it pushed the button across the row.

## Decision
The voice bar sits at the row's start, as the trainers place it.

## Consequences
Moving it to the end makes the button move when voice turns on.

## Where
- `crates/kchess-page-editor/src/draw.rs`: `EditorPage::render_board_column`
