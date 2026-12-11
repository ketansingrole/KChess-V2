# 0427. A game asked for online leaves out what it does not set, and each absence has one meaning

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`OnlineOptions` is what a frontend sends to start a game on Lichess or make a game link. Most of
its fields are optional, and the core, not the frontend, decides what an absent one means.

## Decision
- `days` set asks a correspondence game, with that many days a move, and `minutes` and
  `increment` are then ignored; without it the game has a clock of `minutes` plus `increment`
  seconds a move.
- An absent `variant` is standard chess; `fen` asks a direct challenge from that position, under standard or Chess960 rules.
- An absent `target` is a public seek; with one, the game is a challenge to that player.
- An absent `account` is the first connected account.
- `ai_level` (1 to 8) plays Lichess's computer instead of a person, never together with a
  `target`, and the game is sent unrated whatever `rated` says.

## Consequences
A frontend leaves a field out to ask its default; a new default must be decided in the core.

## Where
- `crates/kchess-domain/src/records/challenge.rs`: `OnlineOptions`
- `crates/kchess-contracts/src/check/online.rs`: `OnlineGameOptions`
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `OnlineSession::start`
- `crates/kchess-core-lichess/src/lichess/play.rs`: `Lichess::create_game_link`
- `crates/kchess-core/src/facade/online.rs`
