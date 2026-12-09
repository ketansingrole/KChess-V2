# 0075. Text takes a step of one type scale and space a step of one spacing scale

Status: Accepted, 2026-12-09.

## Context
By 2026-12-09 the pages had 433 hand-written text sizes in 14 values and 1,217 hand-written
paddings, margins and gaps in 20 values, 16% of them off the 4 px grid. One widget file drew two
kinds of status line at two sizes. Apple's HIG gives macOS a fixed set of text styles, Material 3
a type scale and a 4 dp grid, Fluent 2 a type ramp and a spacing ramp: each keeps hierarchy
readable by allowing only a few sizes, chosen by role. The
[design guidelines scorecard](../design-guidelines-scorecard.md) scored visual design 6.5 for it.

## Decision
`crates/kchess-ui/src/type_scale.rs` holds every text size, named by role:

| Step | Size | For | macOS text style |
|---|---|---|---|
| `MICRO` | 10 | counts in a badge that hugs a piece | Caption 2 |
| `CAPTION` | 11 | keys, badges, table headers, timestamps | Subheadline |
| `CALLOUT` | 12 | hints, captions, secondary lines, loading text | Callout |
| `BODY` | 13 | rows, moves, messages, controls | Body |
| `HEADLINE` | 14 | a card's or a section's title | Headline |
| `TITLE3` | 16 | a page's or a dialog's title, an empty state's title | Title 3 |
| `TITLE2` | 20 | the figure a tile is for, a title over a whole page | Title 2 |
| `TITLE1` | 28 | a page's headline figure (a run's score, a rating) | Title 1 / Large Title |
| `DISPLAY` | 36 | a drill's result, read from across the room | — |
| `HERO` | 72 | the one square a drill asks about | — |

`crates/kchess-ui/src/space.rs` holds every space, by Fluent's spacing ramp names: `HAIRLINE`
1, `XXS` 2, `XS` 4, `S_NUDGE` 6, `S` 8, `M_NUDGE` 10, `M` 12, `L` 16, `XL` 20, `XXL` 24, `XXXL`
32, `XXXXL` 40. From 4 up, every step but the two nudges is on the 4 px grid; the nudges centre a
control's text.

The sizes and spaces that sat between two steps moved to the nearer one: text 15 → 16, 18 → 20,
26 and 32 → 28; space 3 → 2, 5 → 4, 14 → 12, 18 → 16, 28 and 30 → 32.

`cargo xtask lints` refuses `text_size(px(<number>))` (`literal_text_size`) and a padding,
margin or gap of `px(<number>)` (`literal_spacing`), in `tooling/xtask/src/gpui_lints.rs`. A size
worked out from something drawn (`px(cell * 0.4)`, a board's coordinates) is not a number and is
left alone; a space that lines one thing up with another is a named constant beside its use.

## Consequences
A new size or space is a new step here, chosen for a role, not a number at its use. Sizes kept in a
widget's own constants (a pill's text) take a step too.
