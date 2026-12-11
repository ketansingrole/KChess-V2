# 0283. The game list and its overview read through indexes, and keep their counts until the games change

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Each account keeps up to `MAX_GAMES` (5,000) games, and History pages through all of them. SQLite
uses an index on an expression only when the query spells the expression exactly as the index
does; otherwise it scans every game. Counting the games that match a filter walks the whole
indexed range, while the page itself is a short slice of it, and the same filters are counted
again on every page turn and result toggle. Grouping on `lower(account)` makes SQLite build a
temporary B-tree over every game. The overview's head-to-head cards are shown only for players
KChess tracks.

## Decision
- The result filter is `RESULT_SQL`, the same `CASE` expression, word for word, that
  `idx_games_result_page` and `idx_games_account_result_page` index.
- `game_page` keeps the total for each filter (`StoreCache::count`) until a write changes the
  games, whichever call made it.
- `game_library_overview` groups by `account COLLATE NOCASE`, the column's own collation, so
  SQLite walks `idx_games_account_created` and still groups names as `lower()` would. Its
  `versus` records cover only opponents who are tracked accounts, played by a connected account;
  the whole opponent list is never read or sent.

`idx_games_summary` covers the columns the library's aggregates read (the overview's records
by player and against tracked players, a page total filtered by rated or searched by opponent
or opening), so they scan the index rather than every game's row with its moves and PGN.
`idx_games_id` finds a synced game by its id alone (`library::mistake_games`,
`games::synced_game`, `games::purge_account_data`): the primary key starts with the account,
so without it each of these scanned every game.

## Consequences
A change to `RESULT_SQL` needs a migration that rebuilds both result indexes with the same text,
and the copies of the expression in `insights.rs` follow it. A new filter on the game list goes
into the count key. A new grouping in the overview groups on an indexed column, not on an
expression of it.

## Where
- `crates/kchess-core-store/src/store/games.rs`: `RESULT_SQL`, `game_page`, `game_library_overview`
- `crates/kchess-core-store/src/store/migrations.rs`
- `crates/kchess-core-store/src/store/mod.rs`: `StoreCache::count`, `StoreCache::remember_count`
- `crates/kchess-core-store/src/store/insights.rs`
- `crates/kchess-core-store/src/store/migrations.rs`: `MIGRATIONS` (`idx_games_summary`, `idx_games_id`)
- `crates/kchess-core-store/src/store/library.rs`: `mistake_games`
- `crates/kchess-core-store/src/store/games.rs`: `synced_game`, `purge_account_data`
