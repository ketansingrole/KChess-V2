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
| Board interaction | 8.5 | 9.5 | 9.5 |
| Moves and navigation | 8 | 9.5 | 9.5 |
| Keyboard coverage | 7 | 9.5 | 9.5 |
| Undo and recovery | 8 | 9.5 | 9.5 |
| Remembering where you were | 7 | 9.5 | 9.5 |
| Discoverability | 7.5 | 9.5 | 9.5 |
| Feedback and status | 8 | 9.5 | 9.5 |
| Accessibility and comfort | 7.5 | 9.5 | 9.5 |
| Managing games and data | 7.5 | 9.5 | 9.5 |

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

### Board interaction (9.5)

- Done: Coordinates can name every square, as Lichess's "on every square" does; arrows and
  circles drawn in analysis belong to their move, are saved in its comment as `[%cal]`/`[%csl]`,
  and a study's drawings are drawn; Settings › Gameplay confirms every online move, or only
  correspondence moves, or none, as Lichess's setting does.

### Moves and navigation (9.5)

- Done: right-click a move in Computer, Over the board, Online or a replayed game to copy the
  position after it or analyse from there; Puzzles step with ↑ ↓ too;
  the analysis board's Promote variation moves a line up one level.

### Keyboard coverage (9.5)

- Done: M turns game sounds off and on; Flip Board, Zen Mode and Game Sounds are in the View
  menu; ⌘1…⌘9 open the sidebar's pages; H, S and A on Puzzles; N and ⇧N step through the
  review's inaccuracies, mistakes and blunders; 1 … 6 mark the move shown ! ? !! ?? !? ?!;
  S switches sides against the computer; the board editor picks its pieces and tools by key.

### Undo and recovery (9.5)

- Done: deleting games from a database has Undo on its notice; Online's Offer draw asks
  first, as Resign does; a takeback against the computer or over the board is redone with ⇧⌘Z or Redo; Clear
  all notifications asks first.

### Remembering where you were (9.5)

- Done: a start opens the page you left (Settings and Home aside); Your games keeps its source
  and filter; the Database keeps its search filters; Settings opens on the category last shown.

### Discoverability (9.5)

- Done: Go and Help menus; Quick Pick zooms, goes full screen, opens the notifications, turns
  sounds off, marks notifications read, checks for updates and chooses any board or piece set
  by name; the bell and the icon-only buttons on Database, History and Settings have tooltips.

### Feedback and status (9.5)

- Done: a database's failed load offers Try again, and finding no games offers Clear filters
  (or says the database is empty); Online copies a finished game's PGN and Puzzles the FEN
  shown, and every copy, History's clock summary too, says so in a notice.

### Accessibility and comfort (9.5)

- Done: a High contrast theme, whose text meets WCAG AAA (7:1) in light and dark; Settings ›
  Appearance › Reduce motion stills pieces and panels whatever the system says.

### Managing games and data (9.5)

- Done: every saved file's notice offers Show in folder; History lists oldest first, keeps
  to today, the past week, month or year, and deletes the games listed together with Undo;
  Settings › Storage backs every setting up to a file and restores it.

## Progress

| Pull request | Rows it raises |
| --- | --- |
| #953: game sounds key, View, Go and Help menus, ⌘1…⌘9, Puzzles and review keys, redo, the page left, Online's Copy PGN, tooltips, a database's empty and failed states | Keyboard coverage, Moves and navigation, Undo and recovery, Remembering where you were, Discoverability, Feedback and status |
| History's tab kept, Quick Pick's window commands, High contrast, Reduce motion, Puzzles' Copy FEN, the move list's menu, Settings' category and the Database's filters kept | Remembering where you were, Discoverability, Accessibility and comfort, Moves and navigation, Feedback and status |
| Coordinates on every square, drawings saved per move, Offer draw asks first, database delete Undo, History order and period | Board interaction, Undo and recovery, Managing games and data |
| Settings backup and restore, confirm every online move | Managing games and data, Board interaction |
