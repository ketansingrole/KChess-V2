# 0285. Removing or clearing an account deletes what was downloaded for it, and only a removed friend is remembered

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
An account's games share reviews with other places: a game two tracked accounts played is stored
once per account and links one review, and reviews of local games and of the analysis board link
no synced game. Explorer lookups for a player are cached under keys that hold the lookup's
options as JSON, so the player's name sits inside the key rather than at its start. Lichess
usernames are only letters, digits, `_` and `-`. A player removed from Following should not be
suggested again, but disconnecting one's own account is not a refusal of that player.

## Decision
- `purge_account_data`, inside the caller's transaction, deletes the account's games, pending
  syncs, cached profile data (`api_cache` keys starting with the name and `:`), its explorer
  lookups, and every review check left without a game. A review goes with the account's games
  only when no game that stays still links it; a game counts as gone only when no other account
  has it. Reviews of local games and of the analysis board stay.
- Explorer lookups are matched with an ASCII, case-insensitive `LIKE` on the key's JSON, with
  `\`, `%` and `_` escaped (`like_escaped`); `"` and JSON escapes are not.
- `remove_account` records the player in `dismissed_friends` only when it was a followed player
  (not connected). Adding the player again (`add_account`, `add_friends`) or signing in as them
  (`save_login`) forgets that.
- `clear_account_data` keeps the account and its data-usage history and resets its sync cursor
  and play time, so the next sync downloads everything again.

## Consequences
The explorer key match holds only while names in those keys are Lichess usernames; a key format
that carries other characters needs its own matching. A new table holding per-account downloads
is cleared in `purge_account_data`.

## Where
- `crates/kchess-core-store/src/store/games.rs`: `purge_account_data`, `like_escaped`, `remove_account`, `clear_account_data`, `add_account`, `add_friends`, `save_login`
