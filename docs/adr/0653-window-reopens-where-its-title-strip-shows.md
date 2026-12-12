# 0653. The window reopens where it was left while a display still shows its title strip, and saves its place half a second after it settles

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Where the window was left (its normal bounds, and whether it was maximized or full screen) is
the view preference `WindowState`, which the core keeps for every app on the profile. Displays
change between runs: one is unplugged, or its resolution or arrangement changes, so a saved place
may now be partly or wholly off every screen. A window whose top strip is off screen cannot be
grabbed and moved back. A move or resize reports many bounds in a row, and each would otherwise
be a write.

## Decision
- `restored` keeps the saved place only if a display's visible area still shows the window's
  title strip (`title_strip_display`): its top 52 points (`TITLE_STRIP_HEIGHT`) lie inside the
  display, and at least 120 points of its width (`TITLE_STRIP_MIN_WIDTH`, or the whole width of
  a narrower window) overlap it. The saved size is then shrunk to that display, never below the
  smallest window (`MIN_SIZE`), and slid onto it.
- Otherwise the window opens at `DEFAULT_SIZE`, fitted to the primary display, centred; `None`
  for the position means centred. A saved state is used only when finite and of positive size,
  rounded to whole points (`usable`).
- `track` saves the bounds and mode `SAVE_DELAY` (500 ms) after the last change. Each change
  replaces the save waiting; dropping its task means it never runs, so only the settled place is
  written.

## Consequences
A change to the restore rule must keep a grabbable title strip on screen. A quit within half a
second of a move loses that move.

## Where
- `apps/gpui/src/window_state.rs`: `restored`, `title_strip_display`, `TITLE_STRIP_HEIGHT`, `TITLE_STRIP_MIN_WIDTH`, `usable`, `track`, `SAVE_DELAY`
