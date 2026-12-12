# 0464. Every box takes one of Lichess's two corner radii, and nested corners stay concentric

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess rounds its boxes by `$box-radius-size` at its default roundness. Where neighbouring
surfaces each choose their own corner, they disagree, and a box drawn a few pixels inside or
outside another (a frame, a border's inner edge) looks wrong when its corner does not follow the
gap.

## Decision
`theme::radii` holds two radii, Lichess's: `BOX` (8 px, its `$box-radius-size`) and `SMALL`
(4 px, half of it). `SMALL` rounds small things: moves in the tree, badges, swatches, chips and
bar ends. `BOX` rounds everything else: buttons, tabs, inputs, rows, menus, tooltips, dialogs,
cards and panels, and it is GPUI Kit's `radius` and `radius.lg` (see `kit_config`). The board
takes `BOARD`, which is `BOX`, so it is rounded as every box is and its corner squares stay inside
the board's corners. A box hugging another a few pixels out or in adds or takes that gap from its
radius, so the two corners stay concentric. A corner rounded by a literal `px(…)` size rather
than `radii` is refused across the app's sources; the one exception is Settings' theme preview
(`theme_preview`), a scale model of a page, which rounds its own.

The theme preview shows each app theme as a small picture beside the piece-set and board pictures:
the theme's background, a raised card, its text and its primary color. The theme's radii are sized
for a full page, so taken as they are the card and lines inside a picture a fraction of a page's
size would be rounded far more than the page they stand for. `theme_preview` rounds its frame with
`radii::SMALL`, as the piece and board pictures are rounded, so all the pictures line up; inside
the frame the card and its lines take fixed corners scaled down with them (`px(2.)`), not values
from `radii`.

## Consequences
A new box takes `radii::BOX` or `radii::SMALL`, not a radius of its own. Changing either changes
every surface at once, GPUI Kit's controls included; a box nested in another must change its
radius with its gap.

A change to the radii changes the theme preview's frame but not the model inside it; a new element
in the model takes a corner scaled to the model, not one from `radii`.

## Where
- `crates/kchess-ui/src/theme.rs`: `radii`, `kit_config`
- `crates/kchess-ui-board/src/board/state.rs`: the board's `corners`
- `crates/kchess-page-settings/src/appearance.rs`: `theme_preview`
- `tooling/xtask/src/boundaries/look.rs`: `stray_corners`, `every_corner_in_the_app_comes_from_the_radius_scale`
