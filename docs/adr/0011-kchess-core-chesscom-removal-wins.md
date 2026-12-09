# 0011. Removing a Chess.com player wins over an add or sync in flight

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
An add looks the player up on Chess.com before storing them, and a sync runs for minutes. A removal while the add was still looking the player up was undone when the lookup answered: the add stored the player again and synced their games, so the removed player came back (seen on Windows CI, where the add was slow enough to be overtaken).

## Decision
Each player has an epoch in `Chesscom::epochs`, bumped by a removal, so an add or sync that started before stops and writes nothing after. `add` reads `current` once the database admits its write, so a removal is either before it (no add) or after it (the removal deletes the player). The player stays added when their games cannot be read yet (Sync tries again), and the player synced is the one just added, never a re-read list a removal has changed since. `sync` takes the epochs before the players are read, so a removal after that stops that player's sync.

## Consequences
Every store write of an add or sync goes through `write_admitted` with the `current` check. Epochs must be snapshotted before the work they guard starts.

## Where
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::epochs`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::add`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::sync`
- `crates/kchess-core-chesscom/tests/chesscom/chesscom_sync.rs`: `removing_a_player_while_they_are_looked_up_does_not_add_them_back`
