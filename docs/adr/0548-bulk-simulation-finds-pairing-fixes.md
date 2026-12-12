# 0548. The bulk pairing simulation schedules as the app's page does and finds each pairing fix within its first hundred seeds

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A bulk pairing is scheduled once and makes its games later. When the answer to a schedule is
lost, Lichess may have made the pairing all the same, so scheduling again blindly makes a second
one. The app's bulk pairing page (`crates/kchess-page-tournaments/src/pairings.rs`) reads the time
afresh each time it builds a pairing (`pairing`) and reads the list again after any failure
(`refresh`); the core tells the player, when unsure, that Lichess may have scheduled the games and
to check the list. A game the pairing makes reaches the board by itself when Alice's own event
stream is open, which the app keeps open when she takes challenges; otherwise it shows up with
her games in progress, where she opens it. When the core says the games in progress changed, the
app reads them, and reading them checks every connected account.

With each fix taken out, the seeded bulk pairing simulation
(`random_bulk_pairings_bring_every_game_to_the_board`) failed at a measured seed:
- seed 1: a second pairing made by scheduling again after the answer was lost
  (`Lichess::settle_schedule`);
- seed 37: help locked after a game left and resumed, Bob's account left unchecked though his
  stream was open (`State::others_watched`).

## Decision
Alice, with Bob connected, pairs herself with him now or in up to two minutes, with clocks that
start as the players move or at a time. Each try builds the pairing with the time read again;
after an "unsure" failure she looks at the list, read again until it answers, and takes a pairing
of the two of them as hers. Now and then she cancels it before its time, trying again after a
failure until it is cancelled or Lichess says it is already paired; now and then she starts its
clocks once paired. A task stands in for the app, reading the games in progress whenever the core
says they changed. After every seed: Lichess holds exactly the one pairing she meant; a cancel
that succeeded made no game, even long past its time; a cancel whose answer was lost may have
landed, and then no game is expected; every game the pairing made reached the board, by itself or
opened from her games in progress, and was played to its end and checked as `check_live` checks a
game; and help came back.

## Consequences
The test tries 10 seeds by default, which catches the duplicate pairing; the unchecked-account
regression needs `ITERATIONS=38` or more. A change to the simulation or to `lichess_sim` changes
which seed finds what, so these seeds must be measured again after one. A change to how the
bulk pairing page builds a pairing, recovers from a failure or opens a game must change the
simulation with it.

## Where
- `crates/kchess-core/tests/core/simulation/bulk.rs`: `random_bulk_pairings_bring_every_game_to_the_board`, `simulate`, `read_ongoing_games_on_change`
- `crates/kchess-core-lichess/src/lichess/bulk_pairing.rs`: `Lichess::settle_schedule`
- `crates/kchess-core-lichess/src/lichess/online/session/watchers.rs`: `State::others_watched`
- `crates/kchess-page-tournaments/src/pairings.rs`: `pairing`, `refresh`, `BulkPairings::act`
