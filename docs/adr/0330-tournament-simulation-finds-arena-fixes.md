# 0330. The tournament simulation finds each arena help-lock fix within its first hundred seeds

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
An arena pairs a player a moment after each game ends, so the next game's start can reach KChess
while the last game is still ending on the board, and Lichess's stream can take a minute to say
she was paired. Four fixes keep engine help locked while she is in an arena and bring every
pairing to the board. With each one taken out, the seeded arena simulation
(`random_arenas_bring_every_pairing_to_the_board`) failed at a measured seed:
- seed 0: help lent while in the arena between games (`OnlineSession::set_arenas`);
- seed 5: help locked after the arena ended unseen, its end never worked out from Lichess's start
  and length;
- seed 8: the same, once the event's details failed to load after joining and were never asked
  again (`Core::learn_end_later`);
- seed 25: a pairing that never reached the board, its start arriving while the last game was still
  ending, with the stream that would have said that game ended down (`OnlineSession::open_queued`).

`Core::learn_end_later` asks the event's details again while the failure is transient (`RETRY`,
`CoreError::is_transient`), and the end it learns replaces the day a joined event is kept for
when its end is unknown. Kept the whole day, an arena that ended unseen locked help that long
(2026-12-03).

## Decision
The simulation plays an arena start to finish on the paused clock, joining, pausing and joining
again, and after every seed checks that each pairing reached the board and was played to its end,
that help was never lent from a join that succeeded until a pause that did, that the finished
event is forgotten once looked up, and that help comes back.

## Consequences
The test tries 10 seeds by default, which catches the first three; the open-queued regression
needs `ITERATIONS=26` or more. A change to the simulation or to `lichess_sim` changes which seed
finds what, so these seeds must be measured again after one.

## Where
- `crates/kchess-core/tests/core/simulation/tournaments.rs`: `random_arenas_bring_every_pairing_to_the_board`, `simulate`
- `crates/kchess-core-lichess/src/lichess/online/session/arenas.rs`: `OnlineSession::set_arenas`
- `crates/kchess-core/src/facade/tournaments.rs`: `Core::learn_end_later`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `OnlineSession::open_queued`
