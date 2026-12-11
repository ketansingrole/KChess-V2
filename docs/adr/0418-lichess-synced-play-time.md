# 0418. A Lichess account remembers its play time at the last sync, and a larger one means games to sync

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's `playTime.total` for a player grows with every game they finish. Telling whether a
player has new games by listing them costs a games request per player; their profiles, which
carry the play time, come many players to one request.

## Decision
The sync reads each player's play time before their games and, once the games are saved and the
cursor moves on, stores it in the account's `syncedPlayTime` column. A profile whose play time
is larger than the stored one has games to sync (`LichessUser::has_games_since`), which the
Friends page shows as new games. Without a stored play time, or without the profile's, nothing
is claimed.

The play times are read in one profiles request per 300 players (`Lichess::profiles`). When that
request fails the sync goes ahead and stores no play time.

## Consequences
`syncedPlayTime` must be saved only when the games up to that play time were saved too, and
cleared with the cursor when an account's games are dropped; otherwise a player shows no new
games while some are missing.

## Where
- `crates/kchess-core-store/src/store/migrations.rs`: `MIGRATIONS`
- `crates/kchess-core-store/src/store/games.rs`: `save_synced_play_time`
- `crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `play_times`, `run_sync`
- `crates/kchess-contracts/src/types/players.rs`: `LichessUser::has_games_since`
- `crates/kchess-page-friends/src/lib.rs`
