# 0213. Auto interface size follows the system's text size

Status: Accepted, 2026-12-10.

## Context
Windows (Settings › Accessibility › Text size) and GNOME (Large Text, `text-scaling-factor`) let
a person ask every app for larger text. GPUI reads neither, so KChess drew its text at the size
it was designed for whatever the person had asked. Apple's guidelines ask apps to honour the
system's text size, and WCAG 1.4.4 asks for text that grows without loss of content. KChess's one
way to grow text without clipping is the interface size, which scales the whole window together.

## Decision
- `kchess_ui::text_scale` reads the system's text size: `TextScaleFactor` under
  `HKCU\Software\Microsoft\Accessibility` on Windows, `org.gnome.desktop.interface
  text-scaling-factor` through `gsettings` on Linux. It is read at launch and each time the window
  is activated, as the high-contrast setting is; a test harness never reads it.
- Auto multiplies the size it picks for the display by it and takes the largest step under the
  result (`interface_zoom::auto_percent`), still held to the largest step whose smallest window
  fits the display. A size the person chose is kept as chosen.
- macOS offers apps no system-wide text size to read, so there Auto follows the display alone.

## Consequences
Larger text makes the whole interface larger, controls included, as a browser's zoom does; the
page lays out by its size class as at any other interface size.

## Where
- `crates/kchess-ui/src/text_scale.rs`
- `crates/kchess-ui-nav/src/interface_zoom.rs`: `auto_percent`, `auto_for`
- `apps/gpui/src/shell.rs`: `follow_window`
