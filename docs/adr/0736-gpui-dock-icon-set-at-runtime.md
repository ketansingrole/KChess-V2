# 0736. The macOS Dock icon is set at runtime, and other systems take it from the package

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A development build is not a bundle, so macOS has no `.icns` to take an icon from, and a packaged
build shows its `.icns` until the app says otherwise. The icon has a light and a dark tile that
follow the system appearance. Windows and Linux take the icon from the package (the executable's
resources, the desktop entry), so there is nothing to set at runtime.

## Decision
On macOS, `apply` sets the application icon image from the tile `cargo xtask app-icon` writes, for
the system's appearance, and only when it differs from the one shown. Elsewhere the setter does
nothing and reports success.

## Consequences
The Dock icon follows the appearance only while the app runs: `apply` is called at start and
whenever a window's appearance changes.

## Where
- `apps/gpui/src/dock_icon.rs`: `apply`, `set`
