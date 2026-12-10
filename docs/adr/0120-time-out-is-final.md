# 0120. A time-out in a computer game is final and cannot be taken back

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A takeback after the player's flag fell used to clear the flag but leave the flagged side's clock
at 0 ms. The game went on, and the player lost on time again with their next move. Lichess
treats a time-out as final.

## Decision
`ComputerGame::takeback` does nothing once a side has flagged. As on Lichess, a time-out ends
the game for good.

## Consequences
A change to takebacks must keep refusing them after a flag; allowing one would also need the
flagged side's time restored, which the game does not record.

## Where
- `crates/kchess-domain/src/games/computer.rs`: `ComputerGame::takeback`, test `a_time_out_is_not_taken_back`
