# 0659. FIDE players are read from Lichess's encoding and cached outside every account

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess serves players on FIDE's rating lists from FIDE's public downloads: a search by name, one
player by FIDE id, and that player's rating history, all without a login. Lichess searches FIDE
names only from three characters, as it does its own players'. FIDE's data has no "none": a
rating of 0 is no rating, a birth year of 0 is unknown, and the inactivity flag is a number, set
when it is not 0. A rating history sends each point as one number `YYYYMMRRRR` (`2015081568` is
August 2015 at 1568). The API cache is shared by every account: removing an account deletes the
rows whose key starts with `{account}:`, and no Lichess username holds a `/`.

## Decision
- `search_fide_players` answers nothing for a query under `SEARCH_MIN` (three) characters and
  does not ask Lichess.
- `read_player` reads a 0 rating (`nonzero_rating`) and a 0 year as none, and `inactive` as set
  only when the number is not 0. An id and a name make a player; any other field of another
  shape reads as absent.
- `rating_point` splits a point into year, month and rating, and refuses a number that is not
  whole, a month outside 1 to 12, a year outside 1900 to 2200, or a rating of 0. `rating_points`
  keeps the points that read, oldest first.
- A player and a history are fetched through `cached_fetch`, as a Lichess profile is (ADR 0104),
  so a card opened again reads from memory, and offline from the last copy kept. Their keys are
  `fide/{kind}:{id}` (`cache_key`): the `/` keeps them out of every account's prefix, so removing
  an account keeps them.
- A "not found" from Lichess becomes "No FIDE player has the id …" (`no_such_player`).

## Consequences
A FIDE cache key must keep a character no username holds, or an account's removal deletes it.
A change to Lichess's point encoding needs `rating_point` changed with it.

## Where
- `crates/kchess-core-lichess/src/lichess/fide.rs`: `SEARCH_MIN`, `cache_key`, `PlayerRaw`, `nonzero_rating`, `read_player`, `RatingsRaw`, `rating_point`, `rating_points`, `no_such_player`, `Lichess::search_fide_players`, `Lichess::fide_player`, `Lichess::fide_ratings`
- `crates/kchess-core-store/src/store/games.rs`: `purge_account_data`
