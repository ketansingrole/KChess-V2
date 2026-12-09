# 0028. The editor's board draws the pieces as they stand, not a legal position

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A position being set up is often no legal one, and cannot be made into a game position.

## Decision
`redraw` builds the board state from the standard start and then sets its FEN to the editor's setup as it stands.

## Consequences
The editor's board must not go through the rules to draw a position.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::redraw`
