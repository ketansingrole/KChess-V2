# 0030. Every spare cell has the border, clear but on the chosen one

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A border on the chosen cell alone made it 4 px wider and slid the row under the pointer that chose it.

## Decision
`chosen` gives every cell a 2 px border, transparent unless the cell is the one chosen.

## Consequences
The border must stay on every cell, so choosing one does not change the row's layout.

## Where
- `crates/kchess-page-editor/src/draw.rs`: `chosen`
