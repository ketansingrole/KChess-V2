# 0593. The app opens no console on Windows and lives on without a window on macOS

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
- A Windows program built for the console subsystem opens a console window beside its own when
  started from Explorer or a shortcut. KChess's logs go to the profile's log file, so a release
  build has nothing to print there; a debug build run with `cargo run` prints its output to the
  terminal it was started from.
- macOS keeps an app running after its last window closes, and a click on its Dock icon asks it
  to reopen, which GPUI hands to `on_reopen`.

## Decision
- Release builds on Windows use `windows_subsystem = "windows"`; debug builds keep the console.
- On a reopen with no window, the app opens its main window again, or, before the models have
  started (`startup::Started` is not set yet), the launch's skeleton (`launch::reopen`), then
  comes to the front.

## Consequences
A release build on Windows has no stdout or stderr a person can see: whatever must be seen goes
to the log or the interface. Closing the last window on macOS leaves KChess running, and a change
to window opening must keep the Dock icon able to bring one back.

## Where
- `apps/gpui/src/main.rs`: crate attributes, `main`
- `apps/gpui/src/launch.rs`: `reopen`
