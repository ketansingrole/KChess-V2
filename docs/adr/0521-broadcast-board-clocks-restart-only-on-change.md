# 0521. A broadcast board's clock restarts only when its position, clocks or state change

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's broadcast PGN feed sends a game's PGN again even when nothing a viewer sees has
changed. The Watch page counts the side to move's clock down locally from the moment an update
arrived (`Clocks::remaining`), so restarting that moment on every repeated PGN would put a
running clock back to the time in the PGN, over and over.

## Decision
`Broadcasts::update` replaces a board's `Clocks` (and drops its preview) only when the board is
new or its FEN, either clock or `ongoing` differs from what it showed; a repeated PGN keeps the
clock counting down. A board runs its clock only while the game is ongoing, has moves and the
round has not ended; the round's end pauses every clock where it stood.

## Consequences
A change to which fields restart the clock must keep a repeated PGN from resetting a running
clock. A clock Lichess corrects without changing the position, clocks or state is not picked up
until one of them changes.

## Where
- `crates/kchess-page-watch/src/broadcasts.rs`: `Broadcasts::update`, `Clocks`, `Clocks::remaining`, `Clocks::pause`
