# 0630. The palette reads the page's commands each time it shows its results, and keeps the rest while choosing

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The palette's results are made from many lists: the places, play, app, settings and player
commands, help, and what a pasted text opens. Making them on every keypress or arrow press is
wasted work while the query stays the same. A page's own commands, though, may follow any model
the page holds (the analysis board's study bar), so a copy kept since the query was typed can be
out of date. The palette is drawn again whenever a model it read while drawing changes.

## Decision
- `make` builds a `Made` from the query with everything but the page's commands, and the palette
  keeps it until the query, or what it reads, changes. `Made::shown` reads the page's commands
  (`page_commands`) each time it is drawn, so they are never out of date.
- A pasted text is read once per text (`pasted_commands` keeps the last in `Pasted`).
- In a typed search, each list carries its place among those searched (`Group::at`): places 0,
  the page's commands 1 (added in `Made::shown`), play 2, commands 3, settings 4, players 5,
  help 6. Results sort by score, and equal scores keep that order, so the page's commands follow
  the places.
- A pasted position or game link is what was meant: its group comes before every scored result.
- Each command shows once, in the first group that has it (`once_each`): a page's own command
  can also be a setting (Zen mode).
- Stockfish at a level as Black or a random side is `Kind::OtherSide`: the unsearched list shows
  each level once, as White, and the other sides only in a search; `make` leaves `Kind::OtherSide`
  out of the unsearched list.
- The palette makes its `Made` in `make_results`, called when the query, `open` or what the
  results read changes, never while drawing, so choosing among them with the keys or the pointer
  makes nothing again. While open it watches what the results read (`watch`): the settings, the
  accounts, the online game and the shell. It does not watch the shortcuts shown beside the
  results or the recent entries: those change only away from the palette, which closes it.
  Closed, it holds no results and watches nothing.

## Consequences
A new list in the search takes its own place number and leaves 1 to the page's commands. Moving
the page's commands into `make` would show stale study-bar commands.

## Where
- `apps/gpui/src/palette/made.rs`: `Made`, `Made::shown`, `make`, `pasted_commands`, `Pasted`
- `apps/gpui/src/palette/command.rs`: `Group::at`, `once_each`, `Kind`
- `apps/gpui/src/palette/view.rs`: `CommandPalette::made`, `CommandPalette::watching`, `make_results`, `watch`
