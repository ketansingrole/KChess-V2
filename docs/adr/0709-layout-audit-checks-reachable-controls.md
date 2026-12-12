# 0709. The layout audit checks every control a person can reach, at three window sizes

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Every page must stay usable from the smallest window to the default one. WCAG 2.5.8 (Target
Size, Minimum) asks for targets of at least 24 px. A page scrolls only down, never across. A
button or select beside a bar of pills that is not the bar's height looks out of line: History's
Export was 24 px tall beside a 30 px bar.

What the accessibility tree reports is not always what a person can click:

- While Settings' dialog is open, the page under its overlay takes no clicks.
- A notice's own Close button (GPUI Kit's toast, `vendor/gpui-component/src/notification.rs`)
  shows only while the pointer is over the notice, and the notice hides itself; it is not part
  of the page.
- A text field's accessible element is its editor's text line, not the box around it, because
  GPUI Kit marks the frame presentational. Its height is the line's, not the target's.

## Decision
The audit lays out every page at the minimum, a mid and the default window size (`SIZES`) and
checks the controls a person can reach (`reachable_controls`): only the settings dialog's own
while it is open, and never those inside the toast list (`notification-list`). Each control
has an accessible name, lies inside the window across, and overlaps no other control unless one
holds the other.

No control's reach is under 24 px. A control's reach is the smaller of its width and height; a
typed field's (`TYPED_FIELDS`) is its width alone.

A button or select in a row with a bar of pills (centred on the bar's middle, within 2 px, and
within 320 px of it) is the bar's height (`check_rows_beside_pill_bars`). Fields are left out
of that check: their element is their text line, not their box.

## Consequences
A control under 24 px, cut off at the side, unnamed or overlapping another fails the audit at
any of the three sizes. If GPUI Kit starts exposing a field's frame, fields can be measured by
height again; until then a field shorter than 24 px is not caught. A new overlay that blocks the
page must be filtered as the settings dialog is, or its page's controls are reported as
reachable.

## Where
- `apps/gpui/src/e2e/audit.rs`: `reachable_controls`, `TYPED_FIELDS`, `check`,
  `check_rows_beside_pill_bars`
- `apps/gpui/src/e2e/mod.rs`: `SIZES`
