# 0004. The Linux tray is a StatusNotifierItem over D-Bus, without its bus name in a sandbox

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
KDE, GNOME with AppIndicator support (Ubuntu's default), Cinnamon, XFCE and others show a
StatusNotifierItem with a `com.canonical.dbusmenu` menu. A Snap or Flatpak may not own the item's
well-known bus name; the tray finds the item by its connection either way.

## Decision
The tray item is served over D-Bus (`ksni`) on its own thread, and a click reaches the app through
`Events`. Under `SNAP` or `FLATPAK_ID` the well-known name is not requested.

## Consequences
Events arrive off the main thread (see the tray events decision).

## Where
- `crates/kchess-background/src/tray/linux.rs`: module docs
- `crates/kchess-background/src/tray/linux.rs`: `Tray::new`
