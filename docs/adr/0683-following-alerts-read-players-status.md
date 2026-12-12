# 0683. Following alerts read the followed players' status every minute and tell only games started since

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A player can be alerted when someone on the Following list (an account added without a login)
starts a game. Lichess streams the games between a list of players, not each player's own games,
so no stream tells KChess that one of them began playing. Lichess's status endpoint
(`/api/users/status`, the presence the Following page shows) does say whether each player is
playing and which game, and answers at most 100 players in one request.

## Decision
- One task for the core's life (`FollowingWatch`, started once on the core's `TaskTracker` so
  the core's close waits for it) reads the status of the Following list every `EVERY` (60 s)
  while both notifications and `notifyFollowing` are on, in requests of at most `PER_REQUEST`
  (100) players. While Lichess cannot be reached it waits `alerts::retry_after`, never less than
  `EVERY`.
- `Seen` holds, by lower-cased name, the game each listed player was last seen playing, `None`
  for one seen playing nothing. `look` tells a game (`following:game-started`) only when a player
  already in `Seen` is playing a game other than the one last seen.
- A game already under way when a player is first looked at (KChess just started, the player
  just added, the alert just turned on) is not told: a player seen for the first time is only
  noted. A player Lichess left out of its answer keeps what was seen.
- While the alert is off or nobody is followed, `Seen` is cleared, so a game under way when it
  comes back is not news.

## Consequences
The watch costs one status request per 100 followed players a minute. A game that starts and
ends between two looks is never told. A change to `look` must keep a player's first sighting
silent, or every start of KChess would announce the games already being played.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/following.rs`: `FollowingWatch`, `Seen`, `look`,
  `run`, `EVERY`, `PER_REQUEST`
