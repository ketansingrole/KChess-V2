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
| Typography | 7.5 | 9 | 9.5 |
| Visual hierarchy | 8 | 8.5 | 9.5 |
| Layout and use of space | 7.5 | 8.5 | 9.5 |
| Spacing and alignment | 8.5 | 8.5 | 9.5 |
| Component consistency | 8 | 9 | 9.5 |
| Empty, loading and error states | 8.5 | 9.5 | 9.5 |
| Iconography | 8.5 | 8.5 | 9.5 |
| Color and theming | 9 | 9 | 9.5 |
| Board and game visuals | 9 | 9 | 9.5 |
| Motion and feedback | 9 | 9 | 9.5 |
| Fit at every window size | 9 | 9 | 9.5 |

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

### Typography (9)

- The interface font is the system's: Inter's metrics are assumed by the UI's sizes, but Linux
  and Windows draw DejaVu Sans or Segoe UI.
- Section labels ("Popular", "All openings", "Famous games", "Mode") are body text, the same size
  and weight as the rows under them.
- Done: one type scale (`theme::font`: caption 11, small 12, body 13, large 14, title 16,
  heading 20, display 28) replaces 430 sizes written out across 134 files. Teams' heading (18 px)
  and Tournaments' (20 px) are one heading; Home's rating (26 px), Practice's score (32 px) and
  Puzzle Rush's (28 px) are one display figure. The `raw_text_size` lint keeps it so.

### Visual hierarchy (8.5)

- Pages open on their controls with no title, and a panel's title ("Leaderboard", "Moves", "Your
  move") is the size of its rows.
- Done: Analysis's Moves and Review tabs draw an empty state, with its icon and title, where
  they showed a line of plain text.

### Layout and use of space (8.5)

- Following, Database, Insights and Game history show a single strip at the top of an empty page
  before there is anything in them.
- Done: Home's Recent games card is there from the start, saying what it will list, where a third
  of the window beside the board was empty.

### Spacing and alignment (8.5)

- Sections are 12, 14 or 16 px apart from page to page; a few paddings are off the 4 px grid (3,
  5, 10, 14, 18, 22, 30 px).

### Component consistency (9)

- Database's empty state is dashed, every other page's a card.
- Done: every first-use empty state has a line under its title.
- Done: a bar of tabs that wraps shares its tabs between its rows: Practice's nine tabs were seven
  and then two stretched across the window, and are five and four.

### Empty, loading and error states (9.5)

- Done: Following's, Insights', Studies', Puzzles' history and Game history's empty states say
  what will appear there.

### Iconography (8.5)

- Icons are drawn at nine sizes (10 to 28 px), 13 and 18 px among them beside 12, 14, 16 and 20.

### Color and theming (9)

- 25 colors are written out in the board, engine, chart and player widgets rather than named in
  the palette.

### Board and game visuals (9)

- The computer's level reads "Club Player · ~1…", cut short with room to spare beside it.

### Motion and feedback (9)

- Switching tabs and pages swaps their content with no transition.

### Fit at every window size (9)

- Puzzles' three mode segments are cut short to a few letters each in its 300 px panel.

## Progress

| Pull request | Rows it raises |
| --- | --- |
| #963: one type scale and the `raw_text_size` lint; wrapped tab rows shared evenly | Typography, Component consistency |
| Empty states for Analysis's tabs, a line under every first-use empty state, Home's Recent games from the start | Visual hierarchy, Layout and use of space, Component consistency, Empty, loading and error states |
