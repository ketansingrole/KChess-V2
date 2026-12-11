# 0463. Placeholders on a card take a step up in dark

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The kit's skeleton is drawn in the accented background. In light that is one step from a card's
background; in dark it is too close to it, and placeholder bars on a card all but vanished.

## Decision
`placeholder_color` takes `palette.border_accented` in dark and `palette.accented` in light, and
every placeholder on a card (`loading_rows`, `loading_cards`) is drawn in it, the lower line of a
placeholder row a heavy tint of it.

## Consequences
A change to the palette's dark steps or to the kit's skeleton must keep placeholders visible on a
card in both themes.

## Where
- `crates/kchess-ui/src/widgets/panel.rs`: `placeholder_color`, `placeholder_rows`, `loading_rows`, `loading_cards`
