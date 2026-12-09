# Quality-of-life scorecard

How convenient KChess is for the person using it, scored 0–10 in each area. The target is 9.5
in every row. As with the [architecture scorecard](architecture-scorecard.md), each score rests
on what the code does (not on the release notes), and the work that raises it is listed under
it. Score it again after each change lands.

The baseline was 2026-12-09, `main` at 9253dc0. Two reviews were run independently, one on the
boards and play pages (`kchess-ui-board`, Analysis, Computer, Over the board, Online, Puzzles,
Practice, the editor) and one on the shell and the pages around it (`apps/gpui`, Settings,
Home, History, Database, `kchess-ui`, `kchess-ui-nav`).

| Area | Baseline | Now | Target |
| --- | --- | --- | --- |
| Board interaction | 8.5 | 8.5 | 9.5 |
| Moves and navigation | 8 | 8 | 9.5 |
| Keyboard coverage | 7 | 7.5 | 9.5 |
| Undo and recovery | 8 | 8 | 9.5 |
| Remembering where you were | 7 | 7 | 9.5 |
| Discoverability | 7.5 | 8 | 9.5 |
| Feedback and status | 8 | 8.5 | 9.5 |
| Accessibility and comfort | 7.5 | 7.5 | 9.5 |
| Managing games and data | 7.5 | 7.5 | 9.5 |

## What holds it up

- The board follows Chessground: drag or click, premoves and a premove queue, promotion asked
  or automatic, drawn arrows and circles in four brushes, legal-move dots, highlights,
  coordinates in or out, themes, blindfold, a resizable board, and full keyboard play after Tab.
- Every game page steps through moves with the arrows, Home/End and the wheel; the analysis
  board has variations, comments, glyphs, Make main line, Delete from here, and copies a FEN, a
  line or the PGN.
- The window's place and size, the sidebar, interface zoom, Quick Pick's recent commands and
  many pages' tabs and choices are remembered.
- Quick Pick (⌘K) reaches pages, page actions and settings with their keys shown; the shortcut
  list opens on ⌘/ or ?.
- Destructive actions ask first (resign, new game, deleting databases and games, clearing
  scores), deleting a History game and changing any setting offer Undo, and every failed load
  that can be tried again says so.
- Interface size from 50% to 300%, light and dark themes, the system's reduced motion, focus
  rings, screen-reader labels and live regions, zen mode.

## What holds each row below 9.5, and the work that raises it

Largest gain first in each row.

### Board interaction (8.5)

- Arrows drawn on one position stay when the analysis board steps to another; a study's
  `[%cal]`/`[%csl]` drawings are kept in comments but never drawn, and your own are not saved
  with the move.
- Move confirmation is offered for correspondence only (Lichess: never, correspondence,
  always).
- No coordinates on every square.

### Moves and navigation (8)

- The game pages' move lists (Computer, Over the board, Online, History) have no menu: no Copy
  FEN at a move, no Analyse from here.
- Puzzles step with ← → Home End but not ↑ ↓, as the game pages do.
- The analysis board has Make main line but not Promote variation one level.

### Keyboard coverage (7.5)

- Puzzles: Hint, Solution and Analyse are buttons only.
- Analysis: the review's next inaccuracy, mistake or blunder is click-only; no keys for move
  glyphs.
- No key goes to a page (⌘1…⌘9).
- Computer and Over the board: no key to resign, start a new game or switch sides; the editor
  has no keys for its tools.
- Done: M turns game sounds off and on; Flip Board, Zen Mode and Game Sounds are in the View
  menu.

### Undo and recovery (8)

- A takeback against the computer or over the board cannot be redone.
- Online: Offer draw goes at once, with no second click as on Lichess.
- Clearing the notifications cannot be undone; deleting games from a database asks first but
  has no Undo, unlike History.

### Remembering where you were (7)

- Every start opens Home, not the page you left.
- History's source and filter, the database's search filters and Settings' category are
  forgotten on restart.

### Discoverability (8)

- No Go or Help menu; Quick Pick has no zoom, full-screen or check-for-updates commands, and no
  board or piece theme choices.
- Icon-only buttons on Database, History and Settings say what they do to a screen reader but
  have no tooltip.
- Done: the bell's tooltip names its key (⇧⌘N).

### Feedback and status (8.5)

- Some copies say so in the page rather than as a notice (History's clock summary).
- Done: a database's failed load offers Try again, and finding no games offers Clear filters
  (or says the database is empty).

### Accessibility and comfort (7.5)

- No high-contrast theme.
- Reduced motion follows the system only; there is no setting of its own.
- Home's icon buttons have no labels.

### Managing games and data (7.5)

- History has no multi-select (Database has), no sort and no date range.
- Settings and view preferences cannot be backed up to a file and restored.
- An exported file offers no Show in folder.

## Progress

| Pull request | Rows it raises |
| --- | --- |
| Game sounds key, board items in the View menu, the bell's key, a database's empty and failed states | Keyboard coverage, Discoverability, Feedback and status |
