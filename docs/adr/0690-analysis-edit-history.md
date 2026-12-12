# 0690. The analysis board's Undo records the tree as it settles after each change

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Undo and Redo on the analysis board (⌘Z, ⇧⌘Z; Ctrl+Z, Ctrl+Y) must cover every change to the
tree of moves: a move played, a line deleted or promoted, an annotation, a comment. Those edits
are made from many places (the board, the move list's menu, the notes field, voice, imports), and
an undo step each of them had to remember to save would be missed by the next edit added. Typing
a comment changes the tree at every keystroke, yet a player expects one comment to undo as one
step.

## Decision
- Every change to the tree ends in `AnalysisPage::changed`, which hands the tree and the move
  shown to `Edits::track`. `track` makes a new step only when the tree differs from the one last
  recorded; a move to another position only moves the board.
- `write_comment` names the move whose comment is being typed (`typing_comment`). While further
  changes name the same move, they join the last step instead of making a new one; any other
  change, Undo or Redo ends the joining.
- A new document on the board (an import, a study, New analysis) starts a new history
  (`Edits::reset`, `Edits::new`).
- A step is a whole copy of the tree with the move the board showed (`Snapshot`). The undo
  history is a `VecDeque`: once it holds more than `UNDO_STEPS_KEPT` (200) steps, the oldest is
  dropped (`pop_front`), so a long editing session stays undoable far back without every tree it
  passed through being held for ever.

## Consequences
An edit added later is undoable as long as it goes through `changed`; one that changes the tree
and skips it is lost to Undo and makes the next step swallow it. Comparing and copying whole
trees costs time and memory in proportion to the tree at every change.

## Where
- `crates/kchess-page-analysis/src/edits.rs`: `Edits`, `Edits::track`, `Edits::reset`, `Snapshot`, `UNDO_STEPS_KEPT`
- `crates/kchess-page-analysis/src/session.rs`: `AnalysisPage::changed`
- `crates/kchess-page-analysis/src/notes.rs`: `AnalysisPage::write_comment`
- `crates/kchess-page-analysis/src/document.rs`: `AnalysisPage::undo`, `AnalysisPage::redo`
