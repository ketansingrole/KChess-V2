# 0674. A dialog opens centred over the dimmed page, at once from a key, and an error never moves its buttons

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
GPUI Kit's default dialog entrance (`DialogEntrance::SlideDown`) slides the dialog down from the
window's top edge: a long way for something opened many times a day, and slow when a key opened it
(a shortcut, Enter on a focused button, a command from the palette). A dialog over a board or a
list must stand apart from it. The kit keeps a centred dialog centred as it grows, so a line of
error text added above the buttons pushed the button just pressed out from under the pointer.

## Decision
- `open_dialog` and `open_alert_dialog` open every dialog `centered`, over the page dimmed by the
  theme's `OVERLAY`, with the entrance `dialog_entrance` chooses.
- `dialog_entrance` is `DialogEntrance::None` when the last input was the keyboard, and
  `DialogEntrance::FadeSlide` after a pointer: a fade settling from just above its place, over the
  theme's normal motion duration (180 ms) and its enter easing.
- `dialog_footer` puts the error between the leading control and the buttons, in the same row, and
  speaks it as it appears (`live_region`); an error of one line moves nothing.

## Consequences
A dialog opened outside these functions slides down from the top and is not centred. An error
written above the footer's buttons moves them as it appears.

## Where
- `crates/kchess-ui/src/widgets/dialogs.rs`: `dialog_entrance`, `open_dialog`, `open_alert_dialog`, `dialog_footer`
- `crates/kchess-ui/src/theme.rs`: `OVERLAY`
- `vendor/gpui-component/src/dialog/entrance.rs`: `DialogEntrance`
