# 0678. Guess the move's list of database games keeps one height whatever it holds

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The "From your databases" card on Guess the move lists a database's latest games, or a player's,
and the list's contents change under it: games arrive after a load, a search typed in the player
field answers with more or fewer games, and an error, the loading line or the empty-state hint
takes the games' place. A list sized by its contents would move everything under the card each
time.

## Decision
The list is drawn in a nested scroll of a fixed height, `LIST_HEIGHT` (216 px, six rows; the rest
are scrolled to), whatever it holds: games, the loading line, the hint or the error.

## Consequences
Nothing under the card moves as games arrive or a search answers. A change to the row height of
`game_db_list::row` must change `LIST_HEIGHT` with it to keep six rows in view.

## Where
- `crates/kchess-page-practice/src/guess_db.rs`: `LIST_HEIGHT`, `DatabaseFinder::render`
