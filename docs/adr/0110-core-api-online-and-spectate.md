# 0110. Online play's writes never repeat, and watching answers a session that stops only itself

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Online play sends moves and chat to Lichess, where a write repeated after a lost answer would
play a move or say a line twice, and a reply from a notification can arrive after the game has
moved on. Watching TV, broadcasts and games opens streams a frontend replaces often, so a stop
can arrive after the next watch began. Lichess also decides what a player may see: it shows
players the spectators' chat only once their game is over.

## Decision
- `resumeOnline` reattaches to a game in progress on any connected account. `assistanceStatus`
  says whether engine, review and explorer help is lent now; `online:assistance` reports each
  change.
- A correspondence reply from a notification: `correspondenceTurn` answers how many moves were
  played in a game still on the account's move at `fen`; `playCorrespondence` sends the move
  only while it is still that account's move at `fen` after those `plies`, and only once.
- `onlineChat` answers the chat of the game on the board, or of the one that last ended there,
  only with the chat setting on: the players' room, then, once the game is over, the
  spectators', left out when Lichess cannot tell it. `sendChat` never sends a line again: one
  whose answer was lost is looked for in the chat instead. `presence` answers online, playing and
  signal for the game in progress.
- `createGameLink` makes an open challenge any two players can join, made by `options.account`
  so that account can withdraw it; the clock, variant and rating come from `options`, with no
  opponent and no colour. `cancelGameLink` answers `false` when Lichess no longer has it
  (someone joined, or it expired). `showChallenge` reads a challenge by its link as `account`;
  one still open to the account joins the pending challenges, where it is accepted or declined.
  `ongoingGames` lists the connected accounts' games most urgent first; `openGame` opens one on
  the online board.
- Watching: `watch` replaces what was watched and reports on `watch:frame`; `watchBroadcast`
  and `watchBroadcastTour` report on `watch:broadcast`, the tour's rounds each under its own
  round (`group_id` follows the tour's group); `watchPlayersGames` and `watchGames` report on
  `watch:games`. Each answers its session; `stopWatching` with a session, and `stopGames`, stop
  that session only, never one begun after it.
- Broadcast listings: `officialBroadcasts` answers those with a round on or to come, best first,
  then the last finished; `userBroadcasts` is newest first, a page at a time, and a connected
  account sees its own private ones too; `currentSimuls` the running simuls, then those still
  taking players. `setBroadcastAlert` alerts the player when a tournament's rounds start, every
  round or `round_id` alone, announced on `broadcast:round-started`; a round already under way is
  not announced. `updateBroadcast` replaces the whole tournament; `pushBroadcastRound` is for a
  round with no source of its own; `resetBroadcastRound` removes every game of the round.

## Consequences
A retry added to a move, a correspondence reply or a chat line must first learn whether the
earlier one went through. A stop must keep naming its session, so a late stop never ends a newer
watch.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `OnlineApi`, `SpectateApi`
- `crates/kchess-core/src/facade/online.rs`
- `crates/kchess-core/src/facade/spectate.rs`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`
- `crates/kchess-domain/src/online_game.rs`: `move_uci`, `settle_move`, `an_unconfirmed_move_fails_and_is_not_retried`
