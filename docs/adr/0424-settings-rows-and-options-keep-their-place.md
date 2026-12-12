# 0424. Settings switches stay beside their title, and a chosen option keeps its size and corners

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
In a narrow window a setting row puts its control under its title, but a switch is small enough
to stay beside its title in the narrowest window. A picker option (a piece set, a board) shows a
picture inside a border and padding; the chosen one has a 2 px border instead of 1 px. With the
same padding the chosen option was 2 px larger than the others, and choosing one nudged the grid
under the pointer. A setting row's reset button appears while the setting differs from its
default, under the pointer that just changed it.

## Decision
`Rows::switch` always lays its row out side by side, whatever `Rows::narrow` says. An option's
picture sits `OPTION_INSET` in from its top and sides; the border is taken out of that padding,
so a chosen option is the size of the others and its picture stays where it was. The option is
rounded to `radii::BOX` and its picture to `radii::SMALL`, which is `radii::BOX` less
`OPTION_INSET`, so the two corners stay concentric. A resettable row ends in `setting_reset`, a 24 px slot kept
empty while the setting is at its default, so the control beside it does not move when the reset
button appears.

## Consequences
A change to the border width of an option must change its padding by the same amount. Changing
`OPTION_INSET`, `radii::BOX` or `radii::SMALL` must keep `radii::BOX - OPTION_INSET == radii::SMALL`,
and the picture width (`picture_width`) follows `OPTION_INSET`.

## Where
- `crates/kchess-page-settings/src/rows.rs`: `OPTION_INSET`, `option`, `Rows::switch`
- `crates/kchess-page-settings/src/appearance.rs`: `picture_width`
- `crates/kchess-ui/src/theme.rs`: `radii`
- `crates/kchess-ui-board/src/widgets/setting_rows.rs`: `setting_reset`, `resettable_row`
