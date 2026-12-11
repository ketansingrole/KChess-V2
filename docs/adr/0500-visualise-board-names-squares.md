# 0500. The Visualise board always names its squares

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Visualise questions name squares ("What is on e5?", "Does White attack f7?"), and a Where
question is answered by clicking a square or typing its name. A player who has turned board
coordinates off in Settings would have to find a named square on an unlabelled board.

## Decision
`Visualise::redraw` shows coordinates inside the board when the setting is None, and the
player's own placement otherwise.

## Consequences
The coordinates setting does not hide coordinates on this board. A change to how the board draws
coordinates must keep a mode that names every square here.

## Where
- `crates/kchess-page-practice/src/visualise.rs`: `Visualise::redraw`
