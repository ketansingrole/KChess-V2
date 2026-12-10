# 0115. A chapter save is refused once the chapter holds moves the window did not read

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Several KChess windows share one core and one study library (`docs/shared-core.md`). Two windows
editing the same chapter would overwrite each other's moves.

## Decision
A chapter save carries `based_on`, the chapter's PGN as the window last read or wrote it.
`check_based_on` refuses the save with `STALE_STUDY` (a `Conflict`) once the stored chapter holds
other moves, and refuses it the same way when the study or chapter was removed since, rather than
creating it again: the window keeps its moves as a copy. Renames and other chapters do not
conflict. It answers the study's stored name, which a content save keeps, since another window may
have renamed it. A restored study is never stale, and a restored chapter is checked against the
study's first chapter: what they bring back names their own ids.

## Consequences
A save is not retried after the refusal; reopening the study adopts the newer moves. A new
command that changes a chapter's moves must name its study and chapter so this check can find
them.

## Where
- `crates/kchess-core-store/src/store/studies.rs`: `check_based_on`, `STALE_STUDY`
- `crates/kchess-core-store/src/store/library.rs`: test `a_restore_is_checked_against_what_the_window_showed`
- `crates/kchess-ui-app/src/studies.rs`
- `docs/shared-core.md`
