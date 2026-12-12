# 0615. A bulk pairing is scheduled once with its players' own logins, and a lost answer is settled from the account's pairings

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's bulk pairings (`/api/bulk-pairing`) make games between pairs of players at once,
scheduled by an organiser. Lichess takes each player's own login for them, so the players must
be accounts connected in KChess; starting one game's clocks
(`/api/challenge/{id}/start-clocks`) takes both of its players' logins. Lichess takes all of a
pairing's games or none, and says why when it refuses. A pairing holds up to 500 games, a few
kilobytes each as PGN.

An answer to a schedule can be lost, or a failure can come after Lichess acted. On 2026-12-03
KChess said "Could not reach Lichess" of games Lichess had scheduled, and scheduling them again
made each game twice (found by `simulation::bulk`). This machine's clock and Lichess's may differ.

## Decision
- `players_logins` reads each named player's stored login from the connected accounts and refuses
  a player who is not one (`not_connected`); `create_bulk_pairing` sends them as `players`, and
  `start_game_clocks` sends both players' logins as `token1` and `token2`.
- `create_bulk_pairing` posts once. When the outcome is unknown (`CoreError::may_have_been_done`),
  `settle_schedule` reads the account's pairings and takes the one `made_by` matches: the same
  games in the same order, the same clock, scheduled no earlier than `CLOCK_SKEW_MS` (five
  minutes) before it was sent, and at the `pairAt` it asked for (or since it was sent, when it
  asked for none). It goes through `settle`, which says to check before trying again when the
  pairings cannot be read.
- `bulk_pairing_games` reads the games' PGN within `GAMES_LIMIT` (20 million UTF-16 units).

## Consequences
KChess never schedules a pairing twice. A pairing of the same players, games and clock scheduled
by the account within the clock allowance before is taken as this one. A change to Lichess's
pairing limits must revisit `GAMES_LIMIT`.

## Where
- `crates/kchess-core-lichess/src/lichess/bulk_pairing.rs`: `players_logins`, `not_connected`,
  `Lichess::create_bulk_pairing`, `Lichess::settle_schedule`, `made_by`, `CLOCK_SKEW_MS`,
  `GAMES_LIMIT`, `Lichess::start_game_clocks`
- `crates/kchess-core-lichess/src/lichess/settle.rs`: `settle`
- `crates/kchess-core/tests/core/simulation/bulk.rs`: `random_bulk_pairings_bring_every_game_to_the_board`
