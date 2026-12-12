# 0409. Quitting saves every open surface before the core closes, and runs installers only after both

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Pages and services hold unsaved work (a study, a game session, settings, the games played) that
must reach the profile through the core before it closes. Some work must run only after the
saves and the core's close and must not overlap them: an installer that replaces or closes the
app.

GPUI gives a quit handler 200 ms (`SHUTDOWN_TIMEOUT`) and drops it unfinished after that. Each
save is a round trip to the core, so saving everything inside the quit handler can keep the core's
close, and the installer after it, from ever running. Saves made while the window is still open
have no such limit, and can ask the person what to do when one fails.

A page saves through a service (the games played, the study library) that registered its flush
as the app started, before the page. When the service flushed first, it reported a failure that
the page's last write, queued just after, was about to fix: Retry in the quit dialog failed once
more for a study the board saved again (see ADR 0306).

A save the core received but never answered may still land; sending it again on retry would
race the first write.

"Restart without saving" once, followed by an update that failed to install and left the app
open, kept that choice: a later quit installed over work it could not save.

## Decision
- Surfaces register a flush with `on_quit`; work for after quitting registers with `after_quit`.
  `quit` runs every flush, then closes the core, then runs the work for after both (`finish`):
  never before every save has finished, and only when every save succeeded or the person chose
  to go on without them.
- `flush_all` starts the flushes newest first, so a page's last writes are queued before the
  service it saves through flushes, waits for them and retries them if refused. Flushes
  registered while saving (a surface opened meanwhile) are kept beside the existing ones.
- `prepare_quit` saves with the window open before quitting or installing. A save that fails, or
  is unanswered after `SAVE_WAIT` (3 s), asks: try again, go on without it (the caller's label),
  or cancel. An unanswered save is kept (`Waited::Unanswered`) so retrying waits for the same
  saves instead of starting them again. A second request while one is preparing is cancelled.
- Each `prepare_quit` resets the choice to go on without the saves (`Quitting::discarded`): it
  excuses only the quit it was made for. With no window to ask in, the app quits, but the choice
  is not recorded, so nothing installs over the unsaved work.
- After a `prepare_quit` that saved everything, `quit_saved` marks it so the quit handler does not
  save again (`saves_again`), unless the person went on without saves.

## Consequences
A new surface with unsaved work registers with `on_quit` and returns the save to wait for. A new
path that installs or replaces the app runs through `after_quit` and, to ask the person about
failed saves, through `prepare_quit` first. Changing flush order or the quit handler's saving
must keep within GPUI's quit timeout and keep installers behind the saves and the core's close.

## Where
- `crates/kchess-ui-app/src/quit.rs`: `on_quit`, `after_quit`, `Quitting`, `flush_all`,
  `SAVE_WAIT`, `Waited`, `wait_saved`, `prepare_quit`, `quit_saved`, `saves_again`, `quit`,
  `finish`, test `quitting_without_the_saves_is_chosen_again_for_each_quit`, test
  `pages_flush_before_the_services_they_save_through`
- `apps/gpui/src/updates.rs`
- `apps/gpui/src/menu.rs`: `handle_actions` (Quit saves through `prepare_quit` with the window
  still open, then `quit_saved`)
- `crates/kchess-ui-app/src/settings.rs`: `SAVE_DELAY` (400 ms; a quit before it flushes the
  pending settings save through `on_quit`)
- `apps/gpui/src/e2e/settings.rs`: test `settings_are_kept_when_the_app_restarts`
