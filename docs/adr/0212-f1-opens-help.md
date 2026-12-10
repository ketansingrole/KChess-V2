# 0212. F1 and ⌘? open KChess Help

Status: Accepted, 2026-12-10. Supersedes the F1 and ⌘?/Ctrl+? bindings of 0080.

## Context
ADR 0080 bound F1 to the keyboard shortcuts on Windows and Linux, and ⌘?/Ctrl+? to them on every
platform, because KChess had no help of its own then. It has KChess Help now. Windows and GNOME
open an app's help with F1, GNOME lists the shortcuts with Ctrl+?, and macOS opens the Help menu
with ⌘?.

## Decision
- Windows and Linux: F1 opens KChess Help, Ctrl+? the keyboard shortcuts.
- macOS: ⌘? opens KChess Help.
- ⌘/ or Ctrl+/ and ? (outside a text field) still list the shortcuts, and the list names Help's
  key.

## Consequences
A player who learned F1 for the shortcuts finds Help, which links to them.

## Where
- `apps/gpui/src/menu.rs`: `bind_keys`
- `apps/gpui/src/shortcuts.rs`: `groups`
