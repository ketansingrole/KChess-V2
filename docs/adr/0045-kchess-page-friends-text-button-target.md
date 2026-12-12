# 0045. A text button is at least a 24 px target

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
WCAG 2.5.8 (Target Size, Minimum) asks for targets at least 24 px.

A small text button's text alone is not a 24 px target, so `text_button` keeps the `min_h` even
at `xsmall`.

## Decision
`widgets::text_button` sets `min_h(px(24.))`, and the timeline's retry button, a text button, is tested to be at least 24 px tall.

A switch is made `.large()`, a 24 px target, and its label beside it toggles it too and names it
for a screen reader (`accessibility_label`).

The small links under the version in Settings → Updates (About's links, and the updater's What's
new and Release notes) keep `min_h(px(24.))`, the 24 px target every control has.

## Consequences
A change to text buttons must keep the 24 px minimum.

## Where
- `crates/kchess-page-friends/src/tests.rs`: `a_failed_timeline_can_be_tried_again`
- `crates/kchess-ui-board/src/engine_view.rs`: `TARGET`
- `crates/kchess-ui/src/widgets/panel.rs`: `text_button`
- `crates/kchess-ui-board/src/widgets/setting_rows.rs`: `switch_parts`
- `crates/kchess-page-settings/src/updates.rs`: `link`
