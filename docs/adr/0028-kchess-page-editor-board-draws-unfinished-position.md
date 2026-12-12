# 0028. The editor's board draws the pieces as they stand, not a legal position

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A position being set up is often no legal one, and cannot be made into a game position.

The Coordinates drill shows an empty board while a run hides the pieces, and an
empty board is no legal position, so `Coordinates::redraw` builds the board state from the
standard start and sets its FEN to the empty board; the board draws the FEN's pieces.

The Knight paths drill shows a lone knight, which is no legal position, so `KnightPaths::redraw`
builds the board state from the standard start and sets its FEN to `knight_fen` of the knight's
square; the board draws the FEN's pieces.

## Decision
`redraw` builds the board state from the standard start and then sets its FEN to the editor's setup as it stands.

## Consequences
The editor's board must not go through the rules to draw a position.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::redraw`
- `crates/kchess-page-practice/src/coordinates.rs`: `Coordinates::redraw`
- `crates/kchess-page-practice/src/knight.rs`: `KnightPaths::redraw`
