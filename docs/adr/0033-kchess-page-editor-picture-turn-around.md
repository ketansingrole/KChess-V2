# 0033. A position read from a picture can be turned around until another is set up

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The picture reader decides which way up a picture is, and a picture may have been drawn from the other side than it was read. Read from the wrong side, every piece stands on the opposite square.

## Decision
`from_picture` is set for a position read from a picture and cleared when another position is set up. While it is set, the panel offers a button that turns the position around: `turn_around` puts each piece on the opposite square, turns the board with it so it still looks as the picture did, and moves the ringed squares with their pieces.

## Consequences
Setting up any other position must clear `from_picture`.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::from_picture`
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::turn_around`
