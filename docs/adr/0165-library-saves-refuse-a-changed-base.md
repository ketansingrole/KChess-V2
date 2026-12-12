# 0165. A save of a session or a study names what it was based on, and is refused when the profile changed since

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Several windows, and the command line, share one core and one profile (`docs/shared-core.md`). A
save that simply replaced what was stored lost work: 2026-11-24, closing an idle window replaced a
game the command line had continued. Two windows editing one study had the same problem: the
second save, based on the chapter as it was before the first, overwrote it. Saves can land in the
same millisecond, and a study can be renamed or removed by another window while a board is open on
one of its chapters. A page resuming its session must not wait for the whole library, which replays
every played game.

## Decision
A session save carries `based_on`, the session as the frontend last read or saved it (`None` inside
when the profile had none). Both the stored session and the base are decoded as this release reads
them, so a session stored by an earlier version compares as the one read from it, and are compared
as JSON (a float that is not a number compares as null). When they differ the save is refused with
`STALE_SESSION` and `ErrorKind::Conflict`, and the profile keeps the newer session. Without
`based_on` the session is replaced. A page reads its session alone through `session`.

A study save carries the content the editor started from. `check_based_on` compares the chapter's
moves, not timestamps or names, so a rename never makes a save stale, and refuses with
`STALE_STUDY` when they differ. A study removed since the chapter was read is not created again
under its old id or with a new chapter id the open board could never save to. A content save
changes the chapter's moves only, never the study's name: the stored name is kept, so another
window's rename stays. Undoing a removal carries what it brings back: a restored study is never
stale, and a restored chapter is checked against the chapter the window showed, the study's first.

A study save's base is a `ChapterPgn`, capped at `MAX_DOCUMENT` characters like the chapter itself.
It was checked as a game's `PgnText`, capped at 500,000 characters, so every save of a larger
chapter was refused, and the editor sent it again for ever. The test
`a_save_may_be_based_on_a_large_chapter` holds it; `ChapterPgn` and `PgnText` share one check,
`pgn_text_of_at_most`, and differ only in that cap.

## Consequences
Every frontend save path must send what it was based on, and handle a conflict by reopening the
latest. A comparison must stay on content as this release reads it, not on clocks.

## Where
- `crates/kchess-core-store/src/store/library.rs`: `session`, `run_study_command`, `save_session_over`, `stored_form`, `STALE_SESSION`
- `crates/kchess-core-store/src/store/studies.rs`: `check_based_on`, `STALE_STUDY`
- `crates/kchess-ui-app/src/played.rs`: `Saving`, `Saving::send` (the app keeps each session
  kind's base, as read then as last saved, and sends it as `based_on`)
- `crates/kchess-contracts/src/check/library.rs`: `SessionBase`, `ChapterPgn`
- `crates/kchess-contracts/tests/core_api.rs`: test `a_save_may_be_based_on_a_large_chapter`
- `apps/cli/src/play.rs`: `Session::based_on`, `Session::save_session`, `interactive` (`play`
  and `local` save their session and Game history entry in the core's library as the app does,
  so either can carry the game on; each session save names the session as read, or as last
  saved by this command, so a save over one continued elsewhere since is refused)
