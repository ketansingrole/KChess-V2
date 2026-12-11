# 0462. A share of a rounded bar rounds itself at the bar's ends

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
GPUI clips a child to its parent's rectangle, not to the parent's rounded corners, so the first
and last shares of a rounded bar drawn square show their corners outside the bar's rounding.

## Decision
`widgets::bar_segment` rounds a share on the left when it is the bar's first and on the right when
it is the bar's last, with a radius the caller gives as the bar's own, less any border. Bars made
of shares build them with it.

## Consequences
A bar's radius or border change must be followed by the radius its callers pass, while GPUI does
not clip children to rounded corners.

## Where
- `crates/kchess-ui/src/widgets/panel.rs`: `bar_segment`
- `crates/kchess-ui/src/widgets/badges.rs`
- `crates/kchess-ui-explorer/src/draw.rs`
- `crates/kchess-page-settings/src/appearance.rs`
