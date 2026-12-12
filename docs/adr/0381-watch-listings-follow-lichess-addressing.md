# 0381. Broadcast players, round links, game chats and simul lists follow how Lichess addresses and answers them

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Several of Lichess's watch listings behave in ways the requests cannot show:

- Lichess finds a broadcast player by their FIDE id, or else, for a player without one, by their
  name (`/broadcast/{tour}/players/{player}`).
- A broadcast round's link names only the round, not the tournament it is in.
- A game has no spectators' chat until someone speaks in it, and `/api/game/{id}/chat` then
  answers "not found" (`Api.gameChat`).
- `/api/simul` lists only simuls with a strong enough host, as Lichess's own simul page does.

## Decision
- A `BroadcastPlayer.id` is the player's FIDE id when it is above 0, else their name, so
  `broadcastPlayerGames` can name the player as Lichess finds them.
- `broadcast_round` asks Lichess for the round on its own (`/api/broadcast/-/-/{id}`) to learn
  its tournament.
- `game_chat` answers a "not found" as an empty chat, not an error.
- `current_simuls` keeps Lichess's selection and applies no filter of its own.

`WatchPage::open_broadcast` opens a round link by asking Lichess which tournament the round is in
(`BroadcastRound`), then opens that tournament at the round and board.
A broadcast's players are over-the-board players, not Lichess accounts: their rows in the
Players tab are `Standing { team: true, .. }`, so the name is not drawn as an account to open,
and the row itself opens the player's games in the tournament.

## Consequences
A change to the player id must keep it a value Lichess's player page accepts. A game's chat that
nobody has spoken in must not show as a failure. A simul missing from the list is Lichess's
choice, not a decoding loss.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/listings.rs`: `PlayerRaw::player`,
  `broadcast_player_games`, `broadcast_round`, `game_chat`, `current_simuls`
- `crates/kchess-page-watch/src/page.rs`: `WatchPage::open_broadcast`
- `crates/kchess-page-watch/src/broadcasts/tour.rs`: `player_standing`
