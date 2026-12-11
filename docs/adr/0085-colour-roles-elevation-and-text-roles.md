# 0085. Colours, shadows and heading weights come from the theme

Status: Accepted, 2026-12-10.

## Context
On 2026-12-09 the [design guidelines scorecard](../design-guidelines-scorecard.md) scored visual
design 6.5. The type, spacing, radius and icon scales had landed
([0075](0075-kchess-ui-spacing-scale.md), #963, #974), but colours, shadows and heading weights had
no scale:

- 48 calls of `rgb(…)`, `rgba(…)`, `hsla(…)`, `white()` or `from_rgba8(…)` outside the theme,
  and 36 colours written as numbers: the board's marks, the eval bar, the review chart, move
  classifications, medals, the tournament timeline's categories, the explorer's result bar, the
  GIF export and two popups' shadows. Some named a constant in `theme::chess`, but as a number each
  page turned into a colour itself, so nothing kept a page from writing its own.
- 15 different tint strengths (4, 10, 12, 14, 15, 16, 18, 22, 24, 26, 30, 40, 50, 55, 60%).
- Six shadows drawn by hand, each its own depth (Tailwind's `shadow-md` and `shadow-lg`, two
  written out), and the same in High contrast.
- A title or heading at one size took medium or semibold weight depending on the page.

Apple's HIG, Material 3 and Fluent 2 each give colour by role, elevation as a few levels, and a type
ramp whose steps carry their weight.

## Decision
**Colour.** A colour is a role. The interface's roles are `Palette`'s, resolved per theme in light,
dark and High contrast. Colours that belong to chess rather than to the interface, the same in
every theme as Lichess draws them (the board's marks and arrows, the eval bar, the sides' discs, the
explorer's result bar, move classifications, the promotion picker, the check glow), are functions
of `crates/kchess-ui/src/theme/chess.rs` returning a colour, named for what they show. A colour that
is data, a board look's squares from `looks.json` or a theme's swatch, becomes a colour through
`theme::data_color`. The medals and a book's paper are `theme::medal` and `theme::paper`. The
tournament timeline's four categories take slots of the validated categorical palette, which has a
light and a dark version, where they were four fixed colours.

The explorer's bar keeps white, grey and black rather than the theme's win and loss: it shows how
games from the position ended for White and for Black, not whether the player won. Its draw share
was white on grey (2.7:1) and is dark on grey (6.4:1); a test holds each share's text to 4.5:1 on
its fill, and a badge's white mark to 3:1 on each badge colour.

A badge on the board (a move's classification, a glyph, the novelty's N, checkmate's #) takes a
white or a black mark, whichever reads better on its colour (`chess::badge_text`), where every
badge's mark was white: a mistake's orange carried it at 2.8:1. A test holds every badge colour,
light and dark, to 4.5:1.

**Tints and fades.** `theme::tint` takes one of seven `Tint` steps (wash 4%, faint 10%, light 16%,
soft 24%, medium 32%, strong 40%, heavy 60%) in place of a percentage. Each strength moved to the
nearest step. An element fades by `theme::fade` (subdued 75%, disabled 50%), where disabled rows
and cards were 40, 42, 55 or 60%; the board's own fades, Chessground's (a ghost piece, a captured
piece, a coordinate), are named in `theme::chess::fade`.

**Elevation.** `crates/kchess-ui/src/theme/elevation.rs` has two levels. `Elevation::Raised` is what
GPUI Kit's popovers, menus and selects cast, for a surface that floats over the page it belongs to:
the engine line's board preview, the player search's results, the book pager, the swipe arrow.
`Elevation::Overlay` is what the kit's toasts cast, for a panel that stays over the page while the
player works beside it: Quick Pick and the online chat. Both use the kit's own ink (10% black) and
its halved blur radii, so KChess's surfaces and the kit's agree. `.elevate(level, palette)` draws
the shadow, and in High contrast draws no shadow but a 1 px border in the text colour, as Windows'
contrast themes and macOS's Increase contrast do. `ring` and `inner_edge` draw the focus ring, a
pressed picture's ring and a chosen pill's edge, which are outlines, not elevation.

GPUI Kit's popovers, menus, dialogs, toasts and tooltips keep their own shadows: the kit draws them
whatever its theme's `shadow` says, and they are the levels above. `"shadow": false` stays, so the
kit's buttons are flat, as macOS's and Windows' are. In High contrast the kit's surfaces keep their
shadow and their hairline ring, which is the text colour at 10%; KChess cannot change the kit's
drawing from its theme.

**Heading weights.** `theme::font::TextRole` gives each role its size and weight together:
`text_title()` and `text_heading()` are semibold, `text_display()`, `text_hero()` and `text_giant()`
(ratings, scores, a square's name) are medium. A title reads as every other title.

**Icons.** KChess's own icons (`tooling/xtask/icons`) are filled outlines, as Fluent's are, where
they were strokes. They draw the same; the drawings are the same kind as the rest of the set.

**Lints.** `cargo xtask lints` (`tooling/xtask/src/gpui_lints.rs`) refuses, outside
`crates/kchess-ui/src/theme.rs` and `crates/kchess-ui/src/theme/`:

- `raw_color`: a call to `rgb`, `rgba`, `hsla`, `hsl` or `from_rgba8`, `white()` or `black()`,
  and `data_color` given a number;
- `ad_hoc_shadow`: a `BoxShadow` written out and a shadow picked by size (`shadow_md()` and the
  rest);
- `raw_text_role`: a title, heading or figure size given a weight of its own;
- `raw_opacity`: an opacity written as a number between 0 and 1.

`cargo xtask icons --check` refuses a stroked drawing among KChess's own icons.

## Consequences
A new colour is a role or a named chess colour in the theme, a new shadow is one of the two levels,
a new fade is a step, and a new heading takes its role. A colour the theme does not have yet is added there, with the
light, dark and High contrast reading it needs.

## Where
- `crates/kchess-ui/src/theme.rs`: `judgment_color` (a review judgment's colour, inaccuracy,
  mistake or blunder, light and dark, as Lichess draws it), `CATEGORICAL_LIGHT`,
  `CATEGORICAL_DARK` and `categorical` (the validated categorical palette, light and dark: colours
  that stay apart from one another for a chart's series or the parts of a whole, the same in
  every theme), `tint`, `Tint`, `fade`, `data_color`, `paper`, `medal`, `Palette`
