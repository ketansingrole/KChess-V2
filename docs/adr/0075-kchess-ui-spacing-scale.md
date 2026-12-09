# 0075. Space takes a step of one spacing scale

Status: Accepted, 2026-12-09.

## Context
By 2026-12-09 the pages had 1,217 hand-written paddings, margins and gaps in 20 values, 16% of
them off the 4 px grid, and cards and side panels padded by different amounts. Material 3 lays
everything on a 4 dp grid and Fluent 2 gives a spacing ramp: each keeps a page's rhythm by
allowing only a few spaces, chosen by role. Text sizes already take a step of `theme::font`
(#963, the `raw_text_size` lint). The [design guidelines scorecard](../design-guidelines-scorecard.md)
scored visual design 6.5 for the rest.

## Decision
`crates/kchess-ui/src/space.rs` holds every space, by Fluent's spacing ramp names: `HAIRLINE`
1, `XXS` 2, `XS` 4, `S_NUDGE` 6, `S` 8, `M_NUDGE` 10, `M` 12, `L` 16, `XL` 20, `XXL` 24, `XXXL`
32, `XXXXL` 40. From 4 up, every step but the two nudges is on the 4 px grid; the nudges centre a
control's text.

The spaces that sat between two steps moved to the nearer one: 3 → 2, 5 → 4, 14 → 12, 18 → 16, 28
and 30 → 32. Where a padding made up for a border so that two states keep one size (a Settings
option, chosen or not), it says so in its sum (`space::XS + px(1.)`).

`cargo xtask lints` refuses a padding, margin or gap of `px(<number>)` (`literal_spacing`, in
`tooling/xtask/src/gpui_lints.rs`). A space that lines one thing up with another is a named
constant beside its use, worked out from what it lines up with.

## Consequences
A new space is a step here, chosen for a role, not a number at its use.
