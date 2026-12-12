# 0466. A page's unfinished session is saved only once it has been read, and never over one that could not be read

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Play with computer, Over the board and the analysis board keep an unfinished session. It is read
off the UI thread to resume it, then saved shortly after each change (`SAVE_DELAY`) and before
the app quits, through the played games' ordered writer. A read can be slow: if the page saved
before it came in, the page's fresh start would replace the saved game. A read can fail: taking
that for an empty profile would start a new game over the saved one.

The app once quit before a slow read came in, and what the player had done meanwhile was lost
(2026-11-20). A window left idle, saved again on quit, would replace a game the player continued
elsewhere since.

## Decision
- `SessionSaver` saves nothing while `Resume::Reading`. Work that needs the saved session waits
  for the read (`SessionSaver::when_read`).
- Play with computer searches for the computer's move only once its saved game is read
  (`ComputerPage::computer_turn` returns until `SessionSaver::loaded`): resuming the saved game
  (`ComputerPage::resume`) takes the computer's turn itself, so a search before it would answer a
  position the read is about to replace.
- `resumed` turns any failed read into the reason the page shows; a failed read is never an empty
  `Sessions`. `Resumes::resume` gets `None` then, the saver shows the reason (`problems`), and
  nothing is saved over the profile's session (`Resume::Failed`) until the player starts a game
  of their own (`SessionSaver::open`), which makes it `Resume::Ready`.
- The saver keeps the session as the page showed it once read, then as last saved
  (`SessionSaver::saved`). Quitting saves only a page changed since then (`write_if_changed`).
- Quitting while the read is still on waits for it, then saves the page (`save_before_quit`), so
  what the player did meanwhile is kept by `Resumes::resume`. If the page closes before its read
  is in, it had nothing it could save, and the quit goes on; if the quit stopped waiting, the
  answer is dropped.
- Test support: `SessionSaver::forget` puts the saver back to reading, as on a profile slow to
  answer, and `SessionSaver::answer` answers it with nothing to resume; a test that forgets
  answers before it ends, since quitting waits for the read.

## Consequences
A page that keeps a session saves only through the saver, and changes only through `when_read`
or once `loaded`, or its work is replaced by the read. A new failure path must reach `resumed`'s
error, never an empty session. Saving unconditionally on quit would let an idle window overwrite
a game continued elsewhere.

## Where
- `crates/kchess-ui-board/src/game/session.rs`: `SAVE_DELAY`, `Resumes`, `Resume`, `resumed`,
  `SessionSaver`, `SessionSaver::start`, `SessionSaver::when_read`, `SessionSaver::open`,
  `SessionSaver::problems`, `SessionSaver::forget`, `SessionSaver::answer`,
  `SessionSaver::save_before_quit`, `SessionSaver::write_if_changed`, test
  `a_failed_read_is_not_a_fresh_start`
- `crates/kchess-ui-app/src/played.rs`: `read_session`, `save_session`, `flushed`,
  `Saving::send` (a failed read, `Write::Read` with `None`, drops the session's base)
- `crates/kchess-ui-app/src/quit.rs`
- `crates/kchess-page-computer/src/search.rs`: `ComputerPage::computer_turn`
- `crates/kchess-page-computer/src/record.rs`: `ComputerPage::resume`
- `apps/gpui/src/bench.rs`: `set_up` (`local-move` and `local-clock` set up their game through
  `SessionSaver::when_read`; before the read, the first move was not taken and the clock never
  started, so `local-clock` drew nothing for its clock)
- `crates/kchess-page-computer/src/state.rs`: `ComputerPage::play` (puts the player's move back
  until the saved game is restored, which would replace it), `ComputerPage::interactive` (the
  player may not move before then, and nothing is saved before then),
  `ComputerPage::reset_archive` (a new game after a saved game that could not be read calls
  `SessionSaver::open`, making that game the player's to keep)
- `apps/gpui/src/e2e/analysis.rs`: `moves_from_before_the_read_are_saved_when_the_app_quits_first`
  (the 2026-11-20 loss: four restart tests failed with the read slowed),
  `a_session_that_cannot_be_read_is_not_saved_over` (the analysis board once took a failed read
  for no session and saved over it)
