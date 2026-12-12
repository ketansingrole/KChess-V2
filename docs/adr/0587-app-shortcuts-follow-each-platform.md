# 0587. The app's shortcuts take each platform's own keys, bound through `KeyBinding::load`

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
One action list serves macOS, Windows and Linux, but each platform has its own keys for it. GPUI
resolves `secondary-` to Cmd on macOS and Ctrl elsewhere only when it loads a binding for the
running platform: `KeyBinding::new` refuses it. Outside macOS, `cmd` is the Windows or Super key,
so macOS's own bindings (⌘H, ⌥⌘H, ⌘M, ⌃⌘F) mean something else there, and GPUI's Windows backend
panics on Hide Others. Text fields outside macOS take Ctrl+Y for Redo. Browsers go back and
forward with ⌘[ and ⌘] on macOS and Alt with an arrow elsewhere; macOS apps toggle the sidebar
with ⌃⌘S (View > Show Sidebar), editors elsewhere with Ctrl+B. Zoom In is typed with or without
Shift depending on the layout, and from the keypad.

## Decision
- Every shortcut with Cmd or Ctrl is written once with `secondary-` and loaded through `bind`.
- macOS's Hide, Hide Others, Minimize and full-screen keys, and the Hide actions themselves, are
  bound only on macOS; Windows and Linux get F11, F10, the Menu key and Alt with a menu's letter.
- Outside macOS, Ctrl+Y redoes too.
- Back and forward, and the sidebar, take the platform's own keys as above.
- Zoom In is bound to `+`, `=` and Shift+`=`, Zoom Out to `-` and Shift+`-`.
- Undo, Redo, Copy and Paste are bound with no context, so a text field's own bindings win
  inside it; outside one, Undo and Redo reach the page (the analysis board's edits), Paste opens
  a copied game, position or Lichess link, and Copy copies the board's game or position.

## Consequences
A new Cmd-or-Ctrl shortcut goes through `bind`, never `KeyBinding::new`. A macOS-only action must
not be bound or handled on Windows. Binding Undo, Redo, Copy or Paste in a context would take
them from text fields.

## Where
- `apps/gpui/src/menu.rs`: `bind`, `bind_keys`, `handle_actions`
