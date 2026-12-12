# 0588. An action on the window in front runs just after the dispatch that brought it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A key or a click reaches its action while GPUI is updating the window it came from. That window
cannot be updated again during it: a change to it, or a prompt asked in it, fails there.

## Decision
Actions that change the window in front (open a page, a menu, the palette, change the interface
size, go back or forward) defer the change with `cx.defer` through `on_window`. Asking before
leaving a real-time Lichess game defers its prompt the same way, to the active window or else the
first one.

## Consequences
A new action that touches the window goes through `on_window` or defers itself; one that updates
the window directly in its handler fails silently.

## Where
- `apps/gpui/src/menu.rs`: `on_window`, `unless_leaving_a_game`
