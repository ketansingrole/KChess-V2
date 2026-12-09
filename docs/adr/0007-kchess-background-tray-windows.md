# 0007. The Windows tray icon lives on a hidden top-level window and is added again when Explorer restarts

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
When Explorer restarts it broadcasts `TaskbarCreated`, and the icon is gone; only top-level windows
receive that broadcast, not message-only ones. A popup menu closes when the person clicks elsewhere
only while its window is in front, and the documentation asks for a message posted after
`TrackPopupMenu` so a second right click opens the menu again. Registering the window class a second
time in a process fails harmlessly. The app's `build.rs` puts its icon in the executable's resources
at id 1.

## Decision
`Shell_NotifyIconW` runs on a hidden top-level tool window of the app's main thread, whose messages
GPUI's loop delivers. A left click opens KChess; a right click shows the menu at the pointer after
`SetForegroundWindow`, then posts `WM_NULL`. On `TaskbarCreated` the icon is modified, or added again
(if the notification area refuses it once more, it stays off). The window procedure acts with the
thread-local state released, because an event may change the menu. The icon is resource id 1, or
the system's application icon in a program without it (a test).

## Consequences
The class registration's result is ignored on purpose; the state's `RefCell` must not be borrowed
while an event runs.

## Where
- `crates/kchess-background/src/tray/windows.rs`: module docs
- `crates/kchess-background/src/tray/windows.rs`: `State::taskbar_created`
- `crates/kchess-background/src/tray/windows.rs`: `app_icon`
- `crates/kchess-background/src/tray/windows.rs`: `Tray::new`
- `crates/kchess-background/src/tray/windows.rs`: `show_menu`
- `crates/kchess-background/src/tray/windows.rs`: `procedure`
