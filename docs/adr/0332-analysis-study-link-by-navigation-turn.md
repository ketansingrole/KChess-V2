# 0332. The analysis board stays linked to a study only while no other document took it, and counts its last written moves as saved

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The analysis board saves its edits back to the study and chapter it shows, after a delay
(`study_save`). A chapter write is answered later, and both the page and a quit wait on that
answer. While a write, a save-as or the read of the profile's session is in flight, the board can
be given another document (a game, another chapter, a new board). The session the profile keeps
is read after the page opens, so a document opened in the meantime would be replaced by the older
session. Opening a study writes nothing, yet the board's PGN then differs from nothing saved.

## Decision
- `AnalysisPage::navigation` is moved on whenever another document takes the board. A save-as,
  a chapter opened from the study bar, or a close compares the turn it started with, and does not
  link the board to a study when the turn has moved.
- `AnalysisPage::study_pgn` holds the PGN last written to (or read from) the open study; edits are
  unsaved only while the board's PGN differs from it, so opening a study is not an edit.
- `AnalysisPage::study_writing` holds the chapter write not yet answered, with its number, as a
  shared future (`StudySave`): its text counts as saved meanwhile, so a flush (`flush_study`, the
  quit) waits for that write rather than for nothing.
- `Resumes::resume` for `AnalysisPage` reopens the saved session only while `navigation` is 0; a
  document that took the board while the session was read is kept, and saved in the session's
  place.
- A game saved to a game database from the board (`AnalysisPage::saved_to_database`) becomes the
  board's database game only while `navigation` is the turn the save started on. Otherwise a
  document that took the board meanwhile would become that database game, and its Save changes
  would write over it.
- A chapter write's failure is shown on the board only while it still shows that study and
  chapter, and puts back the PGN last saved only while `study_pgn` is still the write's text.
- `AnalysisPage::save_as_study` applies the new study to the library whatever the turn; only the
  link from the board to it waits on `navigation`.
- `AnalysisPage::empty_board` is the turn and PGN of the empty board `close_study` leaves, `None`
  while the board is not empty; the study bar compares it after deleting a chapter and reopens the
  study only while it is unchanged, so a game opened, a move entered or a detail typed meanwhile
  is kept.

## Consequences
Every path that puts another document on the board must move `navigation` on, or a late save-as
links the new document to the old study. A change to how a chapter write is answered must keep
`study_writing` until its answer lands, or a quit leaves an unsaved chapter unreported.

## Where
- `crates/kchess-page-analysis/src/lib.rs`: `AnalysisPage`, `StudySave`, `Resumes::resume` for `AnalysisPage`
- `crates/kchess-page-analysis/src/study.rs`: `AnalysisPage::persist_study`, `AnalysisPage::flush_study`, `AnalysisPage::save_as_study`, `AnalysisPage::close_study`, `AnalysisPage::empty_board`
- `crates/kchess-page-analysis/src/document.rs`: `AnalysisPage::unsaved_study_edits`, `AnalysisPage::navigation`, `AnalysisPage::saved_to_database`
- `crates/kchess-page-analysis/src/study_bar/saving.rs`
- `crates/kchess-page-analysis/src/study_bar/chapters.rs`
