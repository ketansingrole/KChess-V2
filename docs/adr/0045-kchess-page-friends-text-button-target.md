# 0045. A text button is at least a 24 px target

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
WCAG 2.5.8 (Target Size, Minimum) asks for targets at least 24 px.

## Decision
`widgets::text_button` sets `min_h(px(24.))`, and the timeline's retry button, a text button, is tested to be at least 24 px tall.

## Consequences
A change to text buttons must keep the 24 px minimum.

## Where
- `crates/kchess-page-friends/src/tests.rs`: `a_failed_timeline_can_be_tried_again`
- `crates/kchess-ui-board/src/engine_view.rs`: `TARGET`
