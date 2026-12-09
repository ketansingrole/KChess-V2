# 0037. The editor's Undo and Redo are page actions the FEN box takes first

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
⌘Z and ⇧⌘Z undo and redo the editor's changes, and the FEN box uses the same keys for its own text.

## Decision
The page handles `Undo` and `Redo` as actions on its root, so the focused FEN box takes them for its text first and the page gets them only outside it.

## Consequences
Binding them elsewhere, or ahead of the input, would undo the position while someone edits the FEN.

## Where
- `crates/kchess-page-editor/src/draw.rs`: `impl Render for EditorPage`
