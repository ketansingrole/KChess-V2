# Visual design scorecard

How KChess looks, scored 0–10 in each area: the companion to the
[quality-of-life scorecard](quality-of-life-scorecard.md), which scores how convenient it is. The
target is 9.5 in every row. Each score rests on the screenshots of every page and tab in both
appearances (`KCHESS_SCREENSHOTS=<dir> cargo test -p kchess-gpui e2e::screens -- --ignored`, at
1320×1080) and on what the code draws, not on the release notes. Score it again after each change
lands.

The baseline was 2026-12-09, `main` at 64f7556.

| Area | Baseline | Now | Target |
| --- | --- | --- | --- |
| Typography | 7.5 | 9.5 | 9.5 |
| Visual hierarchy | 8 | 9.5 | 9.5 |
| Layout and use of space | 7.5 | 9.5 | 9.5 |
| Spacing and alignment | 8.5 | 9.5 | 9.5 |
| Component consistency | 8 | 9.5 | 9.5 |
| Empty, loading and error states | 8.5 | 9.5 | 9.5 |
| Iconography | 8.5 | 9.5 | 9.5 |
| Color and theming | 9 | 9.5 | 9.5 |
| Board and game visuals | 9 | 9.5 | 9.5 |
| Motion and feedback | 9 | 9.5 | 9.5 |
| Fit at every window size | 9 | 9.5 | 9.5 |

## What holds it up

- One palette of named colors (`--ui-*`) behind GPUI Kit's theme and KChess's own, 24 preset
  themes in light and dark, a High contrast theme at WCAG AAA, and a validated categorical palette
  for charts.
- One corner radius for every box, the board included (`theme::radii`), focus shown as a neutral
  line, and dialogs over a dimmed page.
- The layout audit holds every control at every window size to a name, a 24 px target, the
  window's width and no overlap; GPUI lints hold one icon to one label.
- Progress glides, banners ease in, and Reduce motion stills both.

## What holds each row below 9.5, and the work that raises it

Largest gain first in each row.

### Typography (9.5)

- Kept: the interface font is the system's (San Francisco, Segoe UI, the desktop's on Linux), as
  GPUI Kit draws it, so KChess reads like the rest of the desktop.
- Done: section titles ("Popular", "All openings", "Recent games", a panel's title) are the title
  size, semibold, where they were 14 px medium, a step above the 13 px rows under them.
- Done: one type scale (`theme::font`: caption 11, small 12, body 13, large 14, title 16,
  heading 20, display 28) replaces 430 sizes written out across 134 files. Teams' heading (18 px)
  and Tournaments' (20 px) are one heading; Home's rating (26 px), Practice's score (32 px) and
  Puzzle Rush's (28 px) are one display figure. The `raw_text_size` lint keeps it so.
- Done: a title, heading or figure takes its role (`text_title()`, `text_heading()`,
  `text_display()`…) with one weight, where 36 of them chose medium or semibold page by page; the
  `raw_text_role` lint keeps it so.

### Visual hierarchy (9.5)

- Kept: pages open on their controls with no title; the sidebar marks the page, as a desktop
  app's does.
- Done: a panel's title ("Leaderboard", "Recent games") is the title size and semibold.
- Done: Analysis's Moves and Review tabs draw an empty state, with its icon and title, where
  they showed a line of plain text.

### Layout and use of space (9.5)

- Kept: Following, Database, Insights and Game history draw their empty state at the top of the
  page, where their list comes, so nothing moves when the first item arrives.
- Done: Home's Recent games card is there from the start, saying what it will list, where a third
  of the window beside the board was empty.

### Spacing and alignment (9.5)

- Done (#967): every padding, margin and gap is a step of one spacing scale (`kchess_ui::space`:
  1, 2, 4, 6, 8, 10, 12, 16, 20, 24, 32 and 40 px), and the `literal_spacing` lint keeps it so;
  sections are 12 or 16 px apart where they were 12, 14 or 16.

### Component consistency (9.5)

- Kept: Database's empty state is dashed where every other page's is a card: it is where a PGN
  file is dropped, as the dashed "new" cards are where something is added.
- Done: every first-use empty state has a line under its title.
- Done: a bar of tabs that wraps shares its tabs between its rows: Practice's nine tabs were seven
  and then two stretched across the window, and are five and four.

### Empty, loading and error states (9.5)

- Done: Following's, Insights', Studies', Puzzles' history and Game history's empty states say
  what will appear there.

### Iconography (9.5)

- Done: one icon scale (`theme::icon_size`: 12, 14, 16, 18 for navigation, 20, 24, 28, 48) in
  place of sizes written out; 13 and 22 px icons are 14 and 24. The `raw_icon_size` lint keeps it
  so.
- Done: KChess's own 17 icons are filled outlines, as Fluent's are, where they were strokes;
  `cargo xtask icons --check` refuses a stroked one.

### Color and theming (9.5)

- Done: the chess colors that stay the same in every theme (the evaluation bar, the sides'
  discs, the explorer's result bar, the light square, good and interesting moves, the hint) are
  named once in `theme::chess`; the player line's discs and its avatar's had two whites and two
  blacks, and have one of each.
- Done: every colour is a role or a named chess colour, and the `raw_color` lint refuses one written
  out; tints take one of seven steps and fades one of two (`raw_opacity`); the tournament timeline's
  categories take the categorical palette's dark colours in dark mode; a board badge's mark is
  white or black, whichever reads on it; the explorer's draw share is dark on grey (6.4:1, was
  2.7:1). Floating panels cast one of two shadows, GPUI Kit's own, and a border instead in High
  contrast (`ad_hoc_shadow`, ADR 0085).

### Board and game visuals (9.5)

- Done: the computer's level ("Club Player · ~1500") reads in full beside the board.

### Motion and feedback (9.5)

- Kept: switching tabs and pages swaps their content at once, as native tab views do; progress,
  banners, dialogs and the board's moves are what move.

### Fit at every window size (9.5)

- Done: Puzzles' Practice, Downloaded and Rated read in full in its 300 px panel, without the
  icons that cut them short.

## Progress

| Pull request | Rows it raises |
| --- | --- |
| #963: one type scale and the `raw_text_size` lint; wrapped tab rows shared evenly | Typography, Component consistency |
| #968: empty states for Analysis's tabs, a line under every first-use empty state, Home's Recent games from the start | Visual hierarchy, Layout and use of space, Component consistency, Empty, loading and error states |
| #971: one icon scale and the `raw_icon_size` lint, chess colors named once, labels in full | Iconography, Color and theming, Board and game visuals, Fit at every window size |
| Section titles at the title size; what stays as it is, and why | Typography, Visual hierarchy, Layout and use of space, Component consistency, Motion and feedback |
| #967: one spacing scale and the `literal_spacing` lint | Spacing and alignment |
| Visual design (`wt/visual2`): colour roles, tint and fade steps, two elevation levels, heading roles, outlined icons | Typography, Iconography, Color and theming |
