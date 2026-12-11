# 0570. A study command's optional `id` chooses between a new study and a stored one, and its undo commands take back what the removal answered

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every frontend edits the local study library through one `studyCommand`, a `StudyCommand` tagged
by its `op`. Several of its commands serve two purposes depending on whether a field is sent, and
the undo of a removal must put back exactly what was removed. A frontend written against the wire
schema cannot tell either from the field types alone.

## Decision
- `save` without `id` makes a study of one chapter; with `id` (and `chapterId`) it saves one
  chapter's moves of that stored study.
- `saveChapters` without `id` makes a study of these chapters; with `id` it replaces the stored
  study's chapters.
- `moveChapter` puts a chapter at `index`. `restoreChapter` undoes a removed chapter: the chapter
  goes back at `index`, its place before it was removed.
- `restore` undoes a removed study: its `study` is the study `remove` answered in
  `StudyCommandResult::removed`.
- `StudyCommandFields::op` is the `op` string each command is sent with; `study_id` and
  `chapter_id` name the stored study and chapter a command changes, when it names one.

## Consequences
A frontend keeps a removal's answer to offer Undo; a new command that removes something answers
it the same way. A change to what `id` means on `save` or `saveChapters` changes every frontend.

## Where
- `crates/kchess-contracts/src/types/studies.rs`: `StudyCommandFields`, `StudyCommandFields::op`, `StudyCommandResult`
- `crates/kchess-core-store/src/store/studies.rs`: `apply`
- `crates/kchess-page-studies/src/lib.rs`
