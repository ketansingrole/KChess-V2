# 0580. Closing the last window keeps KChess running only where something shows it runs

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A person can choose in Settings → Notifications to keep KChess running after its last window
closes, with its icon in the menu bar (macOS) or system tray (Windows, Linux), and to open it at
login. Challenges and "your move" notifications only arrive while the app's models, its core
connection and the Lichess event stream stay up. A client with no window should not keep the
core busy with what it started (analysis, watching, voice input): the core's `suspend` stops that
work and leaves every other client's (`docs/shared-core.md`). On Windows and Linux a running app
with no window and no tray icon would show nothing that it runs. GPUI opens a window on a later
turn of the loop, not at once, and a window can close before that turn. The startup screen can
close before anything has been set up to run in the background.

## Decision
Closing the last window leaves the models, the core connection and the event stream as they are,
sends the core `focus(false)` and `suspend`, and tells the person once where KChess went.
On Windows and Linux KChess keeps running only while its tray icon shows; otherwise closing
quits. When the startup screen closes before the background is set up, KChess stays running on
macOS, as macOS apps do, and quits elsewhere. Bringing KChess forward runs its work in the window
once GPUI has opened it, and does nothing when that window closed meanwhile. The tray menu lists
at most five games waiting for your move and five incoming challenges, so it stays a menu. The
callback that forwards tray clicks to the main thread ignores a closed channel, which only happens
as the app quits. Tests never touch the menu bar or tray of the machine running them: the menu is
recorded, and the login entry is written under the test profile.

## Consequences
A change to closing must keep the event stream open and must still `suspend` the core. A
platform without a visible icon must not keep running hidden. Work that needs the window must go
through `in_window`, not assume a window exists right after asking for one.

## Where
- `apps/gpui/src/background.rs`: `init`
- `apps/gpui/src/background.rs`: `window_closed`
- `apps/gpui/src/background.rs`: `went_to_background`
- `apps/gpui/src/background.rs`: `in_window`
- `apps/gpui/src/background.rs`: `LISTED`
- `apps/gpui/src/background.rs`: `show`
- `apps/gpui/src/background.rs`: `login_folder`
- `apps/gpui/src/menu.rs`: `close_window`
- `crates/kchess-ui-app/src/background.rs`: `keeps_running_with`
- `crates/kchess-page-settings/src/toggles.rs`: `TOGGLES` (the `show-tray` toggle's hint, shown
  only on Windows and Linux, where nothing else shows KChess runs without its window)
