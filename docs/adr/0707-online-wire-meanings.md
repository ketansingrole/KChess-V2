# 0707. Online play's wire types say what a start began, see a game in progress from the account's side, and seat a game link's openers

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The online play contract types (`crates/kchess-contracts/src/types/online.rs`) cross the wire
between the core and every frontend, so their field names cannot change, and their doc comments
were the wire schema's descriptions. Several fields carry a scope, a source in Lichess's answer or
a default that name and type do not show, and the core and the Online page rely on it.

## Decision
The core fills the types with these meanings, and frontends rely on them.

- `LobbyState` is the health of the idle event stream that waits for challenges and pairings, for
  one `account`.
- `StartResult` is what `startOnline` began: a challenge (its `id` and `url`), a public seek
  (`seeking`), or a correspondence game (`correspondence`).
- `OngoingGame` is a game a connected account is playing, real-time or correspondence, seen from
  that account's side. `color` is the account's side and `seconds_left` the account's clock (or
  the time left for its correspondence move), each only when Lichess says. `variant` is Lichess's
  variant key, `fromPosition` for standard chess from another start. `playable` is whether the
  Board API can play it (Lichess's `compat.board`); a game it cannot is watched instead, and a
  game sent without the field reads as playable.
- `GameLinks` (`createGameLink`): the first two players to open `url` play each other, and
  `url_white` and `url_black` seat whoever opens them as that colour.
- `OnlineBot` is a bot online on Lichess, with its ratings only in the speeds KChess can play it
  at (`blitz`, `rapid`, `classical`).
- `MessageSent` says a private message went through.

## Consequences
A change to the code that fills or reads these types keeps each meaning, or changes every reader
in the same change. Dropping the default of `OngoingGame::playable` would turn a game sent without
it into one only watched.

## Where
- `crates/kchess-contracts/src/types/online.rs`: `LobbyState`, `StartResult`, `OngoingGame`,
  `playable_by_default`, `GameLinks`, `OnlineBot`, `MessageSent`
- `crates/kchess-core-lichess/src/lichess/online/ongoing.rs`: `ongoing_game`
- `crates/kchess-core-lichess/src/lichess/online/session/lobby.rs`
- `crates/kchess-page-online/src/game_link.rs`: `OnlinePage::game_link_card`
