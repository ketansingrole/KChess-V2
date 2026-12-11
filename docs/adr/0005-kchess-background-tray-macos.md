# 0005. The macOS menu bar item shows an 18-point template image and its own enabled states

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The menu bar tints a template image (black on transparent) for its light, dark and highlighted
looks; 18 points is the menu bar's own size for an icon. AppKit otherwise enables menu entries by
validating their target.

## Decision
The item is an `NSStatusItem` whose button shows `Icon::template_png` as a template at 18x18 and
whose `NSMenu` opens on a click. Each entry's action is one method of a small target object, which
reports the entry's tag. `setAutoenablesItems(false)`: entries are enabled as the items say.

## Consequences
The macOS icon asset must be a template image.

## Where
- `crates/kchess-background/src/tray/macos.rs`: module docs
- `crates/kchess-background/src/tray/macos.rs`: `Tray::new`
- `crates/kchess-background/src/tray/macos.rs`: `Tray::menu`
- `crates/kchess-background/src/tray/mod.rs`: `Icon::template_png`
- `tooling/xtask/src/app_icon.rs`: `menu_bar_template`
