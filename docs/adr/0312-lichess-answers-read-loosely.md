# 0312. Every field of a Lichess answer is read loosely

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's answers change shape over time and differ by account, variant and age of the data. A
strict reader fails the whole answer, a player's whole activity or a whole leaderboard, for one
field of an unexpected shape.

Lichess sends some preferences as numbers and others as booleans, and has changed a few from one to
the other over the years, so each preference is a `Loose`; a yes or no (`Flag`) arrives as `true`
or as `1`.

## Decision
Every field of what Lichess sends is a `Loose` (or a `List`, a loose list of loose entries): a
field of another shape reads as absent rather than failing the answer, and an entry of a list
that does not read is left out (`each`).

## Consequences
A reader must treat every field as possibly absent and choose what absent means (0, empty, or
leaving the entry out). A changed field shows as missing data, not as an error.

## Where
- `crates/kchess-domain/src/decode.rs`: `Loose`
- `crates/kchess-core-lichess/src/lichess/decode.rs`: `List`, `each`
- `crates/kchess-core-lichess/src/lichess/social.rs`
- `crates/kchess-domain/src/training/puzzle.rs`: `ApiAnswer`, `ApiPuzzle`, `ApiGame`
- `crates/kchess-core-lichess/src/lichess/teams.rs`: `RawTeam`, `RawLightUser`, `RawLightTeam`, `RawPager`
- `crates/kchess-core-lichess/src/lichess/tournaments/mod.rs`: `RawArenaDetail`, `RawMe`,
  `RawArenaVerdicts`, `RawTeamBattle` (tournament listings are read strictly per entry instead,
  ADR 0454)
- `crates/kchess-domain/src/online_game/server.rs`: `lenient`, `lenient_color` (the online
  game's stream events, ADR 0618)
- `crates/kchess-core-lichess/src/lichess/account.rs`: `PrefsRaw`, `Flag`
