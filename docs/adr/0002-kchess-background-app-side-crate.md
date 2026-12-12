# 0002. The tray icon and the login entry live in an app-side crate without GPUI

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
What keeps KChess running without its window is the icon in the menu bar (macOS) or system tray
(Windows, Linux) with its menu, and the entry that opens KChess at login. Both are the app's, not
the core's (`docs/shared-core.md`, "What stays in the apps"): the icon belongs to the app's process,
and the login entry starts the app's own executable, which only the app knows, from a folder of the
person's own session rather than the profile.

## Decision
They live in `kchess-background`, which the app uses and the core does not. The crate leaves GPUI
out.

## Consequences
Its platform code checks for every target from any machine.

## Where
- `crates/kchess-background/src/lib.rs`: crate docs
- `apps/gpui/src/background.rs`: the icon belongs to this process and the login entry starts this
  executable from a folder of the person's session, not the profile, so neither is a core method
