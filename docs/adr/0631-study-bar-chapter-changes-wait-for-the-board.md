# 0631. A chapter change from the study bar waits for the board's save, and opens its result only over a board that has not moved on

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The analysis board saves a study chapter's edits after a delay, and another window may change the
same study, so a save can be refused. Chapter commands (show, add, duplicate, move, delete,
restore) and deleting a chapter on Lichess are answered later, and while they run the person can
open another study, a position or a game, enter moves or type details. A delayed save of a chapter
that has just been deleted would write it back. A chapter deleted here can be put back; one
deleted on Lichess cannot.

## Decision
- `select_chapter` and `chapter_command` wait for `flush_study` first. Showing another chapter
  goes ahead only when the save succeeded and the board still shows the study and chapter it
  started from; a refused save keeps the edits on the board as an unsaved copy instead of losing
  them. A command's new or moved chapter opens only while `AnalysisPage::navigation` is the turn
  it started on; otherwise it is in the study but not opened over the board.
- Deleting (`remove_chapter`, `remove_cloud_chapter`) first closes the study on the board
  (`close_study`), which saves its edits and lets go of the chapter, so a pending save cannot bring
  it back; a save that fails stops the delete.
- `remove_chapter` keeps the chapter as the board left it and its index, opens the next chapter
  (or this one again when the delete failed), and offers Undo (`offer_undo_remove`), which restores
  it at its index and opens it; `open_study` saves the chapter the board shows before it changes.
- A Lichess delete has no Undo, so `ask_remove_cloud_chapter` asks first. `remove_cloud_chapter`
  keeps the study linked and reopens it only while the board is still the empty one the close left
  (`AnalysisPage::empty_board`); a game opened, moves entered or details typed while Lichess
  answered stay on the board.

## Consequences
A new chapter command goes through `chapter_command` to keep the save-first and moved-on checks. A
delete must close the study before it is sent, or a delayed save recreates the chapter.

## Where
- `crates/kchess-page-analysis/src/study_bar/chapters.rs`: `StudyBar::select_chapter`, `StudyBar::chapter_command`, `StudyBar::remove_chapter`, `StudyBar::offer_undo_remove`, `StudyBar::ask_remove_cloud_chapter`, `StudyBar::remove_cloud_chapter`
- `crates/kchess-page-analysis/src/study.rs`: `AnalysisPage::flush_study`, `AnalysisPage::open_study`, `AnalysisPage::close_study`, `AnalysisPage::empty_board`
