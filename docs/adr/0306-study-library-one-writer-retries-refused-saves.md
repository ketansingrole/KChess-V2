# 0306. The study library sends its commands through one writer, and sends refused chapter saves again before quitting

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every change to the study library is a command the core makes (`studyCommand`). The app must be
able to wait for those commands while it quits, when the UI thread may no longer run. A chapter
save the core refused for any reason other than a conflict (a full disk, say) leaves moves that
are not in the profile; before this decision such a save was never sent again, so quitting
reported it, Retry in the quit dialog reported it again without sending it, and the moves could
only be given up. Pages list the studies on every frame.

## Decision
Commands go in order through one `Writer` off the UI thread (`Saving`). Each command's answer goes
first to its caller, from the writer itself, then to the library, which shows the studies the
answer names, or on a refusal shows the error and reloads what the profile keeps.

`Saving` keeps the newest refused save of each chapter (`unsaved`), with why, and sends them again
when the quit flush asks to retry. A refused save is dropped when a later save of the chapter goes
through, when the board takes the chapter again as the library has it (`Write::Track`: the refused
moves are not what it shows and would overwrite them), and when its study or chapter is removed. A
save refused as stale is never kept: the board keeps its moves as a copy (ADR 0117).

The library's reload waits only for the commands already sent (`Writer::written`) without
retrying refused ones, since a failure's own reload would otherwise retry it in a loop. The
studies are held as a shared `Rc` so a page lists them by reference rather than copying each
study's moves every frame; an answer changes them in place when nothing else holds them.

## Consequences
A new study write must go through `Write`, in queue order, and answer its caller from the writer.
A quit waits for every command sent so far and reports a chapter whose moves are still unsaved.
A reload must never retry writes.

## Where
- `crates/kchess-ui-app/src/studies.rs`: `Saving`, `Write`, `StudyLibrary::reload`, `StudyLibrary::apply`, `show_answers`, test `a_refused_chapter_save_is_sent_again_before_quitting`, test `a_refused_save_of_a_chapter_taken_again_is_not_sent`
- `crates/kchess-ui-app/src/writer.rs`: `Store`, `Writer`
