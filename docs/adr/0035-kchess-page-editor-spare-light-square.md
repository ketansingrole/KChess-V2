# 0035. Spare pieces sit on a fixed light square

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The spare rows show pieces of both colours on every board theme.

## Decision
Each spare piece is drawn on a fixed light square (`0xf0d9b5`), which keeps both piece colours legible in every theme.

## Consequences
Taking the square's colour from the theme would make some pieces hard to see.

## Where
- `crates/kchess-page-editor/src/draw.rs`: `EditorPage::render_spare_piece`
