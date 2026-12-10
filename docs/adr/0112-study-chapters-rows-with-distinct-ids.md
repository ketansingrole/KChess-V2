# 0112. A study's chapters are rows of their own, and no two chapters of a study share an id

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A chapter is found, removed, renamed and opened by its id. A restore once stored a study whose
chapters shared an id: removing one of them took both, and picking the chapter to show next from
none left overflowed, a panic with the database held.

## Decision
`store_study` writes a study's row without its chapters and each chapter as a row of its own in
`study_chapters`, keyed by the study and the chapter's id, in its place. A restore whose chapters
share an id is refused ("That study cannot be restored."), and a migration gave chapters that
shared an id ids of their own.

## Consequences
Every path that brings chapters in (restore, restore chapter, save) must keep the ids of one
study distinct; a duplicate is refused, not stored. Removing a chapter removes the one found by
its id, by its place.

## Where
- `crates/kchess-core-store/src/store/studies.rs`: `store_study`, `restored_study`, `Studies::remove_chapter`, test `a_restore_whose_chapters_share_an_id_is_refused`
- `crates/kchess-core-store/src/store/migrations.rs`: test `a_study_s_chapters_become_rows_with_ids_of_their_own`
