# 0006. The tray menu is data rebuilt whole, and its events arrive on any thread

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The systems differ: Linux's D-Bus service runs on a thread of its own; a click on the icon opens
the app on Windows and on Linux trays that report it, while macOS opens the menu instead; some
systems need the main thread; a Linux desktop may have no tray at all.

## Decision
The menu is data (`Item`), rebuilt whole whenever what it shows changes. What the person picks
comes back as an `Event` through the callback given to `Tray::new`, called on the thread the system
reports on; the app forwards it to its main thread. `Tray` is not `Send` where the system needs
the main thread. `Tray::new` fails when the system has no place for the icon, so the app knows
nothing shows it is running; on a system without a tray KChess knows, nothing shows, so closing
the window quits.

## Consequences
The callback must be `Send + Sync` and must not assume the main thread. `Event::Open` never comes on
macOS.

## Where
- `crates/kchess-background/src/tray/mod.rs`: module docs
- `crates/kchess-background/src/tray/mod.rs`: `Event::Open`
- `crates/kchess-background/src/tray/mod.rs`: `Events`
- `crates/kchess-background/src/tray/mod.rs`: `Tray`
- `crates/kchess-background/src/tray/mod.rs`: `Tray::new`
- `crates/kchess-background/src/tray/none.rs`: module docs
