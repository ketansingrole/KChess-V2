# 0589. Closing a window saves first, and only KChess decides that closing the last one quits

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A window's pages own unsaved work, and closing it may leave KChess running in the background, as
the person chose in Settings. GPUI's own default quits on Windows and Linux once the last window
closes, even when KChess keeps running in the tray.

## Decision
- `close_window` saves everything through `prepare_quit` with the window still open, so it can
  say what could not be saved, and removes the window only after.
- The app sets `QuitMode::Explicit`, and `background::window_closed` decides on the last window's
  close: quit, which saves and closes the core, or keep running in the background.

## Consequences
GPUI's quit mode must stay explicit, or Windows and Linux quit while the tray icon shows. A new
way to close a window goes through `close_window`.

## Where
- `apps/gpui/src/menu.rs`: `close_window`, `handle_actions`
- `apps/gpui/src/background.rs`: `window_closed`
- `crates/kchess-ui-app/src/quit.rs`: `prepare_quit`
